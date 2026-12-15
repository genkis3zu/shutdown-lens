//! 常駐：トレイアイコン、Guard、起動時の通知、自動起動（SPEC 4.1・4.2・4.6）。
//!
//! `sys::window` の非表示ウィンドウに `App` をつなぎ、届いたことを処理する。
//! `--simulate` も同じ `App` を使い、トレイを出さずに WM_QUERYENDSESSION を自分に送る。

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use tracing::{info, warn};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::HICON;

use crate::detect::{Candidate, Level};
use crate::guard::{self, Decision};
use crate::i18n::Lang;
use crate::reports::{self, DisplayEnv};
use crate::sys::window::{self, Handler, MenuItem, MenuKind, TrayEvent, WindowRef};
use crate::{icon, paths, render, sys};

/// 同時に 1 つだけ動かすための mutex 名（同じログオンセッションの中で）
const INSTANCE_NAME: &str = "Local\\ShutdownLens";
const CLASS_RESIDENT: &str = "ShutdownLensGuard";
const CLASS_SIMULATE: &str = "ShutdownLensSimulate";
/// 自動起動を聞いたことの印（このファイルがあれば二度と聞かない）
const ASKED_MARKER: &str = "autostart-asked";

const ID_STATUS: u32 = 1;
const ID_CHECK: u32 = 2;
const ID_REPORT: u32 = 3;
const ID_AUTOSTART: u32 = 4;
const ID_EXIT: u32 = 5;
/// 別スレッドの「今チェック」が終わった知らせ（`WindowRef::post` の ID）
const MSG_CHECK_DONE: u32 = 1;
/// これより長く終わらない「今チェック」は見捨てて、やり直せるようにする
const CHECK_STALE: Duration = Duration::from_secs(30);

/// `--simulate` で判定にわざと入れる失敗（環境変数 SHUTDOWN_LENS_FAULT）。
#[derive(Debug, Clone, Copy)]
enum Fault {
    Delay,
    Panic,
    Error,
}

impl Fault {
    fn from_env() -> Option<Self> {
        match std::env::var("SHUTDOWN_LENS_FAULT").ok()?.as_str() {
            "delay" => Some(Fault::Delay),
            "panic" => Some(Fault::Panic),
            "error" => Some(Fault::Error),
            _ => None,
        }
    }

    fn apply(self) -> Result<()> {
        match self {
            Fault::Delay => {
                std::thread::sleep(guard::TIME_LIMIT * 3);
                Ok(())
            }
            Fault::Panic => panic!("SHUTDOWN_LENS_FAULT=panic"),
            Fault::Error => bail!("SHUTDOWN_LENS_FAULT=error"),
        }
    }
}

/// 直近の WM_QUERYENDSESSION の結果（`--simulate` の表示用）。
pub struct LastQuery {
    pub decision: Decision,
    pub elapsed: Duration,
}

thread_local! {
    static LAST_QUERY: RefCell<Option<LastQuery>> = const { RefCell::new(None) };
}

struct Icons {
    normal: HICON,
    attention: HICON,
}

