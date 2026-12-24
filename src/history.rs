//! 状態ファイル（`state.json`）・履歴（`history.jsonl`）・学習リスト（`learned.json`）・
//! 一時停止（`pause.json`）の読み書きと、止まった段階の推定（SPEC 4.3・4.7）。
//!
//! 読み書きの関数は失敗しても panic しない。書くときは一時ファイルに書いて
//! `sync_all`（FlushFileBuffers）してから置き換える。

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::report::{Outcome, Report};
use crate::time::Timestamp;

// ---- ファイルの読み書き ----

/// JSON を一時ファイルに書いて FlushFileBuffers してから置き換える。
/// 一時ファイルの名前は呼び出しごとに変える（同時に書いても互いの一時ファイルを壊さない）。
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.{n}.tmp", std::process::id()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut f, value)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    // どこで失敗しても一時ファイルを残さない
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// JSON を読む。ないか読めなければ `None`。
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

// ---- 状態ファイル ----

/// Guard の状態。シャットダウンのたびに書き、次の起動時のレポートで読む。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardState {
    /// 常駐を始めた時刻（Unix ミリ秒）
    pub started_at: i64,
    pub query: Option<QueryRecord>,
    pub end: Option<EndRecord>,
    /// 閉じてから続行した
    #[serde(default)]
    pub closed_and_continued: bool,
}

/// WM_QUERYENDSESSION を受けたときの記録。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryRecord {
    pub at: i64,
    pub lparam: u32,
    pub decision: QueryDecision,
    /// 素通しの理由など（表示用）
    pub detail: String,
    /// 止める段の候補の呼び名
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryDecision {
    /// 判定中（判定スレッドが書いた時点）
    Checking,
    Block,
    Pass,
    /// mode = notify で、候補はあったが止めなかった
    Notify,
}

/// WM_ENDSESSION を受けたときの記録。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndRecord {
    pub at: i64,
    /// true ならセッションが終わる（シャットダウンが進んだ）
    pub ending: bool,
}

/// 止まった段階（SPEC 4.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// ShutdownLens に問い合わせが来る前（シャットダウン開始直後、またはアプリへの通知の前）
    BeforeQuery,
    /// 問い合わせは来たが、セッションの終わりの知らせが来ていない（アプリを閉じる段階）
    ClosingApps,
    /// セッションの終わりの知らせは来たが、イベントログが止まっていない（サービス・システムの停止段階）
    StoppingSystem,
}

/// 前回の起動中の状態ファイルから、止まった段階を推定する。止まった（Stuck）ときだけ。
/// 状態ファイルが前回の起動のものでなければ（常駐していなかった等）`None`。
pub fn estimate_stage(report: &Report, state: Option<&GuardState>) -> Option<Stage> {
    if !matches!(report.outcome, Outcome::Stuck { .. }) {
        return None;
    }
    let start = report.start.as_ref()?.time.unix_millis();
    let boot = report.boot_at?.unix_millis();
    let state = state?;
    // 常駐が前回の起動中に動いていたこと
    if state.started_at <= 0 || state.started_at >= boot {
        return None;
    }
    // シャットダウン開始より後の記録だけを使う（少し前に記録される場合を見込んで 5 秒の幅）
    let after = |t: i64| t >= start - 5_000 && t < boot;
    let query = state.query.as_ref().filter(|q| after(q.at));
    let end = state.end.as_ref().filter(|e| after(e.at) && e.ending);
    Some(match (query, end) {
        (None, _) => Stage::BeforeQuery,
        (Some(_), None) => Stage::ClosingApps,
        (Some(_), Some(_)) => Stage::StoppingSystem,
    })
}

/// 前回の起動中の Guard の記録のうち、レポートに載せるもの（前回のシャットダウンより後のもの）。
pub fn guard_note(report: &Report, state: Option<&GuardState>) -> Option<GuardNote> {
    let start = report.start.as_ref()?.time.unix_millis();
    let boot = report.boot_at?.unix_millis();
    let state = state?;
    let query = state.query.as_ref()?;
    if !(query.at >= start - 5_000 && query.at < boot) || query.candidates.is_empty() {
        return None;
    }
    Some(GuardNote {
        decision: query.decision,
        candidates: query.candidates.clone(),
        closed_and_continued: state.closed_and_continued,
    })
}

