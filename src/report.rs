//! イベント列から「前回のシャットダウンがどう終わったか」を判定する。OS に触らない純粋関数。
//!
//! 判定（SPEC 4.2）
//! - 1074（シャットダウン開始）の後に 6006（イベントログ停止）がある → 正常。閾値を超えたら「遅い」
//! - 1074 の後に 6006 がなく、今回の起動で 41 / 6008 → 止まった
//! - 1074 がなく 41 / 6008 → 操作なしで落ちた（フリーズや電源断）
//!
//! 「前回の起動中」は、ひとつ前の 6005（イベントログ開始）から今回の起動処理の始まりまで。
//! Kernel-Power 41 は起動処理の早い時刻で記録されるので、今回の 6005 より前に並ぶ。

use crate::event::Event;
use crate::time::Timestamp;

/// 読むイベントの発行元と ID。eventlog.rs のクエリもこれを使う。
pub mod source {
    pub const EVENTLOG: &str = "EventLog";
    pub const USER32: &str = "User32";
    pub const KERNEL_POWER: &str = "Microsoft-Windows-Kernel-Power";
    pub const WINSRVEXT: &str = "winsrvext";
    pub const SCM: &str = "Service Control Manager";
    pub const DCOM: &str = "Microsoft-Windows-DistributedCOM";
    pub const APP_POPUP: &str = "Application Popup";
    pub const APP_HANG: &str = "Application Hang";

    pub const LOG_STARTED: u32 = 6005;
    pub const LOG_STOPPED: u32 = 6006;
    pub const UNEXPECTED_SHUTDOWN: u32 = 6008;
    pub const SHUTDOWN_INITIATED: u32 = 1074;
    pub const KERNEL_POWER_LOST: u32 = 41;
    pub const PROCESS_DELAYED_SHUTDOWN: u32 = 100;
    pub const SERVICE_PRESHUTDOWN_TIMEOUT: u32 = 7043;
    pub const SERVICE_TRANSACTION_TIMEOUT: u32 = 7011;
    pub const SERVICE_CONNECT_TIMEOUT: u32 = 7009;
    pub const COM_SERVER_TIMEOUT: u32 = 10010;
    pub const POPUP: u32 = 26;
    pub const HANG: u32 = 1002;

    /// System ログから読む ID
    pub const SYSTEM_IDS: &[u32] = &[
        KERNEL_POWER_LOST,
        SHUTDOWN_INITIATED,
        LOG_STARTED,
        LOG_STOPPED,
        UNEXPECTED_SHUTDOWN,
        PROCESS_DELAYED_SHUTDOWN,
        SERVICE_PRESHUTDOWN_TIMEOUT,
        SERVICE_TRANSACTION_TIMEOUT,
        SERVICE_CONNECT_TIMEOUT,
        COM_SERVER_TIMEOUT,
        POPUP,
    ];
    /// Application ログから読む ID
    pub const APPLICATION_IDS: &[u32] = &[HANG];
}

use source::*;

/// 1074 が続けて記録されたとき、ひとつのシャットダウン操作とみなす間隔（秒）。
const START_CLUSTER_SECS: i64 = 120;
/// 今回の 6005 の後に 41 / 6008 が記録されても、今回の起動の印として扱う猶予（ミリ秒）。
const MARKER_GRACE_MS: i64 = 120_000;

