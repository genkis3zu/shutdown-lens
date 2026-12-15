//! 常駐：トレイアイコン、Guard、起動時の通知、自動起動（SPEC 4.1・4.2・4.6）。
//!
//! `sys::window` の非表示ウィンドウに `App` をつなぎ、届いたことを処理する。
//! `--simulate` も同じ `App` を使い、トレイを出さずに WM_QUERYENDSESSION を自分に送る。

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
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
    check_running: bool,
    balloon: BalloonTarget,
}

type CheckSlot = Arc<Mutex<Option<Result<Vec<Candidate>, String>>>>;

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
        if let Err(e) = sys::shell::open(path) {
            warn!("レポートを開けない: {e}");
        }
        if self.attention.take().is_some() {
            window::tray_update(hwnd, self.current_icon(), &self.tip());
        }
    }

    /// 「今チェック」を別スレッドで始める（UI スレッドを止めず、シャットダウンの問い合わせにすぐ答えるため）。
    fn check_now(&mut self, hwnd: HWND) {
        if self.check_running {
            return;
        }
        self.check_running = true;
        let delayed = Arc::clone(&self.delayed);
        let slot = Arc::clone(&self.check_result);
        let target = WindowRef::new(hwnd);
        let spawned = std::thread::Builder::new()
            .name("check-now".into())
            .spawn(move || {
                let result = guard::scan(&delayed).map_err(|e| format!("{e:#}"));
                if let Ok(mut s) = slot.lock() {
                    *s = Some(result);
                }
                target.post(MSG_CHECK_DONE);
            });
        if let Err(e) = spawned {
            self.check_running = false;
            warn!("今チェックを始められない: {e}");
        }
    }

    /// 「今チェック」の結果を通知する。
    fn show_check_result(&mut self, hwnd: HWND) {
        self.check_running = false;
        let Some(result) = self.check_result.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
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

    fn toggle_autostart(&self) {
        let Some(cmd) = autostart_command() else {
            return;
        };
        let result = if autostart_enabled(&cmd) {
            sys::autostart::remove()
        } else {
            sys::autostart::set(&cmd)
        };
        if let Err(e) = result {
            warn!("自動起動を切り替えられない: {e}");
        }
    }

    fn show_menu(&mut self, hwnd: HWND) {
        let lang = self.lang;
        let status = lang.menu_status(self.version, self.delayed.len());
        let autostart_on = autostart_command().is_some_and(|c| autostart_enabled(&c));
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
    fn ask_autostart_once(&self) {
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
        if window::ask_yes_no(self.lang.autostart_question(), "ShutdownLens")
            && let Err(e) = sys::autostart::set(&cmd)
        {
            warn!("自動起動を登録できない: {e}");
        }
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
            info!("WM_QUERYENDSESSION: 素通し（トレイアイコンを出せていない）");
            let decision = Decision::Allow(guard::Pass::NoTrayIcon);
            let elapsed = start.elapsed();
            LAST_QUERY.with(|l| *l.borrow_mut() = Some(LastQuery { decision, elapsed }));
            return true;
        }
        let delayed = Arc::clone(&self.delayed);
        let fault = if self.simulate {
            Fault::from_env()
        } else {
            None
        };
        let decision = guard::evaluate(lparam, guard::TIME_LIMIT, move || {
            if let Some(f) = fault {
                f.apply()?;
            }
            guard::collect(&delayed)
        });
        let elapsed = start.elapsed();

        let allow = match &decision {
            Decision::Allow(pass) => {
                info!(
                    "WM_QUERYENDSESSION lParam=0x{lparam:08X}: 素通し（{}）{} ms",
                    self.lang.pass_reason(pass),
                    elapsed.as_millis()
                );
                true
            }
            Decision::Block(cands) => {
                let reason = render::block_reason(cands, self.lang);
                if window::block_reason_set(hwnd, &reason) {
                    info!(
                        "WM_QUERYENDSESSION: 止めた（{reason}）{} ms",
                        elapsed.as_millis()
                    );
                    self.blocked = Some(cands.clone());
                    false
                } else {
                    warn!("理由文を設定できないので素通し");
                    true
                }
            }
        };
        LAST_QUERY.with(|l| *l.borrow_mut() = Some(LastQuery { decision, elapsed }));
        allow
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
        check_running: false,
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
        check_running: false,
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