/// レポートに載せる Guard の記録。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardNote {
    pub decision: QueryDecision,
    pub candidates: Vec<String>,
    #[serde(default)]
    pub closed_and_continued: bool,
}

// ---- 履歴 ----

/// 履歴の 1 行（シャットダウン 1 回分）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// 同じシャットダウンを見分ける値（1074 の時刻、なければ起動時刻。Unix ミリ秒）
    pub key: i64,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub boot: Option<i64>,
    pub duration_secs: Option<i64>,
    pub outcome: String,
    pub delayed: Vec<DelayedRecord>,
    pub guard: Option<GuardNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayedRecord {
    pub path: String,
    pub count: u32,
    pub total_ms: u64,
}

/// 判定の結果を表す短い語（履歴に書く）。
pub fn outcome_word(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Normal { .. } => "normal",
        Outcome::Slow { .. } => "slow",
        Outcome::Stuck { .. } => "stuck",
        Outcome::Crashed => "crashed",
        Outcome::Unknown(_) => "unknown",
    }
}

/// レポートから履歴の 1 行を作る。キーにする時刻がなければ `None`。
pub fn entry_from_report(report: &Report) -> Option<HistoryEntry> {
    let key = report.key_time()?.unix_millis();
    let start = report.start.as_ref().map(|s| s.time);
    let duration_secs = match (&report.outcome, start, report.end_at) {
        (Outcome::Stuck { stuck_secs, .. }, _, _) => Some(*stuck_secs),
        (_, Some(s), Some(e)) => Some(e.secs_since(s)),
        _ => None,
    };
    Some(HistoryEntry {
        key,
        start: start.map(Timestamp::unix_millis),
        end: report.end_at.map(Timestamp::unix_millis),
        boot: report.boot_at.map(Timestamp::unix_millis),
        duration_secs,
        outcome: outcome_word(&report.outcome).to_string(),
        delayed: report
            .delays
            .iter()
            .map(|d| DelayedRecord {
                path: d.path.clone(),
                count: d.count,
                total_ms: d.total_ms,
            })
            .collect(),
        guard: report.guard.clone(),
    })
}

/// 履歴をすべて読む（古い順）。読めない行（UTF-8 でない行も）は飛ばす。
pub fn read_history(path: &Path) -> Vec<HistoryEntry> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    bytes
        .split(|&b| b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect()
}

/// 履歴に 1 行足す。同じキーがすでにあれば足さずに `false`。
pub fn append_history(path: &Path, entry: &HistoryEntry) -> io::Result<bool> {
    if read_history(path).iter().any(|e| e.key == entry.key) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut line = serde_json::to_string(entry)?;
    line.push('\n');
    // 前の書き込みが電源断などで途切れていたら、改行してから足す（途切れた行にくっつけない）
    if fs::read(path).is_ok_and(|b| b.last().is_some_and(|&c| c != b'\n')) {
        line.insert(0, '\n');
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(line.as_bytes())?;
    f.sync_all()?;
    Ok(true)
}

// ---- 学習リスト ----

/// 学習リスト（パスは小文字）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learned {
    #[serde(default)]
    pub approved: Vec<String>,
    #[serde(default)]
    pub rejected: Vec<String>,
    /// トレイ通知で知らせ済みの提案
    #[serde(default)]
    pub notified: Vec<String>,
}

impl Learned {
    pub fn approved_set(&self) -> HashSet<String> {
        self.approved.iter().map(|p| p.to_lowercase()).collect()
    }

    fn decided(&self, path: &str) -> bool {
        let lower = path.to_lowercase();
        self.approved.contains(&lower) || self.rejected.contains(&lower)
    }
}

/// 学習リストを読み直し、`f` で変えて書く。別のスレッドの書き込みを消さないよう、1 つずつ行う。
pub fn update_learned(path: &Path, f: impl FnOnce(&mut Learned)) -> io::Result<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut learned: Learned = read_json(path).unwrap_or_default();
    f(&mut learned);
    write_json(path, &learned)
}

/// 学習リストに提案する exe（パス、回数）。回数の多い順。
/// 条件：2 回以上、インタープリターでない、承認・却下済みでない、`ignored(パス)` でない。
pub fn proposals(
    counts: &std::collections::HashMap<String, u32>,
    learned: &Learned,
    is_interpreter: impl Fn(&str) -> bool,
    ignored: impl Fn(&str) -> bool,
) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = counts
        .iter()
        .filter(|(path, n)| {
            **n >= 2
                && !is_interpreter(crate::report::file_name(path))
                && !learned.decided(path)
                && !ignored(path)
        })
        .map(|(p, n)| (p.clone(), *n))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