/// Windows Update が再起動を始めたときの発行元（SPEC 4.1）。
const WINDOWS_UPDATE_INITIATORS: &[&str] = &[
    "MoUsoCoreWorker.exe",
    "MoNotificationUx.exe",
    "TrustedInstaller.exe",
];

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// これを超えたら「遅かった」とする（秒）
    pub slow_threshold_secs: i64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            slow_threshold_secs: 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// 6006 まで進んだ。1074 がない（電源ボタンなど）ときは所要時間が分からない
    Normal {
        duration_secs: Option<i64>,
    },
    /// 6006 まで進んだが閾値を超えた
    Slow {
        duration_secs: i64,
    },
    /// 1074 の後に 6006 がなく、今回の起動で 41 / 6008
    Stuck {
        /// 1074 から強制終了（分からなければ今回の起動）までの秒数
        stuck_secs: i64,
        /// 電源ボタンが押された時刻（Kernel-Power 41 の PowerButtonTimestamp）
        forced_off_at: Option<Timestamp>,
    },
    /// シャットダウン操作（1074）なしに落ちた
    Crashed,
    Unknown(UnknownReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownReason {
    /// 6005 が見つからない（ログが消えている等）
    NoBootRecord,
    /// 1074 はあるが、6006 も 41 / 6008 もない
    Incomplete,
    /// 前回の起動中に 1074 も 6006 も 41 / 6008 もない
    NoShutdownRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShutdownKind {
    Restart,
    PowerOff,
    /// 判別できなかった文言（1074 の param5 をそのまま）
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownStart {
    pub time: Timestamp,
    pub kind: ShutdownKind,
    /// 始めたプロセスのパス
    pub initiator: String,
    /// 理由（1074 の param3。OS の言語のまま）
    pub reason: String,
    pub by_windows_update: bool,
    /// 続けて記録された 1074 の数（2 以上なら操作をやり直している）
    pub attempts: u32,
}

/// winsrvext 100：シャットダウンを遅らせたプロセス（パスごとにまとめる）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelayedProcess {
    pub path: String,
    pub count: u32,
    pub total_ms: u64,
    pub first_at: Timestamp,
}

/// Service Control Manager 7043 / 7011 / 7009
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceProblem {
    pub event_id: u32,
    pub service: String,
    pub at: Timestamp,
}

/// DistributedCOM 10010（サーバーごとにまとめる）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComTimeout {
    /// CLSID または AppID
    pub server: String,
    pub count: u32,
    pub first_at: Timestamp,
}

/// Application Popup 26
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub caption: String,
    pub message: String,
    pub at: Timestamp,
}

/// Application Hang 1002
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppHang {
    pub app: String,
    pub path: String,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// 今回の起動（最後の 6005）
    pub boot_at: Option<Timestamp>,
    pub start: Option<ShutdownStart>,
    /// 6006
    pub end_at: Option<Timestamp>,
    pub outcome: Outcome,
    pub delays: Vec<DelayedProcess>,
    pub services: Vec<ServiceProblem>,
    pub com_timeouts: Vec<ComTimeout>,
    pub popups: Vec<Popup>,
    pub hangs: Vec<AppHang>,
    /// 止まった段階（状態ファイルから。`analyze` は `None` のまま返し、`reports` が埋める）
    pub stage: Option<crate::history::Stage>,
    /// 前回のシャットダウンでの Guard の記録（同上）
    pub guard: Option<crate::history::GuardNote>,
}

impl Report {
    fn empty(boot_at: Option<Timestamp>, outcome: Outcome) -> Self {
        Self {
            boot_at,
            start: None,
            end_at: None,
            outcome,
            delays: Vec::new(),
            services: Vec::new(),
            com_timeouts: Vec::new(),
            popups: Vec::new(),
            hangs: Vec::new(),
            stage: None,
            guard: None,
        }
    }

    /// 起動時に通知するべきか（遅い・止まった・落ちた）
    pub fn needs_attention(&self) -> bool {
        matches!(
            self.outcome,
            Outcome::Slow { .. } | Outcome::Stuck { .. } | Outcome::Crashed
        )
    }

    /// レポートのファイル名に使う時刻。同じシャットダウンなら何度作っても同じになるように、
    /// シャットダウン開始（なければ今回の起動）の時刻を使う。
    pub fn key_time(&self) -> Option<Timestamp> {
        self.start.as_ref().map(|s| s.time).or(self.boot_at)
    }
}

