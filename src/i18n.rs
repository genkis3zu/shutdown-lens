//! ユーザーに見せる文言（日本語・英語）。文言はすべてここに置く。

use crate::report::{ShutdownKind, UnknownReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ja,
    En,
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
            (Lang::Ja, true) => "止める（過去 30 日にシャットダウンを遅らせた記録あり）",
            (Lang::Ja, false) => {
                "見張り（ウィンドウのないインタープリター。記録がないので止めない）"
            }
            (Lang::En, true) => "Hold (delayed shutdown in the last 30 days)",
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
            (Lang::Ja, Pass::WindowsUpdate) => "Windows Update による再起動".into(),
            (Lang::Ja, Pass::NothingToBlock) => "止める対象なし".into(),
            (Lang::Ja, Pass::TimedOut) => "時間切れ".into(),
            (Lang::Ja, Pass::Failed(m)) => format!("エラー（{m}）"),
            (Lang::Ja, Pass::Panicked) => "判定処理の panic".into(),
            (Lang::En, Pass::Critical) => "critical shutdown (ENDSESSION_CRITICAL)".into(),
            (Lang::En, Pass::Logoff) => "sign-out (ENDSESSION_LOGOFF)".into(),
            (Lang::En, Pass::CloseApp) => "close-app request (ENDSESSION_CLOSEAPP)".into(),
            (Lang::En, Pass::NoTrayIcon) => "the tray icon is not shown".into(),
            (Lang::En, Pass::WindowsUpdate) => "restart by Windows Update".into(),
            (Lang::En, Pass::NothingToBlock) => "nothing to hold".into(),
            (Lang::En, Pass::TimedOut) => "timed out".into(),
            (Lang::En, Pass::Failed(m)) => format!("error ({m})"),
            (Lang::En, Pass::Panicked) => "detection panicked".into(),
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

    pub fn tray_tip(self, attention: Option<&str>) -> String {
        match (self, attention) {
            (Lang::Ja, None) => "ShutdownLens — 監視中".into(),
            (Lang::En, None) => "ShutdownLens — watching".into(),
            (_, Some(h)) => format!("ShutdownLens — {h}"),
        }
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