impl Icons {
    fn new() -> Self {
        let size = sys::icon::small_icon_size();
        let make = |color| {
            sys::icon::from_pixels(size, &icon::render(size, color))
                .unwrap_or_else(sys::icon::fallback)
        };
        Self {
            normal: make(icon::NORMAL),
            attention: make(icon::ATTENTION),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BalloonTarget {
    None,
    Report,
}

struct App {
    lang: Lang,
    version: &'static str,
    delayed: Arc<HashSet<String>>,
    simulate: bool,
    /// Guard で止めた候補（WM_ENDSESSION で通知に使う）
    blocked: Option<Vec<Candidate>>,
    report_path: Option<PathBuf>,
    /// 前回のシャットダウンに問題があり、まだレポートを開いていないときの見出し
    attention: Option<String>,
    /// 起動時に通知を出すか（同じシャットダウンでは 1 回だけ）
    notify_on_start: bool,
    icons: Option<Icons>,
    /// トレイアイコンを出せているか。出せていない間は Guard を素通しにする（SPEC 8.1）
    icon_shown: bool,
    /// 「今チェック」の結果（別スレッドが書き、`app_message` で受け取る）
    check_result: CheckSlot,
    /// 「今チェック」を始めた時刻（動いていなければ `None`）
    check_started: Option<Instant>,
    /// 「今チェック」の実行の番号（始めるたびに 1 増やす）
    check_gen: u64,
    /// 自動起動が有効か（メニューの表示用。レジストリは別スレッドで読み書きする）
    autostart_on: Arc<AtomicBool>,
    /// 自動起動の読み書きを 1 つずつ行うための鍵
    autostart_lock: Arc<Mutex<()>>,
    balloon: BalloonTarget,
}

/// 「今チェック」の結果（実行の番号と、候補またはエラー）
type CheckSlot = Arc<Mutex<Option<(u64, Result<Vec<Candidate>, String>)>>>;

impl App {
    fn current_icon(&self) -> HICON {
        match &self.icons {
            Some(i) if self.attention.is_some() => i.attention,
            Some(i) => i.normal,
            None => HICON::default(),
        }
    }

    fn tip(&self) -> String {
        self.lang.tray_tip(self.attention.as_deref())
    }

    fn add_icon(&mut self, hwnd: HWND) {
        self.icon_shown = window::tray_add(hwnd, self.current_icon(), &self.tip());
        if !self.icon_shown {
            warn!("トレイアイコンを出せない（出せるまで Guard は止めない）");
        }
    }

    fn open_report(&mut self, hwnd: HWND) {
        let Some(path) = &self.report_path else {
            return;
        };
        // ブラウザーの起動を待たない（UI スレッドはシャットダウンの問い合わせにすぐ答える）
        sys::shell::open_in_background(path.clone(), |e| warn!("レポートを開けない: {e}"));
        if self.attention.take().is_some() {
            window::tray_update(hwnd, self.current_icon(), &self.tip());
        }
    }

    /// 素通しを記録して true を返す。
    fn record_pass(&self, lparam: u32, pass: guard::Pass, start: Instant) -> bool {
        let elapsed = start.elapsed();
        info!(
            "WM_QUERYENDSESSION lParam=0x{lparam:08X}: 素通し（{}）{} ms",
            self.lang.pass_reason(&pass),
            elapsed.as_millis()
        );
        LAST_QUERY.with(|l| {
            *l.borrow_mut() = Some(LastQuery {
                decision: Decision::Allow(pass),
                elapsed,
            })
        });
        true
    }

    /// 「今チェック」を別スレッドで始める（UI スレッドを止めず、シャットダウンの問い合わせにすぐ答えるため）。
    fn check_now(&mut self, hwnd: HWND) {
        if let Some(started) = self.check_started {
            // 完了の知らせを取りこぼしていても、結果が届いていれば出す
            if self.slot_has_result() {
                self.show_check_result(hwnd);
                return;
            }
            // 動いている途中なら待つ。長く終わらないもの（panic 等）は見捨てて、やり直す
            if started.elapsed() < CHECK_STALE {
                return;
            }
            warn!("前回の今チェックが終わらないので、やり直す");
        }
        self.check_started = Some(Instant::now());
        // 実行ごとに番号を振る。見捨てた古い実行の結果が、新しい実行を邪魔しないように
        self.check_gen += 1;
        let gen_no = self.check_gen;
        let delayed = Arc::clone(&self.delayed);
        let slot = Arc::clone(&self.check_result);
        let target = WindowRef::new(hwnd);
        let spawned = std::thread::Builder::new()
            .name("check-now".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| guard::scan(&delayed))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("panic")))
                    .map_err(|e| format!("{e:#}"));
                if let Ok(mut s) = slot.lock()
                    && s.as_ref().is_none_or(|(g, _)| *g < gen_no)
                {
                    *s = Some((gen_no, result));
                }
                // 届かなくても、次の「今チェック」で結果を拾う
                target.post(MSG_CHECK_DONE);
            });
        if let Err(e) = spawned {
            self.check_started = None;
            warn!("今チェックを始められない: {e}");
        }
    }

    /// いまの実行の結果が届いているか。
    fn slot_has_result(&self) -> bool {
        self.check_result
            .lock()
            .is_ok_and(|s| s.as_ref().is_some_and(|(g, _)| *g == self.check_gen))
    }

    /// 「今チェック」の結果を通知する。古い実行の結果なら捨てて、いまの実行を待ち続ける。
    fn show_check_result(&mut self, hwnd: HWND) {
        let Some((gen_no, result)) = self.check_result.lock().ok().and_then(|mut s| s.take())
        else {
            return;
        };
        if gen_no != self.check_gen {
            return;
        }
        self.check_started = None;
        match result {
            Ok(cands) => {
                let block: Vec<Candidate> = cands
                    .iter()
                    .filter(|c| c.level == Level::Block)
                    .cloned()
                    .collect();
                let watch = render::unique_labels(
                    &cands
                        .iter()
                        .filter(|c| c.level == Level::Watch)
                        .cloned()
                        .collect::<Vec<_>>(),
                    self.lang,
                )
                .len();
                let names =
                    (!block.is_empty()).then(|| render::names_summary(&block, self.lang, 3));
                window::tray_balloon(
                    hwnd,
                    self.lang.check_title(!block.is_empty()),
                    &self.lang.check_body(names.as_deref(), watch),
                    !block.is_empty(),
                );
                self.balloon = BalloonTarget::None;
            }
            Err(e) => warn!("今チェックに失敗: {e}"),
        }
    }

    /// 自動起動を切り替える。レジストリの読み書きは別スレッドで行う。
    fn toggle_autostart(&self) {
        let state = Arc::clone(&self.autostart_on);
        let lock = Arc::clone(&self.autostart_lock);
        spawn_quietly("autostart", move || {
            // 読んでから書くまでを 1 つずつ（続けて押されても食い違わない）
            let _guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(cmd) = autostart_command() else {
                return;
            };
            let enabled = autostart_enabled(&cmd);
            let result = if enabled {
                sys::autostart::remove()
            } else {
                sys::autostart::set(&cmd)
            };
            match result {
                Ok(()) => state.store(!enabled, Ordering::Relaxed),
                Err(e) => warn!("自動起動を切り替えられない: {e}"),
            }
        });
    }

    fn show_menu(&mut self, hwnd: HWND) {
        let lang = self.lang;
        let status = lang.menu_status(self.version, self.delayed.len());
        let autostart_on = self.autostart_on.load(Ordering::Relaxed);
        let items = [
            MenuItem {
                id: ID_STATUS,
                text: &status,
                kind: MenuKind::Disabled,
            },
            MenuItem {
                id: 0,
                text: "",
                kind: MenuKind::Separator,
            },
            MenuItem {
                id: ID_CHECK,
                text: lang.menu_check(),
                kind: MenuKind::Normal,
            },
            MenuItem {
                id: ID_REPORT,
                text: lang.menu_report(),
                kind: if self.report_path.is_some() {
                    MenuKind::Normal
                } else {
                    MenuKind::Disabled
                },
            },
            MenuItem {
                id: 0,
                text: "",
                kind: MenuKind::Separator,
            },
            MenuItem {
                id: ID_AUTOSTART,
                text: lang.menu_autostart(),
                kind: if autostart_on {
                    MenuKind::Checked
                } else {
                    MenuKind::Normal
                },
            },
            MenuItem {
                id: 0,
                text: "",
                kind: MenuKind::Separator,
            },
            MenuItem {
                id: ID_EXIT,
                text: lang.menu_exit(),
                kind: MenuKind::Normal,
            },
        ];
        match window::popup_menu(hwnd, &items) {
            Some(ID_CHECK) => self.check_now(hwnd),
            Some(ID_REPORT) => self.open_report(hwnd),
            Some(ID_AUTOSTART) => self.toggle_autostart(),
            Some(ID_EXIT) => {
                info!("メニューから終了");
                window::destroy(hwnd);
            }
            _ => {}
        }
    }

    /// 初めての起動なら、自動起動を登録するか聞く（1 回だけ）。
    /// 初めての起動なら、自動起動を登録するか聞く（1 回だけ）。
    /// ファイル・レジストリ・ダイアログはすべて別スレッドで行う（UI スレッドを止めない）。
    fn ask_autostart_once(&self) {
        let lang = self.lang;
        let state = Arc::clone(&self.autostart_on);
        let lock = Arc::clone(&self.autostart_lock);
        spawn_quietly("autostart-ask", move || {
            let _guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(marker) = paths::data_dir().map(|d| d.join(ASKED_MARKER)) else {
                return;
            };
            let Some(cmd) = autostart_command() else {
                return;
            };
            if marker.exists() || autostart_enabled(&cmd) {
                return;
            }
            // 先に印を書く（書けない環境で毎回聞かないように、書けなければ聞かない）
            if let Some(dir) = marker.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&marker, b"").is_err() {
                return;
            }
            if window::ask_yes_no(lang.autostart_question(), "ShutdownLens") {
                match sys::autostart::set(&cmd) {
                    Ok(()) => state.store(true, Ordering::Relaxed),
                    Err(e) => warn!("自動起動を登録できない: {e}"),
                }
            }
        });
    }
}

