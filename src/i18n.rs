//! ユーザーに見せる文言（日本語・英語）。文言はすべてここに置く。

use crate::report::{ShutdownKind, UnknownReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ja,
    En,
}

/// 「状態と設定」と `doctor` の項目名。
pub struct StatusLabels {
    pub title: &'static str,
    pub section_app: &'static str,
    pub section_settings: &'static str,
    pub section_guard: &'static str,
    pub section_env: &'static str,
    pub this_exe: &'static str,
    pub exe: &'static str,
    pub pid: &'static str,
    pub started: &'static str,
    pub resident: &'static str,
    pub resident_exe: &'static str,
    pub resident_this: &'static str,
    pub resident_none: &'static str,
    pub resident_old: &'static str,
    pub resident_no_answer: &'static str,
    pub config: &'static str,
    pub config_ok: &'static str,
    pub config_missing: &'static str,
    pub config_error_note: &'static str,
    pub default_value: &'static str,
    pub changed_value: &'static str,
    pub none: &'static str,
    pub pause: &'static str,
    pub autostart: &'static str,
    pub autostart_this: &'static str,
    pub autostart_other: &'static str,
    pub learned: &'static str,
    pub proposals: &'static str,
    pub watched: &'static str,
    pub os: &'static str,
    pub lang: &'static str,
    pub data: &'static str,
    pub eventlog: &'static str,
    pub eventlog_ok: &'static str,
    pub fast_startup: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub unknown: &'static str,
    pub page_note: &'static str,
}

/// 決まった文言。
pub struct Texts {
    pub report_title: &'static str,
    pub app_tagline: &'static str,
    pub section_delays: &'static str,
    pub section_delays_note: &'static str,
    pub section_services: &'static str,
    pub section_com: &'static str,
    pub section_com_note: &'static str,
    pub section_popups: &'static str,
    pub section_hangs: &'static str,
    pub section_details: &'static str,
    pub section_copy: &'static str,
    pub copy_button: &'static str,
    pub copied: &'static str,
    pub label_started: &'static str,
    pub label_initiator: &'static str,
    pub label_reason: &'static str,
    pub label_finished: &'static str,
    pub label_forced_off: &'static str,
    pub label_next_boot: &'static str,
    pub label_attempts: &'static str,
    pub label_windows_update: &'static str,
    pub nothing_recorded: &'static str,
    pub hint_uv_tool: &'static str,
    pub hint_interpreter: &'static str,
    pub crashed_note: &'static str,
    pub stuck_note: &'static str,
    pub slow_note: &'static str,
    pub privacy_footer: &'static str,
    pub service_7043: &'static str,
    pub service_7011: &'static str,
    pub service_7009: &'static str,
    pub notify_open_hint: &'static str,
}

const JA: Texts = Texts {
    report_title: "ShutdownLens レポート",
    app_tagline: "前回のシャットダウン・再起動がどう終わったか",
    section_delays: "シャットダウンを遅らせたプロセス",
    section_delays_note: "Windows が「このプロセスが終わるのを待った」と記録したもの（winsrvext 100）。止まった原因のいちばんの候補です。",
    section_services: "止まらなかったサービス",
    section_com: "応答しなかった COM サーバー",
    section_com_note: "シャットダウン中にはよく記録されるもので、これだけでは原因とは限りません（DistributedCOM 10010）。",
    section_popups: "エラーダイアログ",
    section_hangs: "応答しなくなったアプリ",
    section_details: "詳細",
    section_copy: "フォーラムや AI に貼る用",
    copy_button: "コピー",
    copied: "コピーしました",
    label_started: "開始",
    label_initiator: "操作したプロセス",
    label_reason: "理由",
    label_finished: "完了（イベントログ停止）",
    label_forced_off: "電源ボタンでの強制終了",
    label_next_boot: "次の起動",
    label_attempts: "操作の回数",
    label_windows_update: "Windows Update による再起動です",
    nothing_recorded: "記録なし",
    hint_uv_tool: "uv / uvx で起動した Python のツール（MCP サーバーなど）",
    hint_interpreter: "ウィンドウを持たないことが多く、Windows 標準の「このアプリがシャットダウンを妨げています」画面に出ません",
    crashed_note: "シャットダウン操作の記録がないまま電源が切れています。シャットダウンの問題ではなく、フリーズ・ブルースクリーン・電源断などが考えられます。",
    stuck_note: "アプリを閉じる段階で止まった可能性があります。下の「シャットダウンを遅らせたプロセス」を、次にシャットダウンする前に終了しておくと防げることがあります。",
    slow_note: "下のプロセスが終わるのを Windows が待っていた可能性があります。",
    privacy_footer: "このレポートはこの PC の中で作られ、どこにも送信されていません。パスに含まれるユーザー名は伏せています（あなたは %USERPROFILE%、ほかのユーザーは <user>）。",
    service_7043: "シャットダウン前の処理のあと正しく止まらなかった",
    service_7011: "応答がタイムアウトした",
    service_7009: "起動・接続の待ちがタイムアウトした",
    notify_open_hint: "クリックでレポートを開きます",
};

