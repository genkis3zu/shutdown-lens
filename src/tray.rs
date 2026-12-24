//! 常駐：トレイアイコン、Guard、起動時の通知、自動起動、一時停止、学習リスト、
//! 閉じてから続行（SPEC 4.1・4.2・4.6・4.7）。
//!
//! `sys::window` の非表示ウィンドウに `App` をつなぎ、届いたことを処理する。
//! UI スレッドでは時間のかかる処理（ファイル、レジストリ、ダイアログ、プロセスの走査）をせず、
//! 別スレッドに回す。シャットダウンの問い合わせにいつでもすぐ答えるため。
//! `--simulate` も同じ `App` を使い、トレイを出さず、状態ファイルや一時停止にも触らない。

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Result, bail};
use tracing::{info, warn};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::HICON;

use crate::config::{self, Config};
use crate::detect::{Candidate, Level};
use crate::guard::{self, Decision, Inputs, Pass};
use crate::history::{self, EndRecord, GuardState, Learned, Pause, QueryDecision, QueryRecord};
use crate::i18n::Lang;
use crate::instance::{self, Takeover};
use crate::notices::{Notice, NoticeQueue, Subject};
use crate::render::mask_text;
use crate::report::ShutdownKind;
use crate::reports::{self, DisplayEnv};
use crate::sys::power::{CloseResult, Operation};
use crate::sys::window::{self, Handler, MenuItem, MenuKind, TrayEvent, WindowRef};
use crate::time::{TimeZone, Timestamp};
use crate::{icon, paths, render, status, sys};

const CLASS_RESIDENT: &str = "ShutdownLensGuard";
const CLASS_SIMULATE: &str = "ShutdownLensSimulate";

/// 同時に 1 つだけ動かすための mutex 名（同じログオンセッションの中で）と、常駐のウィンドウのタイトル。
/// 開発・確認用の別名（`paths::Instance::Dev`）では、どちらにも名前を付け足す（SPEC 4.8）。
struct InstanceNames {
    mutex: String,
    title: String,
    /// 開発・確認用の別名の常駐（Guard は止めず、自動起動にも触れない）
    dev: bool,
}

impl InstanceNames {
    /// `SHUTDOWN_LENS_INSTANCE` が使えない値なら `Err`（通常の常駐に戻さない）。
    fn from_env() -> Result<Self> {
        match paths::instance() {
            paths::Instance::Default => Ok(Self {
                mutex: "Local\\ShutdownLens".into(),
                title: "ShutdownLens".into(),
                dev: false,
            }),
            paths::Instance::Dev(s) => Ok(Self {
                mutex: format!("Local\\ShutdownLens.{s}"),
                title: format!("ShutdownLens.{s}"),
                dev: true,
            }),
            paths::Instance::Invalid(s) => {
                bail!("SHUTDOWN_LENS_INSTANCE={s:?} は使えない（英数字と - だけ、1〜32 文字）")
            }
        }
    }
}

/// 動いている常駐のウィンドウを探すための名前（`doctor` 用）。
pub fn resident_window_title() -> Result<String> {
    Ok(InstanceNames::from_env()?.title)
}

pub const RESIDENT_CLASS: &str = CLASS_RESIDENT;

/// 入れ替えで終了を頼んだ相手。
/// 同時に起動して、続けて入れ替えたときは複数になる。
struct Replaced {
    /// 最初に終了を頼んだ常駐の版（0.3 以前なら `None`）
    version: Option<String>,
    /// 終了を頼んだ常駐の exe（自動起動の登録を移すかの判断に使う）
    exes: Vec<String>,
}

/// 起動したときの、常駐の始め方。
enum Start {
    /// ほかに動いていない
    Fresh(sys::single_instance::InstanceLock),
    /// 古い常駐に終了してもらい、入れ替わった
    Replaced(sys::single_instance::InstanceLock, Replaced),
    /// 動いている方に任せて終了する
    Quit,
}

/// ウィンドウの持ち主が ShutdownLens の常駐か（同じセッション・同じユーザーで、exe の名前が同じ）。
/// 名前の同じ別のアプリに終了を頼まないため。
fn is_resident_process(pid: u32) -> bool {
    if !sys::process::same_user_and_session(pid) {
        return false;
    }
    let file_name = |p: &str| {
        std::path::Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
    };
    let ours = std::env::current_exe()
        .ok()
        .and_then(|p| file_name(&p.display().to_string()));
    sys::process::exe_path(pid)
        .and_then(|p| file_name(&p))
        .is_some_and(|n| n == "shutdown-lens.exe" || Some(&n) == ours.as_ref())
}