impl Handler for App {
    fn started(&mut self, hwnd: HWND) {
        if self.simulate {
            return;
        }
        self.add_icon(hwnd);
        if self.notify_on_start
            && let Some(headline) = &self.attention
        {
            window::tray_balloon(hwnd, headline, self.lang.texts().notify_open_hint, true);
            self.balloon = BalloonTarget::Report;
        }
        self.ask_autostart_once();
    }

    fn query_end_session(&mut self, hwnd: HWND, lparam: u32) -> bool {
        let start = Instant::now();
        if !self.simulate && !self.icon_shown {
            return self.record_pass(lparam, guard::Pass::NoTrayIcon, start);
        }
        let delayed = Arc::clone(&self.delayed);
        let fault = if self.simulate {
            Fault::from_env()
        } else {
            None
        };
        // 問い合わせを受けた時刻から 1 秒。判定も、理由文の登録も、この中で終える。
        // 理由文は判定スレッドで作り、UI スレッドは登録するだけにする
        let deadline = start + guard::TIME_LIMIT;
        let lang = self.lang;
        let decision = guard::evaluate(lparam, deadline, move || {
            if let Some(f) = fault {
                f.apply()?;
            }
            let mut findings = guard::collect(&delayed)?;
            findings.reason = render::block_reason(&findings.to_block, lang);
            Ok(findings)
        });

        match decision {
            Decision::Allow(pass) => self.record_pass(lparam, pass, start),
            Decision::Block { .. } if Instant::now() >= deadline => {
                self.record_pass(lparam, guard::Pass::TimedOut, start)
            }
            Decision::Block { candidates, reason } => {
                if !window::block_reason_set(hwnd, &reason) {
                    warn!("理由文を設定できないので素通し");
                    return self.record_pass(
                        lparam,
                        guard::Pass::Failed("ShutdownBlockReasonCreate".into()),
                        start,
                    );
                }
                info!("WM_QUERYENDSESSION: 止める（{reason}）");
                self.blocked = Some(candidates.clone());
                LAST_QUERY.with(|l| {
                    *l.borrow_mut() = Some(LastQuery {
                        decision: Decision::Block { candidates, reason },
                        elapsed: start.elapsed(),
                    })
                });
                // FALSE を返す直前にもう一度期限を確かめる。過ぎていたら取り消して素通し
                if Instant::now() >= deadline {
                    window::block_reason_clear(hwnd);
                    self.blocked = None;
                    return self.record_pass(lparam, guard::Pass::TimedOut, start);
                }
                false
            }
        }
    }