/// 前回のシャットダウンを判定する。`events` は System と Application の混在でよく、順不同でよい。
pub fn analyze(events: &[Event], opts: &Options) -> Report {
    let mut ev: Vec<&Event> = events.iter().collect();
    ev.sort_by_key(|e| (e.time, e.record_id));

    let boots: Vec<Timestamp> = ev
        .iter()
        .filter(|e| e.is(EVENTLOG, LOG_STARTED))
        .map(|e| e.time)
        .collect();
    let Some(&boot_at) = boots.last() else {
        return Report::empty(None, Outcome::Unknown(UnknownReason::NoBootRecord));
    };
    let prev_boot = boots.len().checked_sub(2).map(|i| boots[i]);
    let after_prev = |t: Timestamp| prev_boot.is_none_or(|p| t > p);

    // 今回の起動で記録された「前回は正常に終わらなかった」印
    let marker_limit = Timestamp::from_unix_millis(boot_at.unix_millis() + MARKER_GRACE_MS);
    let markers: Vec<&Event> = ev
        .iter()
        .copied()
        .filter(|e| e.is(KERNEL_POWER, KERNEL_POWER_LOST) || e.is(EVENTLOG, UNEXPECTED_SHUTDOWN))
        .filter(|e| after_prev(e.time) && e.time <= marker_limit)
        .collect();
    let unexpected = !markers.is_empty();
    let boot_begin = markers
        .iter()
        .map(|e| e.time)
        .chain([boot_at])
        .min()
        .unwrap_or(boot_at);
    let forced_off_at = markers
        .iter()
        .filter(|e| e.is(KERNEL_POWER, KERNEL_POWER_LOST))
        .filter_map(|e| e.data("PowerButtonTimestamp"))
        .filter_map(|v| v.trim().parse::<u64>().ok())
        .filter_map(Timestamp::from_filetime)
        .max();

    // 前回の起動中のイベント
    let session: Vec<&Event> = ev
        .iter()
        .copied()
        .filter(|e| after_prev(e.time) && e.time < boot_begin)
        .collect();

    let starts: Vec<&Event> = session
        .iter()
        .copied()
        .filter(|e| e.is(USER32, SHUTDOWN_INITIATED))
        .collect();

    let Some(last) = starts.len().checked_sub(1) else {
        let end_at = session
            .iter()
            .rev()
            .find(|e| e.is(EVENTLOG, LOG_STOPPED))
            .map(|e| e.time);
        let outcome = if unexpected {
            Outcome::Crashed
        } else if end_at.is_some() {
            Outcome::Normal {
                duration_secs: None,
            }
        } else {
            Outcome::Unknown(UnknownReason::NoShutdownRecord)
        };
        let mut report = Report::empty(Some(boot_at), outcome);
        report.end_at = end_at;
        return report;
    };

    // 1074 の最後のまとまり（やり直した操作はひとつとみなす）
    let mut first = last;
    while first > 0 && starts[first].time.secs_since(starts[first - 1].time) <= START_CLUSTER_SECS {
        first -= 1;
    }
    let start_event = starts[first];
    let start = shutdown_start(start_event, (last - first + 1) as u32);

    let end_at = session
        .iter()
        .find(|e| e.is(EVENTLOG, LOG_STOPPED) && e.time >= start.time)
        .map(|e| e.time);

    let outcome = match end_at {
        Some(end) => {
            let duration_secs = end.secs_since(start.time);
            if duration_secs > opts.slow_threshold_secs {
                Outcome::Slow { duration_secs }
            } else {
                Outcome::Normal {
                    duration_secs: Some(duration_secs),
                }
            }
        }
        None if unexpected => {
            let until = forced_off_at
                .filter(|&t| t >= start.time && t <= boot_begin)
                .unwrap_or(boot_begin);
            Outcome::Stuck {
                stuck_secs: until.secs_since(start.time),
                forced_off_at,
            }
        }
        None => Outcome::Unknown(UnknownReason::Incomplete),
    };

    // 1074 から 6006（なければ今回の起動）までに起きたこと
    let range_end = end_at.unwrap_or(boot_begin);
    let in_range: Vec<&Event> = session
        .iter()
        .copied()
        .filter(|e| e.time >= start.time && e.time <= range_end)
        .collect();

    let mut report = Report::empty(Some(boot_at), outcome);
    report.end_at = end_at;
    report.start = Some(start);
    collect_findings(&in_range, &mut report);
    report
}

/// 1074 のイベント 1 件から、シャットダウン開始の情報を作る。1074 でなければ `None`。
pub fn shutdown_start_from(e: &Event) -> Option<ShutdownStart> {
    e.is(USER32, SHUTDOWN_INITIATED)
        .then(|| shutdown_start(e, 1))
}