/// すでに常駐が動いていれば、版を比べて入れ替えるか譲る（SPEC 4.8）。
/// 待っている間に別の版が入れ替わったら、その相手とも比べ直す。全体でおよそ 15 秒
/// （期限の直前に版を問い合わせたときは、その 2 秒だけ延びうる）。
fn start_instance(names: &InstanceNames, ours: u32) -> Start {
    let acquire = || sys::single_instance::acquire(&names.mutex);
    if let Some(l) = acquire() {
        return Start::Fresh(l);
    }
    let started = Instant::now();
    let find_deadline = started + FIND_RESIDENT_WAIT;
    let deadline = started + FIND_RESIDENT_WAIT + QUERY_VERSION_TIMEOUT + REPLACE_WAIT;
    let mut asked: Option<Replaced> = None;
    // 終了を頼んで、終わるのを待っている相手
    let mut waiting: Option<u32> = None;
    loop {
        if let Some(l) = acquire() {
            return match asked {
                Some(r) => Start::Replaced(l, r),
                None => Start::Fresh(l),
            };
        }
        let now = Instant::now();
        if now >= deadline {
            warn!("常駐が入れ替わらないまま時間切れなので終了");
            return Start::Quit;
        }
        let found = sys::instance::find(CLASS_RESIDENT, &names.title);
        let (resident, pid) = match found.map(|r| (r, r.pid())) {
            // 向こうが起動の途中ならウィンドウがまだない。終了を頼んだ後なら、終わるのを待つ
            None | Some((_, None)) => {
                if waiting.is_none() && now >= find_deadline {
                    info!("常駐が動いているが、そのウィンドウが見つからないので終了");
                    return Start::Quit;
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Some((r, Some(pid))) => (r, pid),
        };
        // 終了を頼んだ相手がまだ動いている
        if waiting == Some(pid) {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        // 確かめている途中で相手が終わった・替わったときは、諦めずに探し直す（同時に起動したとき）
        let gone = || resident.pid() != Some(pid);
        if !is_resident_process(pid) {
            if gone() {
                continue;
            }
            info!(
                "同じ名前のウィンドウの持ち主（pid {pid}）が ShutdownLens の常駐ではないので終了"
            );
            return Start::Quit;
        }
        let answer = resident.version(QUERY_VERSION_TIMEOUT);
        let their = answer.and_then(instance::version_text);
        match instance::decide(answer, ours) {
            Takeover::GiveUp => {
                if gone() {
                    continue;
                }
                info!("動いている常駐が版の問い合わせに答えないので終了（答え: {answer:?}）");
                return Start::Quit;
            }
            Takeover::Defer => {
                info!(
                    "同じか新しい版（{}）が動いているので終了",
                    their.as_deref().unwrap_or("?")
                );
                if !resident.tell_another_started(ours) {
                    warn!("動いている常駐に知らせられない");
                }
                return Start::Quit;
            }
            Takeover::Replace => {
                info!(
                    "古い版（{}、pid {pid}）が動いているので、終了を頼んで入れ替える",
                    their.as_deref().unwrap_or("0.3 以前")
                );
                let exe = sys::process::exe_path(pid);
                // 問い合わせの間にウィンドウが別のものに替わっていないか、送る直前に確かめる
                if gone() {
                    continue;
                }
                if !resident.request_exit() {
                    if gone() {
                        continue;
                    }
                    warn!("古い常駐に終了を頼めないので終了");
                    return Start::Quit;
                }
                waiting = Some(pid);
                match &mut asked {
                    Some(r) => r.exes.extend(exe),
                    None => {
                        asked = Some(Replaced {
                            version: their,
                            exes: exe.into_iter().collect(),
                        })
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
/// 起動したときに、動いている常駐のウィンドウを探す時間（向こうが起動の途中のとき）
const FIND_RESIDENT_WAIT: Duration = Duration::from_secs(3);
/// 版の問い合わせの時間切れ
const QUERY_VERSION_TIMEOUT: Duration = Duration::from_secs(2);
/// 古い常駐に終了を頼んでから、終わるのを待つ時間
const REPLACE_WAIT: Duration = Duration::from_secs(10);
/// 自動起動を聞いたことの印（このファイルがあれば二度と聞かない）
const ASKED_MARKER: &str = "autostart-asked";

const ID_STATUS: u32 = 1;
const ID_CHECK: u32 = 2;
const ID_REPORT: u32 = 3;
const ID_AUTOSTART: u32 = 4;
const ID_EXIT: u32 = 5;
const ID_HISTORY: u32 = 6;
const ID_PROPOSALS: u32 = 7;
const ID_SETTINGS: u32 = 8;
const ID_PAUSE_ONCE: u32 = 9;
const ID_PAUSE_TODAY: u32 = 10;
const ID_RESUME: u32 = 11;
const ID_STATUS_PAGE: u32 = 12;
/// 別スレッドの「今チェック」が終わった知らせ（`WindowRef::post` の ID）
const MSG_CHECK_DONE: u32 = 1;
/// 学習リストの候補を聞き終わった知らせ
const MSG_PROPOSALS_DONE: u32 = 2;
/// 「状態と設定」で設定を読み直した知らせ（ツールチップを新しい設定に合わせる）
const MSG_STATUS_DONE: u32 = 3;
/// 起動時に知らせることの、次の 1 件を出す知らせ
const MSG_NEXT_NOTICE: u32 = 4;
/// 起動時に知らせることが複数あるときに空ける間（出せなかったときにやり直す間も同じ）
const NOTICE_INTERVAL: Duration = Duration::from_secs(10);
/// これより長く終わらない「今チェック」は見捨てて、やり直せるようにする
const CHECK_STALE: Duration = Duration::from_secs(30);
/// 閉じてから続行の確認に、これより後で答えたら、シャットダウンはやり直さない（閉じるだけ）
const CLOSE_ANSWER_LIMIT: Duration = Duration::from_secs(10 * 60);
/// WM_ENDSESSION で状態ファイルを書き終わるのを待つ最長時間
const END_WRITE_WAIT: Duration = Duration::from_millis(300);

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

/// 閉じてから続行で、シャットダウンをやり直さない（開発用。SPEC 4.7）
fn dry_run() -> bool {
    std::env::var("SHUTDOWN_LENS_DRY_RUN").is_ok_and(|v| v == "1")
}

/// 直近の WM_QUERYENDSESSION の結果（`--simulate` の表示用）。
pub struct LastQuery {
    pub decision: Decision,
    pub elapsed: Duration,
}

thread_local! {
    static LAST_QUERY: RefCell<Option<LastQuery>> = const { RefCell::new(None) };
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 現地時刻の今日の日付（`2026-12-15`）。
fn today() -> String {
    sys::tz::SystemTimeZone.to_local(Timestamp::now()).date()
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 名前付きのスレッドで `f` を動かす。作れなければログだけ残す。
fn spawn_quietly(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        warn!("スレッド {name} を作れない: {e}");
    }
}

struct Icons {
    normal: HICON,
    attention: HICON,
    paused: HICON,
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
            paused: make(icon::PAUSED),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BalloonTarget {
    None,
    Report,
}

/// 状態ファイル。`path` が `None`（--simulate）なら書かない。
#[derive(Clone)]
struct StateFile {
    path: Option<PathBuf>,
    state: Arc<Mutex<GuardState>>,
}

impl StateFile {
    /// 中身を変えて、ファイルに書く（書けなくてもログだけ）。
    fn update(&self, f: impl FnOnce(&mut GuardState)) {
        let mut s = lock(&self.state);
        f(&mut s);
        if let Some(path) = &self.path
            && let Err(e) = history::write_json(path, &*s)
        {
            warn!("状態ファイルを書けない: {e}");
        }
    }

    /// 鍵を持った状態で `cond` を確かめ、true のときだけ変えて書く。
    fn update_if(&self, cond: impl FnOnce() -> bool, f: impl FnOnce(&mut GuardState)) {
        let mut s = lock(&self.state);
        if !cond() {
            return;
        }
        f(&mut s);
        if let Some(path) = &self.path
            && let Err(e) = history::write_json(path, &*s)
        {
            warn!("状態ファイルを書けない: {e}");
        }
    }

    /// 別スレッドで書く。そのときまでに次の問い合わせ（番号 `seq` より後）が来ていたら書かない。
    fn update_in_background(
        &self,
        current_seq: &Arc<AtomicU64>,
        seq: u64,
        f: impl FnOnce(&mut GuardState) + Send + 'static,
    ) {
        let me = self.clone();
        let current = Arc::clone(current_seq);
        spawn_quietly("state-write", move || {
            me.update_if(|| current.load(Ordering::SeqCst) == seq, f)
        });
    }
}

/// 一時停止。`path` が `None`（--simulate）なら書かない。
#[derive(Clone)]
struct PauseFile {
    pause: Arc<Mutex<Pause>>,
    /// 書き込みを 1 つのスレッドで順に行う（古い状態が後から書かれないように）
    writer: Option<mpsc::Sender<Pause>>,
}

impl PauseFile {
    fn new(path: Option<PathBuf>, initial: Pause) -> Self {
        let writer = path.map(|path| {
            let (tx, rx) = mpsc::channel::<Pause>();
            spawn_quietly("pause-write", move || {
                while let Ok(mut latest) = rx.recv() {
                    // たまっていれば最後の状態だけを書く
                    while let Ok(next) = rx.try_recv() {
                        latest = next;
                    }
                    if let Err(e) = history::write_json(&path, &latest) {
                        warn!("一時停止の状態を書けない: {e}");
                    }
                }
            });
            tx
        });
        Self {
            pause: Arc::new(Mutex::new(initial)),
            writer,
        }
    }

    fn set(&self, p: Pause) {
        *lock(&self.pause) = p.clone();
        if let Some(tx) = &self.writer {
            let _ = tx.send(p);
        }
    }

    fn active(&self) -> bool {
        lock(&self.pause).active(&today())
    }
}

struct App {
    lang: Lang,
    version: &'static str,
    simulate: bool,
    /// 判定の材料（学習リストは承認で変わる）
    inputs: Arc<Mutex<Inputs>>,
    /// 最後に読んだ設定（メニューの表示用。判定のたびに読み直す）
    config: Arc<Mutex<Config>>,
    state: StateFile,
    pause: PauseFile,
    /// 閉じてから続行のやり直しを 1 回だけ素通しにする
    resume_once: Arc<AtomicBool>,
    /// 閉じてから続行が進行中（同時に 1 つだけ）
    close_running: Arc<AtomicBool>,
    /// WM_QUERYENDSESSION の番号（期限切れの判定スレッドの記録を捨てるため）
    query_seq: Arc<AtomicU64>,
    /// 最後に知らせた設定の誤り（同じ誤りを何度も知らせない）
    config_notice: Arc<Mutex<Option<String>>>,
    /// Guard で止めた候補と元の操作（WM_ENDSESSION で使う）
    blocked: Option<(Vec<Candidate>, Option<ShutdownKind>)>,
    report_path: Option<PathBuf>,
    /// 前回のシャットダウンに問題があり、まだレポートを開いていないときの見出し
    attention: Option<String>,
    /// 起動時に知らせることのうち、まだ出していないもの
    notices: Arc<Mutex<NoticeQueue>>,
    /// 学習リストに提案する exe（パス、回数）
    proposals: Arc<Mutex<Vec<(String, u32)>>>,
    proposals_running: bool,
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
    /// 開発・確認用の別名の常駐（SPEC 4.8。Guard は止めず、自動起動にも触れない）
    dev_instance: bool,
    /// 常駐を始めた時刻（Unix ミリ秒。「状態と設定」用。状態ファイルの鍵は書き込み中に持たれるので、UI スレッドでは読まない）
    started_at: i64,
}

/// 「今チェック」の結果（実行の番号と、候補またはエラー）
type CheckSlot = Arc<Mutex<Option<(u64, Result<Vec<Candidate>, String>)>>>;

impl App {
    fn new(lang: Lang, version: &'static str, simulate: bool) -> Self {
        Self {
            lang,
            version,
            simulate,
            inputs: Arc::default(),
            config: Arc::default(),
            state: StateFile {
                path: None,
                state: Arc::default(),
            },
            pause: PauseFile::new(None, Pause::default()),
            resume_once: Arc::default(),
            close_running: Arc::default(),
            query_seq: Arc::default(),
            config_notice: Arc::default(),
            blocked: None,
            report_path: None,
            attention: None,
            notices: Arc::default(),
            proposals: Arc::default(),
            proposals_running: false,
            icons: None,
            icon_shown: false,
            check_result: CheckSlot::default(),
            check_started: None,
            check_gen: 0,
            autostart_on: Arc::default(),
            autostart_lock: Arc::default(),
            balloon: BalloonTarget::None,
            started_at: 0,
            dev_instance: false,
        }
    }

    fn current_icon(&self) -> HICON {
        match &self.icons {
            Some(i) if self.pause.active() => i.paused,
            Some(i) if self.attention.is_some() => i.attention,
            Some(i) => i.normal,
            None => HICON::default(),
        }
    }

    fn tip(&self) -> String {
        if self.pause.active() {
            self.lang.status_paused(self.version)
        } else {
            let mode = lock(&self.config).mode;
            self.lang
                .tray_tip(self.version, mode, self.attention.as_deref())
        }
    }

    fn refresh_icon(&self, hwnd: HWND) {
        if self.icon_shown {
            window::tray_update(hwnd, self.current_icon(), &self.tip());
        }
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
            self.refresh_icon(hwnd);
        }
    }

    /// 履歴を HTML にして開く（別スレッド）。
    fn open_history(&self) {
        let (lang, version) = (self.lang, self.version);
        spawn_quietly("history", move || {
            let (Some(src), Some(dir)) = (paths::history_file(), paths::data_dir()) else {
                return;
            };
            let entries = history::read_history(&src);
            let env = DisplayEnv::new(lang, version);
            let html = render::history_html(&entries, &env.context());
            let out = dir.join("history.html");
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&out, html)) {
                warn!("履歴を書けない: {e}");
                return;
            }
            sys::shell::open_in_background(out, |e| warn!("履歴を開けない: {e}"));
        });
    }

    /// 「状態と設定」を HTML にして開く（SPEC 4.8。ファイル・レジストリ・イベントログは別スレッドで読む）。
    fn open_status_page(&self, hwnd: HWND) {
        let (lang, version) = (self.lang, self.version);
        let resident = status::Resident::This {
            pid: std::process::id(),
            started_at: Some(self.started_at).filter(|t| *t > 0),
        };
        let known = status::Known {
            proposals: Some(lock(&self.proposals).len()),
            watched: Some(lock(&self.inputs).delayed.len()),
        };
        let config_slot = Arc::clone(&self.config);
        let target = WindowRef::new(hwnd);
        spawn_quietly("status-page", move || {
            let st = status::collect(version, resident, known);
            // 読み直した設定をメニューとツールチップにも使う（読めないときは前のまま）
            if !matches!(st.config_state, status::ConfigState::Error(_)) {
                *lock(&config_slot) = st.config.clone();
                target.post(MSG_STATUS_DONE);
            }
            let Some(dir) = paths::data_dir() else {
                return;
            };
            let env = DisplayEnv::new(lang, version);
            let html = status::html(&st, &env.context());
            let out = dir.join("status.html");
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&out, html)) {
                warn!("状態と設定を書けない: {e}");
                return;
            }
            sys::shell::open_in_background(out, |e| warn!("状態と設定を開けない: {e}"));
        });
    }

    /// 設定ファイルを開く（なければ雛形を書く。別スレッド）。
    fn open_settings(&self) {
        spawn_quietly("settings", || {
            let Some(path) = paths::config_file() else {
                return;
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // ないときだけ雛形を書く（create_new：あれば何もしない。確かめてから書く間の上書きを避ける）
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut f) => {
                    use std::io::Write as _;
                    if let Err(e) = f.write_all(config::TEMPLATE.as_bytes()) {
                        warn!("設定ファイルを作れない: {e}");
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    warn!("設定ファイルを作れない: {e}");
                    return;
                }
            }
            // メモ帳はシステムフォルダーの絶対パスで起動する
            let Some(notepad) = sys::shell::system_directory().map(|d| d.join("notepad.exe"))
            else {
                warn!("システムフォルダーが分からないので、メモ帳を起動しない");
                return;
            };
            if let Err(e) = std::process::Command::new(notepad).arg(&path).spawn() {
                warn!("メモ帳を起動できない: {e}");
            }
        });
    }

    /// 素通しを記録して true を返す。
    fn record_pass(&self, lparam: u32, pass: Pass, start: Instant) -> bool {
        let elapsed = start.elapsed();
        let started_ms = now_ms() - elapsed.as_millis() as i64;
        info!(
            "WM_QUERYENDSESSION lParam=0x{lparam:08X}: 素通し（{}）{} ms",
            self.lang.pass_reason(&pass).replace(['\r', '\n'], " "),
            elapsed.as_millis()
        );
        // 判定スレッドが書いた「判定中」を、最終の判定で書き直す（待たない）
        let detail = self.lang.pass_reason(&pass);
        let notify = pass == Pass::ModeNotify;
        let decision = if notify {
            QueryDecision::Notify
        } else {
            QueryDecision::Pass
        };
        // record_pass は UI スレッドで、問い合わせの処理の中で呼ばれるので、いまの番号がこの問い合わせのもの
        let seq = self.query_seq.load(Ordering::SeqCst);
        self.state
            .update_in_background(&self.query_seq, seq, move |s| match s.query.as_mut() {
                // 今回の判定スレッドが書いた記録なら、判定だけ書き直す
                Some(q) if q.at >= started_ms - 1_000 => {
                    q.decision = decision;
                    q.detail = detail;
                }
                // 判定スレッドを動かさずに素通しした（lParam・一時停止など）。新しく記録する
                _ => {
                    s.query = Some(QueryRecord {
                        at: started_ms,
                        lparam,
                        decision,
                        detail,
                        candidates: Vec::new(),
                    });
                    s.end = None;
                }
            });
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
        let inputs = Arc::clone(&self.inputs);
        let config_slot = Arc::clone(&self.config);
        let slot = Arc::clone(&self.check_result);
        let target = WindowRef::new(hwnd);
        let spawned = std::thread::Builder::new()
            .name("check-now".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| {
                    let loaded = config::load(paths::config_file().as_deref());
                    *lock(&config_slot) = loaded.config.clone();
                    let inputs = lock(&inputs).clone();
                    guard::scan(&inputs, &loaded.config)
                })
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
                let watch: Vec<Candidate> = cands
                    .iter()
                    .filter(|c| c.level == Level::Watch)
                    .cloned()
                    .collect();
                let watch = render::unique_labels(&watch, self.lang).len();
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
        let lock_ = Arc::clone(&self.autostart_lock);
        spawn_quietly("autostart", move || {
            // 読んでから書くまでを 1 つずつ（続けて押されても食い違わない）
            let _guard = lock(&lock_);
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

    /// 学習リストの候補を 1 件ずつ聞く（別スレッド）。
    fn ask_proposals(&mut self, hwnd: HWND) {
        if self.proposals_running {
            return;
        }
        self.proposals_running = true;
        let lang = self.lang;
        let proposals = Arc::clone(&self.proposals);
        let inputs = Arc::clone(&self.inputs);
        let target = WindowRef::new(hwnd);
        spawn_quietly("proposals", move || {
            let Some(path) = paths::learned_file() else {
                target.post(MSG_PROPOSALS_DONE);
                return;
            };
            let list = lock(&proposals).clone();
            for (exe_path, count) in list {
                let name = crate::report::file_name(&exe_path).to_string();
                let question = lang.proposal_question(&name, &exe_path, count);
                let approved = window::ask_yes_no(&question, "ShutdownLens");
                if approved {
                    lock(&inputs).learned.insert(exe_path.clone());
                }
                lock(&proposals).retain(|(p, _)| *p != exe_path);
                let result = history::update_learned(&path, |l| {
                    let list = if approved {
                        &mut l.approved
                    } else {
                        &mut l.rejected
                    };
                    list.push(exe_path);
                });
                if let Err(e) = result {
                    warn!("学習リストを書けない: {e}");
                }
            }
            target.post(MSG_PROPOSALS_DONE);
        });
    }

    /// 起動時に知らせることを 1 件出し、出せたときだけ「知らせ済み」と記録する。
    fn show_next_notice(&mut self, hwnd: HWND) {
        // アイコンがなければ通知は出ない（出せるようになってから出す）
        if !self.icon_shown {
            return;
        }
        let shown = lock(&self.notices).show_next(
            |subject| match subject {
                // Guard の判定のときに、同じ誤りをもう知らせた
                Subject::ConfigError(e) => lock(&self.config_notice).as_ref() == Some(e),
                // もうすべて答えてもらった
                Subject::Proposals(_) => lock(&self.proposals).is_empty(),
                Subject::Report | Subject::Replaced => false,
            },
            |n| window::tray_balloon(hwnd, &n.title, &n.body, n.warning),
        );
        let Some(notice) = shown else {
            return;
        };
        info!("起動時の通知を出した: {}", notice.title);
        self.balloon = BalloonTarget::None;
        match notice.subject {
            Subject::Report => self.balloon = BalloonTarget::Report,
            Subject::ConfigError(e) => *lock(&self.config_notice) = Some(e),
            Subject::Replaced => {}
            Subject::Proposals(paths) => spawn_quietly("proposals-notified", move || {
                if let Some(p) = paths::learned_file()
                    && let Err(e) = history::update_learned(&p, |l| l.notified.extend(paths))
                {
                    warn!("学習リストを書けない: {e}");
                }
            }),
        }
    }

    /// 出していない知らせがなくなるまで、間を空けて `MSG_NEXT_NOTICE` を送る（別スレッド）。
    /// メニューの表示中などで受け取られなかったときも、次の回でやり直される。
    fn schedule_notices(&self, hwnd: HWND) {
        let notices = Arc::clone(&self.notices);
        let target = WindowRef::new(hwnd);
        if lock(&notices).is_empty() {
            return;
        }
        spawn_quietly("notices", move || {
            loop {
                std::thread::sleep(NOTICE_INTERVAL);
                if lock(&notices).is_empty() || !target.post(MSG_NEXT_NOTICE) {
                    return;
                }
            }
        });
    }

    fn show_menu(&mut self, hwnd: HWND) {
        let lang = self.lang;
        let paused = self.pause.active();
        let mode = lock(&self.config).mode;
        let watched = lock(&self.inputs).delayed.len();
        let status = if paused {
            lang.status_paused(self.version)
        } else {
            lang.status_mode(self.version, mode, watched)
        };
        let n_proposals = lock(&self.proposals).len();
        let proposals_text = lang.menu_proposals(n_proposals);
        let autostart_on = self.autostart_on.load(Ordering::Relaxed);
        let sep = || MenuItem {
            id: 0,
            text: "",
            kind: MenuKind::Separator,
        };
        let item = |id, text, enabled: bool| MenuItem {
            id,
            text,
            kind: if enabled {
                MenuKind::Normal
            } else {
                MenuKind::Disabled
            },
        };
        let mut items = vec![
            item(ID_STATUS, &status, false),
            item(ID_STATUS_PAGE, lang.menu_status_page(), true),
            sep(),
            item(ID_CHECK, lang.menu_check(), true),
            item(ID_REPORT, lang.menu_report(), self.report_path.is_some()),
            item(ID_HISTORY, lang.menu_history(), true),
        ];
        if n_proposals > 0 && !self.proposals_running {
            items.push(item(ID_PROPOSALS, &proposals_text, true));
        }
        items.push(sep());
        if paused {
            items.push(item(ID_RESUME, lang.menu_resume(), true));
        } else {
            items.push(item(ID_PAUSE_ONCE, lang.menu_pause_once(), true));
            items.push(item(ID_PAUSE_TODAY, lang.menu_pause_today(), true));
        }
        items.push(item(ID_SETTINGS, lang.menu_settings(), true));
        items.push(MenuItem {
            id: ID_AUTOSTART,
            text: lang.menu_autostart(),
            // 開発用の別名の常駐は自動起動に触れない
            kind: match (self.dev_instance, autostart_on) {
                (true, _) => MenuKind::Disabled,
                (false, true) => MenuKind::Checked,
                (false, false) => MenuKind::Normal,
            },
        });
        items.push(sep());
        items.push(item(ID_EXIT, lang.menu_exit(), true));

        match window::popup_menu(hwnd, &items) {
            Some(ID_STATUS_PAGE) => self.open_status_page(hwnd),
            Some(ID_CHECK) => self.check_now(hwnd),
            Some(ID_REPORT) => self.open_report(hwnd),
            Some(ID_HISTORY) => self.open_history(),
            Some(ID_PROPOSALS) => self.ask_proposals(hwnd),
            Some(ID_SETTINGS) => self.open_settings(),
            Some(ID_AUTOSTART) => self.toggle_autostart(),
            Some(ID_PAUSE_ONCE) => {
                self.pause.set(Pause {
                    once: true,
                    day: None,
                });
                self.refresh_icon(hwnd);
            }
            Some(ID_PAUSE_TODAY) => {
                self.pause.set(Pause {
                    once: false,
                    day: Some(today()),
                });
                self.refresh_icon(hwnd);
            }
            Some(ID_RESUME) => {
                self.pause.set(Pause::default());
                self.refresh_icon(hwnd);
            }
            Some(ID_EXIT) => {
                info!("メニューから終了");
                window::destroy(hwnd);
            }
            _ => {}
        }
    }

    /// 初めての起動なら、自動起動を登録するか聞く（1 回だけ）。
    /// ファイル・レジストリ・ダイアログはすべて別スレッドで行う（UI スレッドを止めない）。
    fn ask_autostart_once(&self) {
        let lang = self.lang;
        let state = Arc::clone(&self.autostart_on);
        let lock_ = Arc::clone(&self.autostart_lock);
        spawn_quietly("autostart-ask", move || {
            let _guard = lock(&lock_);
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

    /// 止めた後にキャンセルされたら、閉じてから続行するか聞く（別スレッド。SPEC 4.7）。
    fn offer_close_and_continue(
        &self,
        hwnd: HWND,
        cands: Vec<Candidate>,
        kind: Option<ShutdownKind>,
    ) {
        let target = WindowRef::new(hwnd);
        // 確認からやり直しまでを同時に 1 つだけにする（2 つ目の確認は出さない）
        if self.close_running.swap(true, Ordering::SeqCst) {
            let names = render::names_summary(&cands, self.lang, 3);
            target.balloon(
                self.lang.blocked_title(),
                &self.lang.blocked_body(&names),
                true,
            );
            return;
        }
        // 終わったら（途中で戻っても、スレッドを作れなくても）進行中の印を下ろす
        struct Done(Arc<AtomicBool>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let done = Done(Arc::clone(&self.close_running));
        let lang = self.lang;
        let grace_secs = lock(&self.config).close.grace_seconds;
        let grace = Duration::from_secs(u64::from(grace_secs));
        let resume_once = Arc::clone(&self.resume_once);
        let state = self.state.clone();
        // 確認を出した時点の問い合わせの番号。答えるまでに新しい問い合わせがあれば、やり直さない
        let query_seq = Arc::clone(&self.query_seq);
        let seq_at_offer = query_seq.load(Ordering::SeqCst);
        let offered_at = Instant::now();
        spawn_quietly("close-and-continue", move || {
            let _done = done;
            let profile = paths::user_profile();

            // 呼び名ごとに、数とパスを示す（同じ名前の複数のプロセスも数で分かるように。パスは違うものをすべて）
            let mut lines: Vec<String> = Vec::new();
            for (label, n) in render::unique_labels(&cands, lang) {
                let mut paths_of: Vec<String> = Vec::new();
                for c in cands
                    .iter()
                    .filter(|c| render::candidate_label(c, lang) == label)
                {
                    if let Some(p) = c.exe_path.as_deref() {
                        let masked = mask_text(p, profile.as_deref());
                        if !paths_of.contains(&masked) {
                            paths_of.push(masked);
                        }
                    }
                }
                let path = paths_of.join("\n   ");
                let count = if n > 1 {
                    format!(" ×{n}")
                } else {
                    String::new()
                };
                lines.push(format!("・{label}{count}\n   {path}"));
            }
            let op = match &kind {
                Some(ShutdownKind::Restart) => Some(Operation::Restart),
                Some(ShutdownKind::PowerOff) => Some(Operation::PowerOff),
                _ => None,
            };
            let kind_text = op.map(|_| lang.kind(kind.as_ref().unwrap_or(&ShutdownKind::PowerOff)));
            let question = lang.close_question(&lines.join("\n"), kind_text.as_deref(), grace_secs);
            if !window::ask_yes_no(&question, "ShutdownLens") {
                info!("閉じてから続行：そのまま");
                return;
            }

            let mut failed = Vec::new();
            for c in &cands {
                let Some(path) = c.exe_path.as_deref() else {
                    continue;
                };
                match sys::power::close_process(c.pid, path, c.created, grace) {
                    CloseResult::Closed | CloseResult::AlreadyGone => {}
                    CloseResult::Failed(e) => {
                        warn!(
                            "閉じられない: pid {} {}: {e}",
                            c.pid,
                            mask_text(path, profile.as_deref())
                        );
                        failed.push(render::candidate_label(c, lang));
                    }
                }
            }
            if !failed.is_empty() {
                target.balloon(
                    lang.close_failed_title(),
                    &lang.close_failed_body(&failed.join("、")),
                    true,
                );
                return;
            }
            state.update(|s| s.closed_and_continued = true);
            // 答えるまでに新しいシャットダウンの問い合わせがあった、または時間がたちすぎたら、やり直さない
            let stale = query_seq.load(Ordering::SeqCst) != seq_at_offer
                || offered_at.elapsed() > CLOSE_ANSWER_LIMIT;
            match op {
                Some(op) if stale => {
                    info!(
                        "閉じてから続行：確認から時間がたったか新しい問い合わせがあったので {op:?} はやり直さない"
                    );
                    target.balloon(lang.closed_title(), lang.closed_body_stale(), false);
                }
                Some(op) if !dry_run() => {
                    info!("閉じてから続行：{op:?} をやり直す");
                    // 進行中は 1 つだけなので、この印を下ろせるのはこの処理だけ
                    resume_once.store(true, Ordering::SeqCst);
                    if let Err(e) = sys::power::initiate(op) {
                        resume_once.store(false, Ordering::SeqCst);
                        warn!("シャットダウンをやり直せない: {e}");
                        target.balloon(lang.closed_title(), lang.closed_body(false), true);
                    }
                }
                Some(op) => {
                    info!("閉じてから続行：DRY RUN のため {op:?} はやり直さない");
                    target.balloon(lang.closed_title(), lang.closed_body(true), false);
                }
                None => target.balloon(lang.closed_title(), lang.closed_body(false), false),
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
        self.show_next_notice(hwnd);
        self.schedule_notices(hwnd);
        if !self.dev_instance {
            self.ask_autostart_once();
        }
    }

    fn query_end_session(&mut self, hwnd: HWND, lparam: u32) -> bool {
        let start = Instant::now();
        // 問い合わせごとの番号。期限を過ぎた判定スレッドや古い記録が、後の記録を上書きしないように使う
        let seq = self.query_seq.fetch_add(1, Ordering::SeqCst) + 1;
        // 開発用の別名の常駐は止めない（通常の常駐と二重に止めたり、聞いたりしないように）
        if self.dev_instance {
            return self.record_pass(lparam, Pass::DevInstance, start);
        }
        if !self.simulate && !self.icon_shown {
            return self.record_pass(lparam, Pass::NoTrayIcon, start);
        }
        if guard::check_flags(lparam).is_none() {
            if self.resume_once.swap(false, Ordering::SeqCst) {
                return self.record_pass(lparam, Pass::Resumed, start);
            }
            if !self.simulate && self.pause.active() {
                // 「次の 1 回だけ」はここで使い切る
                if lock(&self.pause.pause).once {
                    self.pause.set(Pause::default());
                }
                return self.record_pass(lparam, Pass::Paused, start);
            }
        }

        let inputs = Arc::clone(&self.inputs);
        let config_slot = Arc::clone(&self.config);
        let config_notice = Arc::clone(&self.config_notice);
        let state = self.state.clone();
        let simulate = self.simulate;
        let fault = if simulate { Fault::from_env() } else { None };
        let current_seq = Arc::clone(&self.query_seq);
        let received_at = now_ms();
        let target = WindowRef::new(hwnd);
        // 問い合わせを受けた時刻から 1 秒。判定も、理由文の登録も、この中で終える。
        // 設定の読み込み・理由文の作成・状態ファイルの記録は判定スレッドで行う
        let deadline = start + guard::TIME_LIMIT;
        let lang = self.lang;
        let decision = guard::evaluate(lparam, deadline, move || {
            if let Some(f) = fault {
                f.apply()?;
            }
            let loaded = config::load(paths::config_file().as_deref());
            if let Some(err) = loaded.error {
                // 設定が読めないときは止めない（既定値で止めると、off や ignore が効かなくなる）
                let masked = mask_text(&err, paths::user_profile().as_deref());
                notify_config_error_once(&config_notice, &masked, lang, target, simulate);
                // 判定の理由としてログに出るので 1 行にする
                bail!("config.toml: {}", masked.replace(['\r', '\n'], " "));
            }
            *lock(&config_notice) = None;
            *lock(&config_slot) = loaded.config.clone();
            let inputs = lock(&inputs).clone();
            let mut findings = guard::collect(&inputs, &loaded.config)?;
            findings.reason = render::block_reason(&findings.to_block, lang);
            let candidates: Vec<String> = render::unique_labels(&findings.to_block, lang)
                .into_iter()
                .map(|(l, _)| l)
                .collect();
            state.update_if(
                || current_seq.load(Ordering::SeqCst) == seq && Instant::now() < deadline,
                |s| {
                    s.query = Some(QueryRecord {
                        at: received_at,
                        lparam,
                        decision: QueryDecision::Checking,
                        detail: String::new(),
                        candidates,
                    });
                    s.end = None;
                    s.closed_and_continued = false;
                },
            );
            Ok(findings)
        });

        match decision {
            Decision::Allow(pass) => self.record_pass(lparam, pass, start),
            Decision::Block { .. } if Instant::now() >= deadline => {
                self.record_pass(lparam, Pass::TimedOut, start)
            }
            Decision::Block {
                candidates,
                reason,
                kind,
            } => {
                if !window::block_reason_set(hwnd, &reason) {
                    warn!("理由文を設定できないので素通し");
                    return self.record_pass(
                        lparam,
                        Pass::Failed("ShutdownBlockReasonCreate".into()),
                        start,
                    );
                }
                info!("WM_QUERYENDSESSION: 止める（{reason}）");
                self.blocked = Some((candidates.clone(), kind.clone()));
                LAST_QUERY.with(|l| {
                    *l.borrow_mut() = Some(LastQuery {
                        decision: Decision::Block {
                            candidates,
                            reason,
                            kind,
                        },
                        elapsed: start.elapsed(),
                    })
                });
                // FALSE を返す直前にもう一度期限を確かめる。過ぎていたら取り消して素通し
                if Instant::now() >= deadline {
                    window::block_reason_clear(hwnd);
                    self.blocked = None;
                    return self.record_pass(lparam, Pass::TimedOut, start);
                }
                self.state.update_in_background(&self.query_seq, seq, |s| {
                    if let Some(q) = s.query.as_mut() {
                        q.decision = QueryDecision::Block;
                    }
                });
                false
            }
        }
    }

    fn end_session(&mut self, hwnd: HWND, ending: bool) {
        window::block_reason_clear(hwnd);
        // 状態ファイルは別スレッドで書き、最大 300 ms だけ待つ（シャットダウンを遅らせない）
        if !self.simulate {
            let (tx, rx) = mpsc::channel();
            let state = self.state.clone();
            // この WM_ENDSESSION は、いまの番号の問い合わせのもの。遅れて書くときに次の問い合わせが来ていたら書かない
            let seq = self.query_seq.load(Ordering::SeqCst);
            let current = Arc::clone(&self.query_seq);
            spawn_quietly("state-end", move || {
                state.update_if(
                    || current.load(Ordering::SeqCst) == seq,
                    |s| {
                        s.end = Some(EndRecord {
                            at: now_ms(),
                            ending,
                        });
                    },
                );
                let _ = tx.send(());
            });
            let _ = rx.recv_timeout(END_WRITE_WAIT);
        }
        let Some((cands, kind)) = self.blocked.take() else {
            return;
        };
        info!("WM_ENDSESSION: ending={ending}");
        if !ending && !self.simulate {
            self.offer_close_and_continue(hwnd, cands, kind);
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
        match id {
            MSG_CHECK_DONE => self.show_check_result(hwnd),
            MSG_PROPOSALS_DONE => self.proposals_running = false,
            MSG_STATUS_DONE => self.refresh_icon(hwnd),
            MSG_NEXT_NOTICE => self.show_next_notice(hwnd),
            _ => {}
        }
    }

    fn another_started(&mut self, hwnd: HWND, their_version: u32) {
        if self.simulate || !self.icon_shown {
            return;
        }
        let their = instance::version_text(their_version);
        info!(
            "別の ShutdownLens（{}）が起動しようとして、こちらに譲った",
            their.as_deref().unwrap_or("?")
        );
        let exe = std::env::current_exe()
            .map(|p| mask_text(&p.display().to_string(), paths::user_profile().as_deref()))
            .unwrap_or_default();
        let (title, body) = self
            .lang
            .already_running(self.version, their.as_deref(), &exe);
        window::tray_balloon(hwnd, &title, &body, false);
        self.balloon = BalloonTarget::None;
    }
}

/// 設定の誤りを、同じ内容なら 1 回だけトレイ通知で知らせる（別スレッドで出す）。
fn notify_config_error_once(
    notice: &Mutex<Option<String>>,
    masked: &str,
    lang: Lang,
    target: WindowRef,
    simulate: bool,
) {
    let mut last = lock(notice);
    if last.as_deref() == Some(masked) {
        return;
    }
    *last = Some(masked.to_string());
    warn!(
        "設定ファイルを読めない（読めるまで止めない）: {}",
        masked.replace(['\r', '\n'], " ")
    );
    if simulate {
        return;
    }
    let body = lang.config_error_body(masked);
    spawn_quietly("config-notice", move || {
        target.balloon(lang.config_error_title(), &body, true);
    });
}

/// Run キーに書くコマンド（自分の exe を引用符で囲む）。
fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

fn autostart_enabled(cmd: &str) -> bool {
    sys::autostart::get().is_some_and(|v| status::same_command(&v, cmd))
}

/// 入れ替えた古い常駐の exe（`old_exes` のどれか）が自動起動に登録されていたら、`new_command`
/// （引用符付きのこの exe）に登録し直す。移したら true。登録が別の exe を指していれば触らない。
fn move_autostart(old_exes: &[String], new_command: &str) -> bool {
    let Some(registered) = sys::autostart::get() else {
        return false;
    };
    let was_old = old_exes
        .iter()
        .any(|old| status::same_command(&registered, &format!("\"{old}\"")));
    if !was_old || status::same_command(&registered, new_command) {
        return false;
    }
    match sys::autostart::set(new_command) {
        Ok(()) => {
            info!("自動起動の登録を、入れ替えた古い exe から新しい exe に移した");
            true
        }
        Err(e) => {
            warn!("自動起動の登録を移せない: {e}");
            false
        }
    }
}

/// 常駐する。メニューの「終了」か、シャットダウンまで戻らない。
pub fn run(lang: Lang, version: &'static str) -> Result<()> {
    let names = InstanceNames::from_env()?;
    let ours = instance::version_code(version).unwrap_or(0);
    let (_lock, replaced) = match start_instance(&names, ours) {
        Start::Fresh(l) => (l, None),
        Start::Replaced(l, old) => (l, Some(old)),
        Start::Quit => return Ok(()),
    };
    info!(
        "常駐を始める（{version}{}）",
        if names.dev {
            "、開発用の別名"
        } else {
            ""
        }
    );
    let env = DisplayEnv::new(lang, version);
    let mut app = App::new(lang, version, false);
    app.dev_instance = names.dev;
    if let Some(old) = replaced {
        // 古い常駐の exe が自動起動に登録されていたら、この exe に移す（次のログオンで古い版に戻らないように）
        let moved =
            !names.dev && autostart_command().is_some_and(|ours| move_autostart(&old.exes, &ours));
        let (title, body) = lang.replaced(old.version.as_deref(), version, moved);
        lock(&app.notices).push(Notice {
            subject: Subject::Replaced,
            title,
            body,
            warning: false,
        });
    }

    // ウィンドウを作る前に読む（このときはまだシャットダウンの問い合わせは来ない）
    let loaded = config::load(paths::config_file().as_deref());
    if let Some(err) = &loaded.error {
        // エラー文には設定の行がそのまま入るので、ユーザー名を伏せてから出す
        let masked = mask_text(err, paths::user_profile().as_deref());
        warn!(
            "設定ファイルを読めない（読めるまで止めない）: {}",
            masked.replace(['\r', '\n'], " ")
        );
        lock(&app.notices).push(Notice {
            title: lang.config_error_title().into(),
            body: lang.config_error_body(&masked),
            subject: Subject::ConfigError(masked),
            warning: true,
        });
    }
    let learned: Learned = paths::learned_file()
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();

    // 前回の起動中の状態ファイルを、上書きする前に読む
    let state_path = paths::state_file();
    let previous_state: Option<GuardState> = state_path.as_deref().and_then(history::read_json);

    let mut inputs = Inputs {
        delayed: Default::default(),
        learned: learned.approved_set(),
    };
    match reports::analyze_recent(&loaded.config, previous_state.as_ref()) {
        Ok(analysis) => {
            inputs.delayed = analysis.delayed();
            let report = &analysis.report;
            reports::record_history(report);
            if report.needs_attention() {
                app.attention = Some(render::headline(report, &env.context()));
            }
            match reports::save_html(report, &env, None) {
                Ok((path, created)) => {
                    // 同じシャットダウンでは 1 回だけ知らせる
                    if let Some(headline) = app.attention.as_ref().filter(|_| created) {
                        lock(&app.notices).push(Notice {
                            subject: Subject::Report,
                            title: headline.clone(),
                            body: lang.texts().notify_open_hint.into(),
                            warning: true,
                        });
                    }
                    app.report_path = Some(path);
                }
                Err(e) => warn!("レポートを保存できない: {e:#}"),
            }
            // 学習リストの候補
            let ignore = loaded.config.ignore_patterns();
            let interpreters = &loaded.config.detect.interpreters;
            let proposals = history::proposals(
                &analysis.delay_counts,
                &learned,
                |name| interpreters.iter().any(|i| i.eq_ignore_ascii_case(name)),
                |path| {
                    ignore
                        .iter()
                        .any(|p| p.matches(crate::report::file_name(path), Some(path)))
                },
            );
            let new: Vec<String> = proposals
                .iter()
                .map(|(p, _)| p.clone())
                .filter(|p| !learned.notified.contains(p))
                .collect();
            if !new.is_empty() {
                lock(&app.notices).push(Notice {
                    subject: Subject::Proposals(new),
                    title: lang.proposals_title().into(),
                    body: lang.proposals_body(proposals.len()),
                    warning: false,
                });
            }
            *lock(&app.proposals) = proposals;
        }
        // 読めなくても Guard（実績なし＝止めない）とトレイは動かす
        Err(e) => warn!("イベントログを読めない: {e:#}"),
    }
    info!(
        "記録のある exe: {} 件、学習リスト: {} 件",
        inputs.delayed.len(),
        inputs.learned.len()
    );

    // 今回の状態ファイルを始める
    app.started_at = now_ms();
    app.state = StateFile {
        path: state_path,
        state: Arc::new(Mutex::new(GuardState {
            started_at: app.started_at,
            ..Default::default()
        })),
    };
    app.state.update(|_| {});
    let pause_path = paths::pause_file();
    let saved_pause: Pause = pause_path
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();
    app.pause = PauseFile::new(pause_path, saved_pause);
    *lock(&app.inputs) = inputs;
    *lock(&app.config) = loaded.config;
    app.icons = Some(Icons::new());
    app.autostart_on = Arc::new(AtomicBool::new(
        autostart_command().is_some_and(|c| autostart_enabled(&c)),
    ));

    if !window::request_first_shutdown_notification() {
        warn!("SetProcessShutdownParameters に失敗");
    }
    window::create(CLASS_RESIDENT, &names.title, ours, Box::new(app))?;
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

/// 自分のウィンドウに WM_QUERYENDSESSION を送り、Guard の判定を確かめる。
/// 本物のシャットダウンは起こさず、状態ファイルや一時停止にも触らない。
pub fn simulate(lang: Lang, version: &'static str, lparam: u32) -> Result<Simulation> {
    let loaded = config::load(paths::config_file().as_deref());
    let learned: Learned = paths::learned_file()
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();
    let delayed = match reports::analyze_recent(&loaded.config, None) {
        Ok(a) => a.delayed(),
        Err(e) => {
            warn!("イベントログを読めない: {e:#}");
            Default::default()
        }
    };
    let app = App::new(lang, version, true);
    *lock(&app.inputs) = Inputs {
        delayed,
        learned: learned.approved_set(),
    };
    // 版の問い合わせには答えない（常駐ではないので）
    let hwnd = window::create(CLASS_SIMULATE, "ShutdownLens.simulate", 0, Box::new(app))?;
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