const EN: Texts = Texts {
    report_title: "ShutdownLens report",
    app_tagline: "How your last shutdown or restart ended",
    section_delays: "Processes that delayed shutdown",
    section_delays_note: "Windows recorded that it waited for these processes to exit (winsrvext 100). They are the most likely cause.",
    section_services: "Services that did not stop",
    section_com: "COM servers that did not respond",
    section_com_note: "These are common during shutdown and are not necessarily the cause (DistributedCOM 10010).",
    section_popups: "Error dialogs",
    section_hangs: "Applications that stopped responding",
    section_details: "Details",
    section_copy: "Text to paste into a forum or AI chat",
    copy_button: "Copy",
    copied: "Copied",
    label_started: "Started",
    label_initiator: "Started by",
    label_reason: "Reason",
    label_finished: "Finished (event log stopped)",
    label_forced_off: "Forced off with the power button",
    label_next_boot: "Next boot",
    label_attempts: "Attempts",
    label_windows_update: "This restart was started by Windows Update",
    nothing_recorded: "Nothing recorded",
    hint_uv_tool: "A Python tool started by uv / uvx (for example an MCP server)",
    hint_interpreter: "Often runs without a window, so it does not appear on the Windows \"This app is preventing shutdown\" screen",
    crashed_note: "The power went off without any shutdown being started. This is not a shutdown problem: a freeze, a blue screen or a power loss is more likely.",
    stuck_note: "Shutdown probably stopped while closing applications. Quitting the processes below before you shut down next time may prevent it.",
    slow_note: "Windows may have been waiting for the processes below to exit.",
    privacy_footer: "This report was created on this PC and has not been sent anywhere. User names in paths are hidden (yours as %USERPROFILE%, others as <user>).",
    service_7043: "did not stop properly after the pre-shutdown notification",
    service_7011: "timed out while responding",
    service_7009: "timed out while starting or connecting",
    notify_open_hint: "Click to open the report",
};

/// 日本語の文に英数字の語をつなぐとき、語が英数字で終わっていれば後ろに空白を入れる
/// （「python.exe ほか」「mail-hub-mcp（python.exe）ほか」）。
fn ja_space_after(word: &str) -> String {
    match word.chars().last() {
        Some(c) if c.is_ascii() => format!("{word} "),
        _ => word.to_string(),
    }
}