fn shutdown_start(e: &Event, attempts: u32) -> ShutdownStart {
    let computer = e.data("param2").unwrap_or_default();
    let initiator = strip_computer_suffix(e.data("param1").unwrap_or_default(), computer);
    let by_windows_update = WINDOWS_UPDATE_INITIATORS
        .iter()
        .any(|name| file_name(&initiator).eq_ignore_ascii_case(name));
    ShutdownStart {
        time: e.time,
        kind: classify_kind(e.data("param5").unwrap_or_default()),
        initiator,
        reason: e.data("param3").unwrap_or_default().trim().to_string(),
        by_windows_update,
        attempts,
    }
}

/// `C:\...\x.exe (PC-NAME)` の末尾のコンピューター名を落とす。
fn strip_computer_suffix(param1: &str, computer: &str) -> String {
    let s = param1.trim();
    if let Some((path, rest)) = s.rsplit_once(" (")
        && let Some(name) = rest.strip_suffix(')')
        && (computer.is_empty() || name.eq_ignore_ascii_case(computer))
    {
        return path.to_string();
    }
    s.to_string()
}

/// パスの最後の要素。
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// 1074 の param5（OS の言語で書かれている）から操作の種類を判別する。
fn classify_kind(param5: &str) -> ShutdownKind {
    let s = param5.trim();
    let lower = s.to_lowercase();
    if lower.contains("restart") || s.contains("再起動") {
        ShutdownKind::Restart
    } else if lower.contains("power off")
        || lower.contains("shutdown")
        || s.contains("電源を切る")
        || s.contains("電源オフ")
        || s.contains("シャットダウン")
    {
        ShutdownKind::PowerOff
    } else {
        ShutdownKind::Other(s.to_string())
    }
}