    fn end_session(&mut self, hwnd: HWND, ending: bool) {
        window::block_reason_clear(hwnd);
        let Some(cands) = self.blocked.take() else {
            return;
        };
        info!("WM_ENDSESSION: ending={ending}");
        if !ending && !self.simulate {
            let names = render::names_summary(&cands, self.lang, 3);
            window::tray_balloon(
                hwnd,
                self.lang.blocked_title(),
                &self.lang.blocked_body(&names),
                true,
            );
            self.balloon = BalloonTarget::None;
        }
    }

    fn tray(&mut self, hwnd: HWND, event: TrayEvent) {
        match event {
            TrayEvent::BalloonClick => {
                if self.balloon == BalloonTarget::Report {
                    self.open_report(hwnd);
                }
            }
            TrayEvent::Select | TrayEvent::ContextMenu => self.show_menu(hwnd),
        }
    }

    fn taskbar_created(&mut self, hwnd: HWND) {
        if !self.simulate {
            self.add_icon(hwnd);
        }
    }

    fn app_message(&mut self, hwnd: HWND, id: u32) {
        if id == MSG_CHECK_DONE {
            self.show_check_result(hwnd);
        }
    }
}

/// 名前付きのスレッドで `f` を動かす。作れなければログだけ残す。
fn spawn_quietly(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        warn!("スレッド {name} を作れない: {e}");
    }
}

/// Run キーに書くコマンド（自分の exe を引用符で囲む）。
fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

fn autostart_enabled(cmd: &str) -> bool {
    sys::autostart::get().is_some_and(|v| same_command(&v, cmd))
}

/// Run キーの値が自分を指しているか（引用符と大文字小文字の違いは無視）。
fn same_command(registered: &str, ours: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches('"').to_lowercase();
    norm(registered) == norm(ours)
}