impl Lang {
    pub fn texts(self) -> &'static Texts {
        match self {
            Lang::Ja => &JA,
            Lang::En => &EN,
        }
    }

    /// HTML の `lang` 属性
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::En => "en",
        }
    }

    /// 操作の種類。判別できなかったときは OS の文言をそのまま出す。
    pub fn kind(self, kind: &ShutdownKind) -> String {
        match (self, kind) {
            (Lang::Ja, ShutdownKind::Restart) => "再起動".into(),
            (Lang::Ja, ShutdownKind::PowerOff) => "シャットダウン".into(),
            (Lang::En, ShutdownKind::Restart) => "restart".into(),
            (Lang::En, ShutdownKind::PowerOff) => "shutdown".into(),
            (_, ShutdownKind::Other(s)) if !s.is_empty() => s.clone(),
            (Lang::Ja, ShutdownKind::Other(_)) => "シャットダウン".into(),
            (Lang::En, ShutdownKind::Other(_)) => "shutdown".into(),
        }
    }

    /// 秒数を「3 分 26 秒」のように。
    pub fn duration(self, secs: i64) -> String {
        let secs = secs.max(0);
        let (m, s) = (secs / 60, secs % 60);
        match (self, m) {
            (Lang::Ja, 0) => format!("{s} 秒"),
            (Lang::Ja, _) => format!("{m} 分 {s} 秒"),
            (Lang::En, 0) => format!("{s} s"),
            (Lang::En, _) => format!("{m} min {s} s"),
        }
    }

    pub fn headline_normal(self, duration: Option<&str>) -> String {
        match (self, duration) {
            (Lang::Ja, Some(d)) => format!("前回のシャットダウンは正常に完了しました（{d}）"),
            (Lang::Ja, None) => "前回のシャットダウンは正常に完了しました".into(),
            (Lang::En, Some(d)) => format!("The last shutdown completed normally ({d})"),
            (Lang::En, None) => "The last shutdown completed normally".into(),
        }
    }

    pub fn headline_slow(self, kind: &str, duration: &str) -> String {
        match self {
            Lang::Ja => format!("前回の{kind}に {duration} かかりました"),
            Lang::En => format!("The last {kind} took {duration}"),
        }
    }

    pub fn headline_stuck(self, kind: &str) -> String {
        match self {
            Lang::Ja => format!("前回の{kind}は完了しませんでした"),
            Lang::En => format!("The last {kind} did not finish"),
        }
    }

    pub fn stuck_detail(self, duration: &str, forced: bool) -> String {
        match (self, forced) {
            (Lang::Ja, true) => {
                format!("開始から {duration}後に電源ボタンで強制終了されています。")
            }
            (Lang::Ja, false) => {
                format!("開始から {duration}後に、正常に終わらないまま次の起動が記録されています。")
            }
            (Lang::En, true) => {
                format!("It was forced off with the power button {duration} after it started.")
            }
            (Lang::En, false) => format!(
                "The next boot was recorded {duration} after it started, without a normal finish."
            ),
        }
    }

    pub fn headline_crashed(self) -> &'static str {
        match self {
            Lang::Ja => "前回はシャットダウン操作なしに電源が切れました",
            Lang::En => "The PC lost power without a shutdown",
        }
    }

    pub fn headline_unknown(self, reason: UnknownReason) -> &'static str {
        match (self, reason) {
            (Lang::Ja, UnknownReason::NoBootRecord) => {
                "イベントログに起動の記録がなく、前回のシャットダウンを判定できません"
            }
            (Lang::Ja, UnknownReason::Incomplete) => {
                "シャットダウンの開始は記録されていますが、終わり方が記録されておらず判定できません"
            }
            (Lang::Ja, UnknownReason::NoShutdownRecord) => {
                "前回の起動中にシャットダウンの記録がなく、判定できません"
            }
            (Lang::En, UnknownReason::NoBootRecord) => {
                "The event log has no boot record, so the last shutdown cannot be checked"
            }
            (Lang::En, UnknownReason::Incomplete) => {
                "A shutdown was started, but how it ended was not recorded"
            }
            (Lang::En, UnknownReason::NoShutdownRecord) => {
                "No shutdown was recorded during the previous session"
            }
        }
    }

    /// 「python.exe ほか 2 件」
    pub fn and_more(self, first: &str, rest: usize) -> String {
        match (self, rest) {
            (_, 0) => first.to_string(),
            (Lang::Ja, n) => format!("{}ほか {n} 件", ja_space_after(first)),
            (Lang::En, 1) => format!("{first} and 1 other"),
            (Lang::En, n) => format!("{first} and {n} others"),
        }
    }

    pub fn likely_cause(self, names: &str) -> String {
        match self {
            Lang::Ja => format!("原因の候補：{names}"),
            Lang::En => format!("Likely cause: {names}"),
        }
    }

    pub fn delay_line(self, count: u32, total_ms: u64) -> String {
        match self {
            Lang::Ja => format!("{count} 回・計 {:.1} 秒待機", total_ms as f64 / 1000.0),
            Lang::En => format!(
                "{count}×, waited {:.1} s in total",
                total_ms as f64 / 1000.0
            ),
        }
    }

    pub fn times(self, count: u32) -> String {
        match self {
            Lang::Ja => format!("{count} 回"),
            Lang::En => format!("{count}×"),
        }
    }

    // ---- コマンドライン ----

    pub fn cli_help(self, version: &str) -> String {
        match self {
            Lang::Ja => format!(
                "ShutdownLens {version}
Windows のシャットダウン・再起動が止まりそうなときに名前で知らせ、止まった後にはレポートします。

使い方:
  shutdown-lens                 常駐する（トレイ）。前回のシャットダウンに問題があれば通知します
  shutdown-lens report          前回のシャットダウンのレポートを表示し、HTML を保存します
      --open                    HTML をブラウザーで開く
      --out <ファイル>          HTML の保存先を指定する
  shutdown-lens check           今シャットダウンしたら止めるプロセスを一覧にします
  shutdown-lens --simulate      シャットダウンの問い合わせを自分に送り、止めるかを確かめます
      --critical / --logoff     問い合わせの種類を変える
  shutdown-lens history         シャットダウンの履歴を表示します
  shutdown-lens doctor          状態と設定を表示します（常駐の版、効いている設定、動作環境）
  shutdown-lens --uninstall     Windows の起動時の自動開始を解除します
  shutdown-lens --help          この説明
  shutdown-lens --version       版を表示

データの保存先: %LOCALAPPDATA%\\ShutdownLens（通信はしません）
"
            ),
            Lang::En => format!(
                "ShutdownLens {version}
Names what is about to block a Windows shutdown or restart, and reports what happened afterwards.

Usage:
  shutdown-lens                 Runs in the tray. Notifies you if the last shutdown had a problem
  shutdown-lens report          Shows a report of the last shutdown and saves it as HTML
      --open                    Open the HTML in your browser
      --out <file>              Save the HTML to this file
  shutdown-lens check           Lists the processes that would hold a shutdown now
  shutdown-lens --simulate      Sends a shutdown query to itself and shows whether it would hold
      --critical / --logoff     Change the kind of query
  shutdown-lens history         Shows the shutdown history
  shutdown-lens doctor          Shows status and settings (running version, settings in effect, environment)
  shutdown-lens --uninstall     Removes ShutdownLens from Windows startup
  shutdown-lens --help          Show this help
  shutdown-lens --version       Show the version

Data folder: %LOCALAPPDATA%\\ShutdownLens (no network access)
"
            ),
        }
    }

    pub fn cli_unknown_arg(self, arg: &str) -> String {
        match self {
            Lang::Ja => format!("知らない引数です: {arg}（shutdown-lens --help で使い方を表示）"),
            Lang::En => format!("Unknown argument: {arg} (see shutdown-lens --help)"),
        }
    }

    pub fn cli_missing_value(self, flag: &str) -> String {
        match self {
            Lang::Ja => format!("{flag} の後に値がありません"),
            Lang::En => format!("{flag} needs a value"),
        }
    }

    pub fn cli_report_saved(self, path: &str) -> String {
        match self {
            Lang::Ja => format!("HTML レポート: {path}"),
            Lang::En => format!("HTML report: {path}"),
        }
    }

    pub fn cli_error(self, detail: &str) -> String {
        match self {
            Lang::Ja => format!("エラー: {detail}"),
            Lang::En => format!("Error: {detail}"),
        }
    }

    pub fn err_no_data_dir(self) -> &'static str {
        match self {
            Lang::Ja => "%LOCALAPPDATA% が見つからず、レポートの保存先を決められません",
            Lang::En => "%LOCALAPPDATA% is not set, so there is nowhere to save the report",
        }
    }

    // ---- プロセスの呼び名と Guard ----

    /// 「mail-hub-mcp（python.exe）」「python.exe（親: claude.exe）」
    pub fn process_label(self, name: Option<&str>, exe: &str, parent: Option<&str>) -> String {
        match (self, name, parent) {
            (Lang::Ja, Some(n), _) => format!("{n}（{exe}）"),
            (Lang::Ja, None, Some(p)) => format!("{exe}（親: {p}）"),
            (Lang::En, Some(n), _) => format!("{n} ({exe})"),
            (Lang::En, None, Some(p)) => format!("{exe} (parent: {p})"),
            (_, None, None) => exe.to_string(),
        }
    }

    /// Windows 標準の「シャットダウンを妨げています」画面に出す理由文。
    pub fn block_reason(self, names: &str) -> String {
        match self {
            Lang::Ja => format!(
                "{}が残っています。キャンセルして閉じてから、もう一度シャットダウンしてください",
                ja_space_after(names)
            ),
            Lang::En => format!("{names} still running. Cancel, close it, then shut down again"),
        }
    }

    pub fn blocked_title(self) -> &'static str {
        match self {
            Lang::Ja => "シャットダウンを止めました",
            Lang::En => "Shutdown was held",
        }
    }

    pub fn blocked_body(self, names: &str) -> String {
        match self {
            Lang::Ja => format!(
                "{}が動いていました。閉じてから、もう一度シャットダウンしてください。",
                ja_space_after(names)
            ),
            Lang::En => format!("{names} was running. Close it, then shut down again."),
        }
    }

    pub fn check_title(self, blocking: bool) -> &'static str {
        match (self, blocking) {
            (Lang::Ja, true) => "今シャットダウンすると止めます",
            (Lang::Ja, false) => "今シャットダウンしても止めません",
            (Lang::En, true) => "Shutting down now would be held",
            (Lang::En, false) => "Shutting down now would not be held",
        }
    }

    /// 「今チェック」の通知の本文。
    pub fn check_body(self, blocking: Option<&str>, watch: usize) -> String {
        let first = match (self, blocking) {
            (Lang::Ja, Some(n)) => format!("{n}（過去にシャットダウンを遅らせた記録あり）\n"),
            (Lang::En, Some(n)) => format!("{n} (has delayed shutdown before)\n"),
            (_, None) => String::new(),
        };
        match self {
            Lang::Ja => format!("{first}ウィンドウのない常駐プロセス（記録なし）: {watch} 件"),
            Lang::En => format!("{first}Windowless background processes (no record): {watch}"),
        }
    }

    pub fn check_heading(self, blocking: bool) -> &'static str {
        match (self, blocking) {
            (Lang::Ja, true) => {
                "止める（遅らせた記録・設定の include・学習リスト。理由は各行の [ ] の中）"
            }
            (Lang::Ja, false) => {
                "見張り（ウィンドウのないインタープリター。記録がないので止めない）"
            }
            (Lang::En, true) => {
                "Hold (a record of delaying shutdown, the include setting or the learned list; the reason is in [ ])"
            }
            (Lang::En, false) => "Watch (windowless interpreters with no record; not held)",
        }
    }

    pub fn none_found(self) -> &'static str {
        match self {
            Lang::Ja => "なし",
            Lang::En => "None",
        }
    }

    /// Guard が素通しした理由（ログと --simulate の表示用）。
    pub fn pass_reason(self, pass: &crate::guard::Pass) -> String {
        use crate::guard::Pass;
        match (self, pass) {
            (Lang::Ja, Pass::Critical) => {
                "止めてはいけないシャットダウン（ENDSESSION_CRITICAL）".into()
            }
            (Lang::Ja, Pass::Logoff) => "サインアウト（ENDSESSION_LOGOFF）".into(),
            (Lang::Ja, Pass::CloseApp) => "アプリを閉じる要求（ENDSESSION_CLOSEAPP）".into(),
            (Lang::Ja, Pass::NoTrayIcon) => "トレイアイコンを出せていない".into(),
            (Lang::Ja, Pass::Paused) => "一時停止中".into(),
            (Lang::Ja, Pass::Resumed) => "閉じてから続行のやり直し".into(),
            (Lang::Ja, Pass::ModeOff) => "設定で無効（mode = off）".into(),
            (Lang::Ja, Pass::ModeNotify) => "設定で記録だけ（mode = notify）".into(),
            (Lang::Ja, Pass::WindowsUpdate) => "Windows Update による再起動".into(),
            (Lang::Ja, Pass::NothingToBlock) => "止める対象なし".into(),
            (Lang::Ja, Pass::TimedOut) => "時間切れ".into(),
            (Lang::Ja, Pass::Failed(m)) => format!("エラー（{m}）"),
            (Lang::Ja, Pass::Panicked) => "判定処理の panic".into(),
            (Lang::Ja, Pass::DevInstance) => "開発用の別名の常駐（SHUTDOWN_LENS_INSTANCE）".into(),
            (Lang::En, Pass::Critical) => "critical shutdown (ENDSESSION_CRITICAL)".into(),
            (Lang::En, Pass::Logoff) => "sign-out (ENDSESSION_LOGOFF)".into(),
            (Lang::En, Pass::CloseApp) => "close-app request (ENDSESSION_CLOSEAPP)".into(),
            (Lang::En, Pass::NoTrayIcon) => "the tray icon is not shown".into(),
            (Lang::En, Pass::Paused) => "paused".into(),
            (Lang::En, Pass::Resumed) => "continuing after closing processes".into(),
            (Lang::En, Pass::ModeOff) => "disabled in settings (mode = off)".into(),
            (Lang::En, Pass::ModeNotify) => "record only in settings (mode = notify)".into(),
            (Lang::En, Pass::WindowsUpdate) => "restart by Windows Update".into(),
            (Lang::En, Pass::NothingToBlock) => "nothing to hold".into(),
            (Lang::En, Pass::TimedOut) => "timed out".into(),
            (Lang::En, Pass::Failed(m)) => format!("error ({m})"),
            (Lang::En, Pass::Panicked) => "detection panicked".into(),
            (Lang::En, Pass::DevInstance) => "development instance (SHUTDOWN_LENS_INSTANCE)".into(),
        }
    }

    pub fn simulate_result(self, allowed: bool, lparam: u32, ms: u128) -> String {
        match (self, allowed) {
            (Lang::Ja, true) => {
                format!("WM_QUERYENDSESSION（lParam=0x{lparam:08X}）→ 素通し（TRUE）  {ms} ms")
            }
            (Lang::Ja, false) => {
                format!("WM_QUERYENDSESSION（lParam=0x{lparam:08X}）→ 止める（FALSE）  {ms} ms")
            }
            (Lang::En, true) => {
                format!("WM_QUERYENDSESSION (lParam=0x{lparam:08X}) -> allowed (TRUE)  {ms} ms")
            }
            (Lang::En, false) => {
                format!("WM_QUERYENDSESSION (lParam=0x{lparam:08X}) -> held (FALSE)  {ms} ms")
            }
        }
    }

    pub fn simulate_detail(self, label: &str, value: &str) -> String {
        match self {
            Lang::Ja => format!("  {label}: {value}"),
            Lang::En => format!("  {label}: {value}"),
        }
    }

    pub fn label_reason_text(self) -> &'static str {
        match self {
            Lang::Ja => "理由文",
            Lang::En => "Reason text",
        }
    }

    pub fn label_pass_reason(self) -> &'static str {
        match self {
            Lang::Ja => "素通しの理由",
            Lang::En => "Allowed because",
        }
    }

    // ---- トレイ ----

    pub fn tray_tip(
        self,
        version: &str,
        mode: crate::config::Mode,
        attention: Option<&str>,
    ) -> String {
        use crate::config::Mode;
        let state = match (self, mode, attention) {
            (_, _, Some(h)) => h.to_string(),
            (Lang::Ja, Mode::Ask, None) => "監視中".into(),
            (Lang::En, Mode::Ask, None) => "watching".into(),
            (Lang::Ja, Mode::Notify, None) => "記録だけ（mode = notify）".into(),
            (Lang::En, Mode::Notify, None) => "record only (mode = notify)".into(),
            (Lang::Ja, Mode::Off, None) => "止めない（mode = off）".into(),
            (Lang::En, Mode::Off, None) => "off (mode = off)".into(),
        };
        format!("ShutdownLens {version} — {state}")
    }

    pub fn menu_status(self, version: &str, watched: usize) -> String {
        match self {
            Lang::Ja => format!("ShutdownLens {version} — 監視中（記録のある exe {watched} 件）"),
            Lang::En => format!("ShutdownLens {version} — watching ({watched} exe with a record)"),
        }
    }

    pub fn menu_check(self) -> &'static str {
        match self {
            Lang::Ja => "今シャットダウンしたら止まる？",
            Lang::En => "Would shutting down now be held?",
        }
    }

    pub fn menu_report(self) -> &'static str {
        match self {
            Lang::Ja => "前回のレポートを開く",
            Lang::En => "Open the last report",
        }
    }

    pub fn menu_autostart(self) -> &'static str {
        match self {
            Lang::Ja => "Windows の起動時に開始する",
            Lang::En => "Start when Windows starts",
        }
    }

    pub fn menu_exit(self) -> &'static str {
        match self {
            Lang::Ja => "終了",
            Lang::En => "Exit",
        }
    }

    pub fn autostart_question(self) -> &'static str {
        match self {
            Lang::Ja => {
                "ShutdownLens を Windows の起動時に自動で開始しますか？\n\n開始しておくと、シャットダウンが止まりそうなときに知らせ、止まった後には次の起動時にレポートします。トレイのメニューからいつでも切り替えられます。"
            }
            Lang::En => {
                "Start ShutdownLens automatically when Windows starts?\n\nIt then warns you before a shutdown gets stuck and reports what happened at the next start. You can change this any time from the tray menu."
            }
        }
    }

    // ---- v0.3 ----

    /// 候補になった理由の短い札。
    pub fn why_tag(self, why: crate::detect::Why) -> &'static str {
        use crate::detect::Why;
        match (self, why) {
            (Lang::Ja, Why::Include) => "設定で指定",
            (Lang::Ja, Why::Learned) => "学習リスト",
            (Lang::Ja, Why::Record) => "記録あり",
            (Lang::Ja, Why::Child) => "止める対象の子",
            (Lang::Ja, Why::Heuristic) => "記録なし",
            (Lang::En, Why::Include) => "in settings",
            (Lang::En, Why::Learned) => "learned",
            (Lang::En, Why::Record) => "has a record",
            (Lang::En, Why::Child) => "child of a held process",
            (Lang::En, Why::Heuristic) => "no record",
        }
    }

    pub fn stage_label(self) -> &'static str {
        match self {
            Lang::Ja => "止まった段階（推定）",
            Lang::En => "Where it stopped (estimate)",
        }
    }

    pub fn stage(self, stage: crate::history::Stage) -> &'static str {
        use crate::history::Stage;
        match (self, stage) {
            (Lang::Ja, Stage::BeforeQuery) => {
                "アプリに終了の問い合わせが届く前（シャットダウンの開始直後）"
            }
            (Lang::Ja, Stage::ClosingApps) => "アプリを閉じる段階",
            (Lang::Ja, Stage::StoppingSystem) => "アプリを閉じた後の、サービスやシステムの停止段階",
            (Lang::En, Stage::BeforeQuery) => {
                "before applications were asked to close (right after the shutdown started)"
            }
            (Lang::En, Stage::ClosingApps) => "while closing applications",
            (Lang::En, Stage::StoppingSystem) => {
                "after applications closed, while stopping services and the system"
            }
        }
    }

    pub fn section_guard(self) -> &'static str {
        match self {
            Lang::Ja => "ShutdownLens の記録",
            Lang::En => "What ShutdownLens recorded",
        }
    }

    pub fn guard_note(self, decision: crate::history::QueryDecision, closed: bool) -> &'static str {
        use crate::history::QueryDecision;
        match (self, decision, closed) {
            (Lang::Ja, _, true) => "シャットダウンを止め、次のプロセスを閉じてから続行しました",
            (Lang::Ja, QueryDecision::Block, false) => {
                "シャットダウンの直前に、次のプロセスがあったので止めました"
            }
            (Lang::Ja, QueryDecision::Notify, false) => {
                "シャットダウンの直前に、次のプロセスが動いていました（設定で記録だけ）"
            }
            (Lang::Ja, _, false) => "シャットダウンの直前に、次のプロセスが動いていました",
            (Lang::En, _, true) => {
                "Shutdown was held, and these processes were closed before continuing"
            }
            (Lang::En, QueryDecision::Block, false) => {
                "Shutdown was held because these processes were running"
            }
            (Lang::En, QueryDecision::Notify, false) => {
                "These processes were running when the shutdown started (record-only setting)"
            }
            (Lang::En, _, false) => "These processes were running when the shutdown started",
        }
    }

    pub fn menu_history(self) -> &'static str {
        match self {
            Lang::Ja => "履歴を開く",
            Lang::En => "Open the history",
        }
    }

    pub fn menu_proposals(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("見張りの候補（{n} 件）…"),
            Lang::En => format!("Suggested processes to watch ({n})…"),
        }
    }

    pub fn menu_settings(self) -> &'static str {
        match self {
            Lang::Ja => "設定ファイルを開く",
            Lang::En => "Open the settings file",
        }
    }

    pub fn menu_status_page(self) -> &'static str {
        match self {
            Lang::Ja => "状態と設定",
            Lang::En => "Status and settings",
        }
    }

    /// 別の ShutdownLens を起動しようとしたが、こちらが動き続けるときの通知（SPEC 4.8）。
    /// `theirs` は起動しようとした方の版（分からなければ `None`）。
    pub fn already_running(self, ours: &str, theirs: Option<&str>, exe: &str) -> (String, String) {
        let title = match self {
            Lang::Ja => format!("ShutdownLens {ours} はすでに動いています"),
            Lang::En => format!("ShutdownLens {ours} is already running"),
        };
        let older = theirs.filter(|t| *t != ours);
        let body = match (self, older) {
            (Lang::Ja, Some(t)) => format!(
                "起動しようとした {t} より新しいので、こちらを使い続けます。トレイのアイコンから使えます。\n{exe}"
            ),
            (Lang::Ja, None) => format!("トレイのアイコンから使えます。\n{exe}"),
            (Lang::En, Some(t)) => format!(
                "It is newer than the {t} you started, so it keeps running. Use it from the tray icon.\n{exe}"
            ),
            (Lang::En, None) => format!("Use it from the tray icon.\n{exe}"),
        };
        (title, body)
    }

    /// 古い常駐と入れ替わったときの通知。`old` は古い方の版（0.3 以前なら `None`）。
    /// `moved_autostart` は自動起動の登録をこの exe に移したか。
    pub fn replaced(self, old: Option<&str>, new: &str, moved_autostart: bool) -> (String, String) {
        let title = match self {
            Lang::Ja => format!("ShutdownLens {new} に入れ替えました"),
            Lang::En => format!("Switched to ShutdownLens {new}"),
        };
        let body = match (self, old) {
            (Lang::Ja, Some(o)) => format!("動いていた {o} を終了しました。"),
            (Lang::Ja, None) => "動いていた古い版（0.3 以前）を終了しました。".to_string(),
            (Lang::En, Some(o)) => format!("The running {o} was closed."),
            (Lang::En, None) => {
                "The running older version (0.3 or earlier) was closed.".to_string()
            }
        };
        let body = match (self, moved_autostart) {
            (_, false) => body,
            (Lang::Ja, true) => {
                format!("{body}\nWindows の起動時に開始する exe も、これに切り替えました。")
            }
            (Lang::En, true) => format!("{body}\nStart with Windows now uses this exe."),
        };
        (title, body)
    }

    pub fn menu_pause_once(self) -> &'static str {
        match self {
            Lang::Ja => "一時停止：次の 1 回だけ",
            Lang::En => "Pause: next shutdown only",
        }
    }

    pub fn menu_pause_today(self) -> &'static str {
        match self {
            Lang::Ja => "一時停止：今日だけ",
            Lang::En => "Pause: for today",
        }
    }

    pub fn menu_resume(self) -> &'static str {
        match self {
            Lang::Ja => "一時停止をやめる",
            Lang::En => "Resume",
        }
    }

    pub fn status_paused(self, version: &str) -> String {
        match self {
            Lang::Ja => format!("ShutdownLens {version} — 一時停止中"),
            Lang::En => format!("ShutdownLens {version} — paused"),
        }
    }

    pub fn status_mode(self, version: &str, mode: crate::config::Mode, watched: usize) -> String {
        use crate::config::Mode;
        match (self, mode) {
            (_, Mode::Ask) => self.menu_status(version, watched),
            (Lang::Ja, Mode::Notify) => {
                format!("ShutdownLens {version} — 記録だけ（mode = notify）")
            }
            (Lang::Ja, Mode::Off) => format!("ShutdownLens {version} — 止めない（mode = off）"),
            (Lang::En, Mode::Notify) => {
                format!("ShutdownLens {version} — record only (mode = notify)")
            }
            (Lang::En, Mode::Off) => format!("ShutdownLens {version} — off (mode = off)"),
        }
    }

    pub fn config_error_title(self) -> &'static str {
        match self {
            Lang::Ja => "設定ファイルを読めませんでした",
            Lang::En => "Could not read the settings file",
        }
    }

    pub fn config_error_body(self, detail: &str) -> String {
        match self {
            Lang::Ja => format!("直すまで、シャットダウンは止めません。\n{detail}"),
            Lang::En => format!("Shutdowns will not be held until it is fixed.\n{detail}"),
        }
    }

    pub fn proposals_title(self) -> &'static str {
        match self {
            Lang::Ja => "見張りの候補があります",
            Lang::En => "Suggested processes to watch",
        }
    }

    pub fn proposals_body(self, n: usize) -> String {
        match self {
            Lang::Ja => format!(
                "繰り返しシャットダウンを遅らせているプロセスが {n} 件あります。トレイのメニューから見張りに加えられます。"
            ),
            Lang::En => format!(
                "{n} processes keep delaying shutdown. You can watch them from the tray menu."
            ),
        }
    }

    pub fn proposal_question(self, name: &str, path: &str, count: u32) -> String {
        match self {
            Lang::Ja => format!(
                "{name} は、過去 30 日に {count} 回シャットダウンを遅らせています。\n{path}\n\nこれが動いているときは、シャットダウンを止めて知らせますか？\n（いいえを選ぶと、今後は聞きません）"
            ),
            Lang::En => format!(
                "{name} delayed shutdown {count} times in the last 30 days.\n{path}\n\nHold the shutdown and tell you when it is running?\n(If you choose No, you will not be asked again.)"
            ),
        }
    }

    /// 閉じてから続行の確認。強制終了することと、保存していない作業が失われうることを必ず書く。
    pub fn close_question(self, names: &str, kind: Option<&str>, grace_secs: u32) -> String {
        let warning = match self {
            Lang::Ja => format!(
                "ウィンドウのあるものには閉じるよう頼み、{grace_secs} 秒たっても残っていれば強制終了します。ウィンドウのないものはすぐ強制終了します。保存していない作業は失われます。"
            ),
            Lang::En => format!(
                "Windows are asked to close; anything still running after {grace_secs} s, and anything without a window, is force-quit. Unsaved work will be lost."
            ),
        };
        match (self, kind) {
            (Lang::Ja, Some(k)) => format!(
                "シャットダウンを止めました。\n\n{names}\n\nこれらを閉じてから、{k}しますか？\n\n{warning}"
            ),
            (Lang::Ja, None) => format!(
                "シャットダウンを止めました。\n\n{names}\n\nこれらを閉じますか？（シャットダウンはやり直しません）\n\n{warning}"
            ),
            (Lang::En, Some(k)) => {
                format!("Shutdown was held.\n\n{names}\n\nClose these, then {k}?\n\n{warning}")
            }
            (Lang::En, None) => format!(
                "Shutdown was held.\n\n{names}\n\nClose these? (The shutdown will not be restarted.)\n\n{warning}"
            ),
        }
    }

    pub fn close_failed_title(self) -> &'static str {
        match self {
            Lang::Ja => "閉じられないプロセスがありました",
            Lang::En => "Some processes could not be closed",
        }
    }

    pub fn close_failed_body(self, names: &str) -> String {
        match self {
            Lang::Ja => {
                format!("{names}\nシャットダウンはやり直していません。手で閉じてください。")
            }
            Lang::En => {
                format!("{names}\nThe shutdown was not restarted. Please close them yourself.")
            }
        }
    }

    pub fn closed_title(self) -> &'static str {
        match self {
            Lang::Ja => "閉じました",
            Lang::En => "Closed",
        }
    }

    pub fn closed_body(self, dry_run: bool) -> &'static str {
        match (self, dry_run) {
            (Lang::Ja, true) => {
                "SHUTDOWN_LENS_DRY_RUN のため、シャットダウンはやり直していません。"
            }
            (Lang::Ja, false) => "シャットダウンはやり直していません。",
            (Lang::En, true) => "SHUTDOWN_LENS_DRY_RUN is set, so the shutdown was not restarted.",
            (Lang::En, false) => "The shutdown was not restarted.",
        }
    }

    pub fn closed_body_stale(self) -> &'static str {
        match self {
            Lang::Ja => {
                "確認から時間がたったか、別のシャットダウンの操作があったので、シャットダウンはやり直していません。"
            }
            Lang::En => {
                "Too much time passed since the question, or another shutdown was started, so the shutdown was not restarted."
            }
        }
    }

    pub fn history_title(self) -> &'static str {
        match self {
            Lang::Ja => "シャットダウンの履歴",
            Lang::En => "Shutdown history",
        }
    }

    pub fn history_empty(self) -> &'static str {
        match self {
            Lang::Ja => {
                "履歴はまだありません（ShutdownLens を常駐させていると、起動のたびに 1 件ずつ増えます）"
            }
            Lang::En => "No history yet (an entry is added at each start while ShutdownLens runs)",
        }
    }

    /// 履歴の表の見出し（日時、結果、所要、遅らせたプロセス、ShutdownLens）
    pub fn history_columns(self) -> [&'static str; 5] {
        match self {
            Lang::Ja => ["日時", "結果", "所要", "遅らせたプロセス", "ShutdownLens"],
            Lang::En => ["Date", "Result", "Took", "Delayed by", "ShutdownLens"],
        }
    }

    pub fn outcome_word(self, word: &str) -> &'static str {
        match (self, word) {
            (Lang::Ja, "normal") => "正常",
            (Lang::Ja, "slow") => "遅い",
            (Lang::Ja, "stuck") => "止まった",
            (Lang::Ja, "crashed") => "操作なしで落ちた",
            (Lang::Ja, _) => "不明",
            (Lang::En, "normal") => "normal",
            (Lang::En, "slow") => "slow",
            (Lang::En, "stuck") => "stuck",
            (Lang::En, "crashed") => "lost power",
            (Lang::En, _) => "unknown",
        }
    }

    pub fn guard_word(self, decision: crate::history::QueryDecision, closed: bool) -> &'static str {
        use crate::history::QueryDecision;
        match (self, decision, closed) {
            (Lang::Ja, _, true) => "止めて閉じた",
            (Lang::Ja, QueryDecision::Block, _) => "止めた",
            (Lang::Ja, QueryDecision::Notify, _) => "記録だけ",
            (Lang::Ja, _, _) => "素通し",
            (Lang::En, _, true) => "held, closed",
            (Lang::En, QueryDecision::Block, _) => "held",
            (Lang::En, QueryDecision::Notify, _) => "recorded",
            (Lang::En, _, _) => "allowed",
        }
    }

    pub fn status_labels(self) -> StatusLabels {
        match self {
            Lang::Ja => StatusLabels {
                title: "状態と設定",
                section_app: "ShutdownLens",
                section_settings: "設定",
                section_guard: "見張りの状態",
                section_env: "Windows とデータ",
                this_exe: "この exe",
                exe: "exe の場所",
                pid: "PID",
                started: "常駐を始めた時刻",
                resident: "常駐",
                resident_exe: "常駐している exe",
                resident_this: "この exe が常駐している",
                resident_none: "動いていない",
                resident_old: "動いている（0.3 以前。版を答えない）",
                resident_no_answer: "動いているが、問い合わせに答えない",
                config: "設定ファイル",
                config_ok: "読めた",
                config_missing: "なし（既定値で動作）",
                config_error_note: "読めないため、直すまでシャットダウンは止めません（「今チェック」とレポートは既定値で動きます）",
                default_value: "既定",
                changed_value: "変更",
                none: "なし",
                pause: "一時停止",
                autostart: "Windows の起動時に開始",
                autostart_this: "この exe を登録済み",
                autostart_other: "別の exe を登録済み",
                learned: "学習リスト",
                proposals: "見張りの候補",
                watched: "シャットダウンを遅らせた記録のある exe",
                os: "Windows",
                lang: "表示言語",
                data: "データの場所",
                eventlog: "System ログ",
                eventlog_ok: "読めた",
                fast_startup: "高速スタートアップ",
                on: "あり",
                off: "なし",
                unknown: "不明",
                page_note: "設定ファイルの書き換えは、再起動しなくても次のシャットダウンの判定から効きます。このページは開いた時点のものです。",
            },
            Lang::En => StatusLabels {
                title: "Status and settings",
                section_app: "ShutdownLens",
                section_settings: "Settings",
                section_guard: "Guard",
                section_env: "Windows and data",
                this_exe: "This exe",
                exe: "Exe location",
                pid: "PID",
                started: "Running since",
                resident: "Running in the tray",
                resident_exe: "Tray exe",
                resident_this: "this exe",
                resident_none: "not running",
                resident_old: "running (0.3 or earlier; does not report its version)",
                resident_no_answer: "running, but not responding",
                config: "Settings file",
                config_ok: "read",
                config_missing: "none (using defaults)",
                config_error_note: "It can't be read, so shutdowns are not held until it is fixed (Check now and reports use the defaults)",
                default_value: "default",
                changed_value: "changed",
                none: "none",
                pause: "Pause",
                autostart: "Start with Windows",
                autostart_this: "this exe is registered",
                autostart_other: "another exe is registered",
                learned: "Learned list",
                proposals: "Suggestions to watch",
                watched: "Exe with a record of delaying shutdown",
                os: "Windows",
                lang: "Display language",
                data: "Data folder",
                eventlog: "System log",
                eventlog_ok: "readable",
                fast_startup: "Fast startup",
                on: "on",
                off: "off",
                unknown: "unknown",
                page_note: "Changes to the settings file apply from the next shutdown check without a restart. This page shows the state when it was opened.",
            },
        }
    }

    /// 常駐が動いている（版）。
    pub fn status_running(self, version: &str) -> String {
        match self {
            Lang::Ja => format!("動いている（{version}）"),
            Lang::En => format!("running ({version})"),
        }
    }

    /// 学習リストの件数。
    pub fn status_learned(self, approved: usize, rejected: usize) -> String {
        match self {
            Lang::Ja => format!("承認 {approved} 件、却下 {rejected} 件"),
            Lang::En => format!("{approved} approved, {rejected} declined"),
        }
    }

    /// 件数。
    pub fn status_count(self, n: usize) -> String {
        match self {
            Lang::Ja => format!("{n} 件"),
            Lang::En => n.to_string(),
        }
    }

    /// System ログの件数。
    pub fn status_events(self, ok: &str, n: usize) -> String {
        match self {
            Lang::Ja => format!("{ok}（直近 30 日のイベント {n} 件）"),
            Lang::En => format!("{ok} ({n} events in the last 30 days)"),
        }
    }

    /// 「今日だけ」の一時停止（日付）。
    pub fn status_pause_day(self, day: &str) -> String {
        match self {
            Lang::Ja => format!("今日だけ（{day} の終わりまで）"),
            Lang::En => format!("today only (until the end of {day})"),
        }
    }

    pub fn uninstall_done(self) -> &'static str {
        match self {
            Lang::Ja => {
                "Windows の起動時の自動開始を解除しました。\n完全に消すには、動いている ShutdownLens をトレイの「終了」で止めてから、exe と %LOCALAPPDATA%\\ShutdownLens を削除してください。"
            }
            Lang::En => {
                "Removed ShutdownLens from Windows startup.\nTo remove it completely, exit it from the tray menu, then delete the exe and %LOCALAPPDATA%\\ShutdownLens."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(Lang::Ja.duration(31), "31 秒");
        assert_eq!(Lang::Ja.duration(206), "3 分 26 秒");
        assert_eq!(Lang::En.duration(641), "10 min 41 s");
        assert_eq!(Lang::En.duration(-5), "0 s");
    }

    #[test]
    fn and_more_counts() {
        assert_eq!(Lang::Ja.and_more("python.exe", 0), "python.exe");
        assert_eq!(Lang::Ja.and_more("python.exe", 2), "python.exe ほか 2 件");
        assert_eq!(Lang::En.and_more("a", 1), "a and 1 other");
        assert_eq!(Lang::En.and_more("a", 3), "a and 3 others");
    }

    #[test]
    fn unknown_kind_falls_back_to_os_text() {
        assert_eq!(
            Lang::Ja.kind(&ShutdownKind::Other("Neustart".into())),
            "Neustart"
        );
        assert_eq!(
            Lang::En.kind(&ShutdownKind::Other(String::new())),
            "shutdown"
        );
    }
}