fn collect_findings(events: &[&Event], report: &mut Report) {
    for e in events {
        if e.is(WINSRVEXT, PROCESS_DELAYED_SHUTDOWN) {
            let path = e
                .data("ProcessImageFileNameWin32")
                .unwrap_or_default()
                .trim();
            if path.is_empty() {
                continue;
            }
            let ms = e
                .data("ShutdownDuration")
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(0);
            match report
                .delays
                .iter_mut()
                .find(|d| d.path.eq_ignore_ascii_case(path))
            {
                Some(d) => {
                    d.count += 1;
                    d.total_ms += ms;
                }
                None => report.delays.push(DelayedProcess {
                    path: path.to_string(),
                    count: 1,
                    total_ms: ms,
                    first_at: e.time,
                }),
            }
        } else if e.provider.eq_ignore_ascii_case(SCM)
            && matches!(
                e.id,
                SERVICE_PRESHUTDOWN_TIMEOUT | SERVICE_TRANSACTION_TIMEOUT | SERVICE_CONNECT_TIMEOUT
            )
        {
            // 7043 は param1、7011 / 7009 は param2（param1 は待ち時間）がサービス名
            let name = if e.id == SERVICE_PRESHUTDOWN_TIMEOUT {
                e.data("param1")
            } else {
                e.data("param2")
            };
            report.services.push(ServiceProblem {
                event_id: e.id,
                service: name.unwrap_or_default().trim().to_string(),
                at: e.time,
            });
        } else if e.is(DCOM, COM_SERVER_TIMEOUT) {
            let server = e.data("param1").unwrap_or_default().trim();
            match report
                .com_timeouts
                .iter_mut()
                .find(|c| c.server.eq_ignore_ascii_case(server))
            {
                Some(c) => c.count += 1,
                None => report.com_timeouts.push(ComTimeout {
                    server: server.to_string(),
                    count: 1,
                    first_at: e.time,
                }),
            }
        } else if e.is(APP_POPUP, POPUP) {
            report.popups.push(Popup {
                caption: e.data("Caption").unwrap_or_default().trim().to_string(),
                message: e.data("Message").unwrap_or_default().trim().to_string(),
                at: e.time,
            });
        } else if e.is(APP_HANG, HANG) {
            report.hangs.push(AppHang {
                app: e.data_at(0).unwrap_or_default().trim().to_string(),
                path: e.data_at(5).unwrap_or_default().trim().to_string(),
                at: e.time,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        Timestamp::parse_iso8601(s).unwrap()
    }

    fn ev(provider: &str, id: u32, time: &str, data: &[(&str, &str)]) -> Event {
        Event {
            channel: "System".into(),
            provider: provider.into(),
            id,
            time: t(time),
            record_id: 0,
            data: data
                .iter()
                .map(|(n, v)| (Some(n.to_string()), v.to_string()))
                .collect(),
        }
    }

    fn boot(time: &str) -> Event {
        ev(EVENTLOG, LOG_STARTED, time, &[])
    }

    fn stop(time: &str) -> Event {
        ev(EVENTLOG, LOG_STOPPED, time, &[])
    }

    fn start(time: &str, initiator: &str, kind: &str) -> Event {
        ev(
            USER32,
            SHUTDOWN_INITIATED,
            time,
            &[
                ("param1", initiator),
                ("param2", "TEST-PC"),
                ("param3", "Other (Unplanned)"),
                ("param4", "0x0"),
                ("param5", kind),
            ],
        )
    }

    fn crash(time: &str) -> Event {
        ev(
            KERNEL_POWER,
            KERNEL_POWER_LOST,
            time,
            &[("PowerButtonTimestamp", "0")],
        )
    }

    #[test]
    fn no_boot_record() {
        let r = analyze(&[stop("2026-12-01T10:00:00Z")], &Options::default());
        assert_eq!(r.outcome, Outcome::Unknown(UnknownReason::NoBootRecord));
        assert_eq!(r.key_time(), None);
    }

    #[test]
    fn start_without_end_or_crash_is_incomplete() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            start("2026-12-01T10:00:00Z", "C:\\x.exe (TEST-PC)", "restart"),
            boot("2026-12-02T00:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(r.outcome, Outcome::Unknown(UnknownReason::Incomplete));
        assert!(!r.needs_attention());
    }

    #[test]
    fn stop_without_start_is_normal_without_duration() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            stop("2026-12-01T10:00:00Z"),
            boot("2026-12-02T00:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(
            r.outcome,
            Outcome::Normal {
                duration_secs: None
            }
        );
        assert_eq!(r.end_at, Some(t("2026-12-01T10:00:00Z")));
    }

    #[test]
    fn nothing_in_previous_session() {
        let events = [boot("2026-12-01T00:00:00Z"), boot("2026-12-02T00:00:00Z")];
        let r = analyze(&events, &Options::default());
        assert_eq!(r.outcome, Outcome::Unknown(UnknownReason::NoShutdownRecord));
    }

    #[test]
    fn repeated_starts_count_as_one_operation() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            // 昼にキャンセルされた操作は別扱い
            start("2026-12-01T12:00:00Z", "C:\\a.exe (TEST-PC)", "power off"),
            start("2026-12-01T22:00:00Z", "C:\\a.exe (TEST-PC)", "restart"),
            start("2026-12-01T22:01:00Z", "C:\\a.exe (TEST-PC)", "restart"),
            stop("2026-12-01T22:01:30Z"),
            boot("2026-12-02T00:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        let s = r.start.unwrap();
        assert_eq!(s.time, t("2026-12-01T22:00:00Z"));
        assert_eq!(s.attempts, 2);
        assert_eq!(s.kind, ShutdownKind::Restart);
        assert_eq!(s.initiator, "C:\\a.exe");
        assert_eq!(r.outcome, Outcome::Slow { duration_secs: 90 });
    }

    #[test]
    fn threshold_is_exclusive() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            start("2026-12-01T22:00:00Z", "C:\\a.exe (TEST-PC)", "restart"),
            stop("2026-12-01T22:01:00Z"),
            boot("2026-12-02T00:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(
            r.outcome,
            Outcome::Normal {
                duration_secs: Some(60)
            }
        );
        let r = analyze(
            &events,
            &Options {
                slow_threshold_secs: 59,
            },
        );
        assert_eq!(r.outcome, Outcome::Slow { duration_secs: 60 });
    }

    #[test]
    fn stuck_without_power_button_uses_boot_time() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            start("2026-12-01T22:00:00Z", "C:\\a.exe (TEST-PC)", "restart"),
            crash("2026-12-01T22:10:00Z"),
            boot("2026-12-01T22:10:10Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(
            r.outcome,
            Outcome::Stuck {
                stuck_secs: 600,
                forced_off_at: None
            }
        );
        assert!(r.needs_attention());
    }

    #[test]
    fn crash_of_previous_boot_is_not_counted_again() {
        // 前回の起動自体が 41 からの復帰だった（41 は前回の 6005 より前に並ぶ）
        let events = [
            crash("2026-12-01T00:00:00Z"),
            boot("2026-12-01T00:00:10Z"),
            start("2026-12-01T22:00:00Z", "C:\\a.exe (TEST-PC)", "power off"),
            stop("2026-12-01T22:00:20Z"),
            boot("2026-12-02T07:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(
            r.outcome,
            Outcome::Normal {
                duration_secs: Some(20)
            }
        );
        assert_eq!(r.start.unwrap().kind, ShutdownKind::PowerOff);
    }

    #[test]
    fn windows_update_initiator() {
        let events = [
            boot("2026-12-01T00:00:00Z"),
            start(
                "2026-12-01T03:00:00Z",
                "C:\\WINDOWS\\uus\\AMD64\\MoUsoCoreWorker.exe (TEST-PC)",
                "再起動",
            ),
            stop("2026-12-01T03:00:20Z"),
            boot("2026-12-01T03:05:00Z"),
        ];
        let s = analyze(&events, &Options::default()).start.unwrap();
        assert!(s.by_windows_update);
        assert_eq!(s.kind, ShutdownKind::Restart);
    }

    #[test]
    fn delays_are_grouped_by_path_case_insensitively() {
        let delay = |time, path: &str, ms| {
            ev(
                WINSRVEXT,
                PROCESS_DELAYED_SHUTDOWN,
                time,
                &[
                    ("ProcessImageFileNameWin32", path),
                    ("ShutdownDuration", ms),
                ],
            )
        };
        let events = [
            boot("2026-12-01T00:00:00Z"),
            delay("2026-12-01T21:00:00Z", "C:\\early.exe", "5000"), // 開始前なので数えない
            start("2026-12-01T22:00:00Z", "C:\\a.exe (TEST-PC)", "restart"),
            delay("2026-12-01T22:00:05Z", "C:\\Steam\\web.exe", "5000"),
            delay("2026-12-01T22:00:06Z", "C:\\other.exe", "500"),
            delay("2026-12-01T22:00:07Z", "c:\\steam\\WEB.exe", "5000"),
            delay("2026-12-01T22:00:08Z", "", "5000"), // パスなしは捨てる
            stop("2026-12-01T22:00:20Z"),
            boot("2026-12-02T00:00:00Z"),
        ];
        let r = analyze(&events, &Options::default());
        assert_eq!(r.delays.len(), 2);
        assert_eq!(r.delays[0].path, "C:\\Steam\\web.exe");
        assert_eq!(r.delays[0].count, 2);
        assert_eq!(r.delays[0].total_ms, 10_000);
        assert_eq!(r.delays[1].path, "C:\\other.exe");
    }

    #[test]
    fn classify_kind_variants() {
        assert_eq!(classify_kind("再起動"), ShutdownKind::Restart);
        assert_eq!(classify_kind("restart"), ShutdownKind::Restart);
        assert_eq!(classify_kind("電源を切る"), ShutdownKind::PowerOff);
        assert_eq!(classify_kind("電源オフ"), ShutdownKind::PowerOff);
        assert_eq!(classify_kind("power off"), ShutdownKind::PowerOff);
        assert_eq!(
            classify_kind("Neustart"),
            ShutdownKind::Other("Neustart".into())
        );
    }

    #[test]
    fn strip_suffix_only_when_it_is_the_computer() {
        assert_eq!(
            strip_computer_suffix("C:\\a.exe (TEST-PC)", "test-pc"),
            "C:\\a.exe"
        );
        assert_eq!(
            strip_computer_suffix("C:\\a (x86)\\b.exe", "TEST-PC"),
            "C:\\a (x86)\\b.exe"
        );
        assert_eq!(file_name("C:\\a\\b.exe"), "b.exe");
        assert_eq!(file_name("b.exe"), "b.exe");
    }
}