// ---- 一時停止 ----

/// 一時停止の状態。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pause {
    /// 次の 1 回だけ素通し
    #[serde(default)]
    pub once: bool,
    /// この日（現地時刻、`2026-12-15`）が終わるまで素通し
    #[serde(default)]
    pub day: Option<String>,
}

impl Pause {
    /// `today`（現地時刻の日付）で一時停止中か。
    pub fn active(&self, today: &str) -> bool {
        self.once || self.day.as_deref() == Some(today)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{ShutdownKind, ShutdownStart};

    fn ts(s: &str) -> Timestamp {
        Timestamp::parse_iso8601(s).unwrap()
    }

    fn stuck() -> Report {
        Report {
            boot_at: Some(ts("2026-12-15T04:31:17Z")),
            start: Some(ShutdownStart {
                time: ts("2026-12-15T04:19:51Z"),
                kind: ShutdownKind::Restart,
                initiator: String::new(),
                reason: String::new(),
                by_windows_update: false,
                attempts: 1,
            }),
            end_at: None,
            outcome: Outcome::Stuck {
                stuck_secs: 641,
                forced_off_at: None,
            },
            delays: Vec::new(),
            services: Vec::new(),
            com_timeouts: Vec::new(),
            popups: Vec::new(),
            hangs: Vec::new(),
            stage: None,
            guard: None,
        }
    }

    fn ms(s: &str) -> i64 {
        ts(s).unix_millis()
    }

    fn state(query: Option<&str>, end: Option<&str>) -> GuardState {
        GuardState {
            started_at: ms("2026-12-15T00:00:00Z"),
            query: query.map(|t| QueryRecord {
                at: ms(t),
                lparam: 0,
                decision: QueryDecision::Pass,
                detail: String::new(),
                candidates: vec!["mail-hub-mcp（python.exe）".into()],
            }),
            end: end.map(|t| EndRecord {
                at: ms(t),
                ending: true,
            }),
            closed_and_continued: false,
        }
    }

    #[test]
    fn stage_from_state() {
        let r = stuck();
        assert_eq!(estimate_stage(&r, None), None);
        assert_eq!(
            estimate_stage(&r, Some(&state(None, None))),
            Some(Stage::BeforeQuery)
        );
        assert_eq!(
            estimate_stage(&r, Some(&state(Some("2026-12-15T04:19:52Z"), None))),
            Some(Stage::ClosingApps)
        );
        assert_eq!(
            estimate_stage(
                &r,
                Some(&state(
                    Some("2026-12-15T04:19:52Z"),
                    Some("2026-12-15T04:19:58Z")
                ))
            ),
            Some(Stage::StoppingSystem)
        );
        // シャットダウンより前の問い合わせ（キャンセルされた前回の操作など）は使わない
        assert_eq!(
            estimate_stage(&r, Some(&state(Some("2026-12-15T03:00:00Z"), None))),
            Some(Stage::BeforeQuery)
        );
        // 常駐が今回の起動の後に始まった状態ファイル（前回の起動のものではない）
        let mut fresh = state(None, None);
        fresh.started_at = ms("2026-12-15T05:00:00Z");
        assert_eq!(estimate_stage(&r, Some(&fresh)), None);
        // 止まっていなければ推定しない
        let mut normal = stuck();
        normal.outcome = Outcome::Normal {
            duration_secs: Some(10),
        };
        assert_eq!(estimate_stage(&normal, Some(&state(None, None))), None);
    }

    #[test]
    fn guard_note_only_for_this_shutdown() {
        let r = stuck();
        let note = guard_note(&r, Some(&state(Some("2026-12-15T04:19:52Z"), None))).unwrap();
        assert_eq!(note.candidates, ["mail-hub-mcp（python.exe）"]);
        assert_eq!(
            guard_note(&r, Some(&state(Some("2026-12-15T03:00:00Z"), None))),
            None
        );
    }

    #[test]
    fn history_round_trip_and_dedupe() {
        let dir =
            std::env::temp_dir().join(format!("shutdown-lens-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("history.jsonl");
        let entry = entry_from_report(&stuck()).unwrap();
        assert_eq!(entry.outcome, "stuck");
        assert_eq!(entry.duration_secs, Some(641));
        assert!(append_history(&path, &entry).unwrap());
        assert!(!append_history(&path, &entry).unwrap());
        let mut other = entry.clone();
        other.key += 1;
        assert!(append_history(&path, &other).unwrap());
        // 壊れた行は飛ばす
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"{broken\n")
            .unwrap();
        assert_eq!(read_history(&path).len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 電源断などで壊れた行があっても、その行だけを飛ばし、前後の行と次に足す行は読める
    #[test]
    fn broken_history_lines_do_not_hide_others() {
        let dir = std::env::temp_dir().join(format!(
            "shutdown-lens-history-broken-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("history.jsonl");
        let entry = |key: i64| {
            let mut e = entry_from_report(&stuck()).unwrap();
            e.key = key;
            e
        };
        let keys = || {
            read_history(&path)
                .iter()
                .map(|e| e.key)
                .collect::<Vec<_>>()
        };

        assert!(append_history(&path, &entry(1)).unwrap());
        // UTF-8 として読めない行
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"\xff\xfe\n");
        fs::write(&path, &bytes).unwrap();
        assert!(append_history(&path, &entry(2)).unwrap());
        assert_eq!(keys(), [1, 2]);
        assert!(!append_history(&path, &entry(2)).unwrap());

        // 改行の前で途切れた行
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"{\"key\":3,");
        fs::write(&path, &bytes).unwrap();
        assert!(append_history(&path, &entry(4)).unwrap());
        assert_eq!(keys(), [1, 2, 4]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn json_files_round_trip() {
        let dir = std::env::temp_dir().join(format!("shutdown-lens-json-{}", std::process::id()));
        let path = dir.join("state.json");
        let s = state(Some("2026-12-15T04:19:52Z"), Some("2026-12-15T04:19:58Z"));
        write_json(&path, &s).unwrap();
        assert_eq!(read_json::<GuardState>(&path), Some(s));
        // 一時ファイルが残っていない
        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .count();
        assert_eq!(leftovers, 0);
        assert_eq!(read_json::<GuardState>(&dir.join("none.json")), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_learned_keeps_what_others_wrote() {
        let dir = std::env::temp_dir().join(format!("sl-learned-{}", std::process::id()));
        let path = dir.join("learned.json");
        update_learned(&path, |l| l.approved.push("a".into())).unwrap();
        update_learned(&path, |l| l.notified.push("b".into())).unwrap();
        let read: Option<Learned> = read_json(&path);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            read,
            Some(Learned {
                approved: vec!["a".into()],
                rejected: Vec::new(),
                notified: vec!["b".into()],
            })
        );
    }

    #[test]
    fn proposals_filter_and_order() {
        let counts: std::collections::HashMap<String, u32> = [
            (r"c:\steam\steamwebhelper.exe".to_string(), 17),
            (r"c:\logi\logioptionsplus_agent.exe".to_string(), 7),
            (r"e:\sm\stabilitymatrix.exe".to_string(), 3),
            (r"c:\once\tool.exe".to_string(), 1),
            (r"d:\dev\.venv\scripts\python.exe".to_string(), 5),
            (r"c:\no\rejected.exe".to_string(), 4),
            (r"c:\x\ignored.exe".to_string(), 9),
        ]
        .into();
        let learned = Learned {
            approved: vec![r"e:\sm\stabilitymatrix.exe".into()],
            rejected: vec![r"c:\no\rejected.exe".into()],
            notified: Vec::new(),
        };
        let p = proposals(
            &counts,
            &learned,
            |name| name.eq_ignore_ascii_case("python.exe"),
            |path| path.contains("ignored"),
        );
        assert_eq!(
            p,
            [
                (r"c:\steam\steamwebhelper.exe".to_string(), 17),
                (r"c:\logi\logioptionsplus_agent.exe".to_string(), 7),
            ]
        );
    }

    #[test]
    fn pause_states() {
        assert!(!Pause::default().active("2026-12-15"));
        assert!(
            Pause {
                once: true,
                day: None
            }
            .active("2026-12-15")
        );
        let today = Pause {
            once: false,
            day: Some("2026-12-15".into()),
        };
        assert!(today.active("2026-12-15"));
        assert!(!today.active("2026-12-16"));
    }
}