/// 常駐する。メニューの「終了」か、シャットダウンまで戻らない。
pub fn run(lang: Lang, version: &'static str) -> Result<()> {
    let Some(_lock) = sys::single_instance::acquire(INSTANCE_NAME) else {
        info!("すでに動いているので終了");
        return Ok(());
    };
    let env = DisplayEnv::new(lang, version);

    let (report, delayed) = match reports::analyze_recent() {
        Ok((r, d)) => (Some(r), d),
        Err(e) => {
            // 読めなくても Guard（実績なし＝止めない）とトレイは動かす
            warn!("イベントログを読めない: {e:#}");
            (None, HashSet::new())
        }
    };
    info!(
        "シャットダウンを遅らせた記録のある exe: {} 件",
        delayed.len()
    );

    let mut report_path = None;
    let mut notify_on_start = false;
    if let Some(r) = &report {
        match reports::save_html(r, &env, None) {
            Ok((path, created)) => {
                notify_on_start = r.needs_attention() && created;
                report_path = Some(path);
            }
            Err(e) => warn!("レポートを保存できない: {e:#}"),
        }
    }
    let attention = report
        .as_ref()
        .filter(|r| r.needs_attention())
        .map(|r| render::headline(r, &env.context()));

    if !window::request_first_shutdown_notification() {
        warn!("SetProcessShutdownParameters に失敗");
    }

    // ウィンドウを作る前に読む（このときはまだシャットダウンの問い合わせは来ない）
    let autostart_now = autostart_command().is_some_and(|c| autostart_enabled(&c));
    let app = App {
        lang,
        version,
        delayed: Arc::new(delayed),
        simulate: false,
        blocked: None,
        report_path,
        attention,
        notify_on_start,
        icons: Some(Icons::new()),
        icon_shown: false,
        check_result: CheckSlot::default(),
        check_started: None,
        check_gen: 0,
        autostart_on: Arc::new(AtomicBool::new(autostart_now)),
        autostart_lock: Arc::default(),
        balloon: BalloonTarget::None,
    };
    window::create(CLASS_RESIDENT, Box::new(app))?;
    window::run_message_loop();
    info!("終了");
    Ok(())
}

/// `--simulate` の結果。
pub struct Simulation {
    pub lparam: u32,
    pub allowed: bool,
    pub elapsed: Duration,
    pub reason_text: Option<String>,
    pub last: Option<LastQuery>,
}

/// 自分のウィンドウに WM_QUERYENDSESSION を送り、Guard の判定を確かめる。本物のシャットダウンは起こさない。
pub fn simulate(lang: Lang, version: &'static str, lparam: u32) -> Result<Simulation> {
    let delayed = match reports::analyze_recent() {
        Ok((_, d)) => d,
        Err(e) => {
            warn!("イベントログを読めない: {e:#}");
            HashSet::new()
        }
    };
    let autostart_now = false;
    let app = App {
        lang,
        version,
        delayed: Arc::new(delayed),
        simulate: true,
        blocked: None,
        report_path: None,
        attention: None,
        notify_on_start: false,
        icons: None,
        icon_shown: false,
        check_result: CheckSlot::default(),
        check_started: None,
        check_gen: 0,
        autostart_on: Arc::new(AtomicBool::new(autostart_now)),
        autostart_lock: Arc::default(),
        balloon: BalloonTarget::None,
    };
    let hwnd = window::create(CLASS_SIMULATE, Box::new(app))?;
    let start = Instant::now();
    let allowed = window::send_query_end_session(hwnd, lparam);
    let elapsed = start.elapsed();
    let reason_text = window::block_reason_get(hwnd).filter(|s| !s.is_empty());
    window::send_end_session(hwnd, false);
    window::destroy(hwnd);
    Ok(Simulation {
        lparam,
        allowed,
        elapsed,
        reason_text,
        last: LAST_QUERY.with(|l| l.borrow_mut().take()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_command_ignores_quotes_and_case() {
        assert!(same_command(
            r#""C:\Tools\shutdown-lens.exe""#,
            r#""c:\tools\Shutdown-Lens.exe""#
        ));
        assert!(same_command(
            r"C:\Tools\shutdown-lens.exe",
            r#""C:\Tools\shutdown-lens.exe""#
        ));
        assert!(!same_command(
            r#""D:\old\shutdown-lens.exe""#,
            r#""C:\Tools\shutdown-lens.exe""#
        ));
    }
}
