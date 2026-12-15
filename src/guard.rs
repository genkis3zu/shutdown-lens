//! Guard：WM_QUERYENDSESSION を受けたとき、止めるか素通しするかを決める（SPEC 4.1）。
//!
//! 最重要原則はフェイルオープン。判定は別スレッドで動かし、時間切れ・エラー・panic は
//! すべて素通しにする。止めるのは「実績のあるインタープリター」が動いているときだけ（SPEC 4.4）。

use std::collections::HashSet;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;

use crate::config::{Config, Mode};
use crate::detect::{self, Candidate, Level, Rules};
use crate::report::ShutdownKind;
use crate::{eventlog, report, sys};

/// lParam：アプリを閉じるよう求められた（インストーラーの Restart Manager など）
pub const ENDSESSION_CLOSEAPP: u32 = 0x0000_0001;
/// lParam：止められない・止めてはいけない
pub const ENDSESSION_CRITICAL: u32 = 0x4000_0000;
/// lParam：サインアウト
pub const ENDSESSION_LOGOFF: u32 = 0x8000_0000;

/// 判定にかけてよい時間。過ぎたら素通し（SPEC 5）。
pub const TIME_LIMIT: Duration = Duration::from_secs(1);
/// Windows Update による再起動かを見るとき、何ミリ秒前までの 1074 を見るか。
const UPDATE_LOOKBACK_MS: u64 = 120_000;

/// 判定に使う材料。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    /// 設定のモード
    pub mode: Mode,
    /// 止める段の候補
    pub to_block: Vec<Candidate>,
    /// 直近の 1074 が Windows Update によるもので、設定で止めないことになっている
    pub by_windows_update: bool,
    /// 直近の 1074 の操作（閉じてから続行でやり直すのに使う）
    pub kind: Option<ShutdownKind>,
    /// 止めるときの理由文。UI スレッドの仕事を減らすため、判定スレッドで作る（`collect` は空のまま返す）
    pub reason: String,
}

/// 素通しした理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pass {
    Critical,
    Logoff,
    CloseApp,
    /// トレイアイコンを出せていない（存在が見えない状態では止めない。SPEC 8.1）
    NoTrayIcon,
    /// 一時停止中
    Paused,
    /// 閉じてから続行のやり直し（もう一度は止めない）
    Resumed,
    /// 設定の mode = "off"
    ModeOff,
    /// 設定の mode = "notify"（記録だけ）
    ModeNotify,
    WindowsUpdate,
    NothingToBlock,
    TimedOut,
    Failed(String),
    Panicked,
    /// 開発・確認用の別名の常駐（SHUTDOWN_LENS_INSTANCE。SPEC 4.8）
    DevInstance,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow(Pass),
    Block {
        candidates: Vec<Candidate>,
        /// 理由文（判定スレッドで作ったもの）
        reason: String,
        /// 元の操作（分からなければ `None`）
        kind: Option<ShutdownKind>,
    },
}

/// lParam だけで素通しが決まる場合。
pub fn check_flags(lparam: u32) -> Option<Pass> {
    if lparam & ENDSESSION_CRITICAL != 0 {
        Some(Pass::Critical)
    } else if lparam & ENDSESSION_LOGOFF != 0 {
        Some(Pass::Logoff)
    } else if lparam & ENDSESSION_CLOSEAPP != 0 {
        Some(Pass::CloseApp)
    } else {
        None
    }
}

pub fn decide(findings: Findings) -> Decision {
    if findings.mode == Mode::Off {
        Decision::Allow(Pass::ModeOff)
    } else if findings.to_block.is_empty() {
        Decision::Allow(Pass::NothingToBlock)
    } else if findings.mode == Mode::Notify {
        Decision::Allow(Pass::ModeNotify)
    } else if findings.by_windows_update {
        Decision::Allow(Pass::WindowsUpdate)
    } else {
        Decision::Block {
            candidates: findings.to_block,
            reason: findings.reason,
            kind: findings.kind,
        }
    }
}

/// `work` を別スレッドで動かし、`deadline` までに答えが出なければ素通しにする。
/// 期限は呼ぶ側が問い合わせを受けた時刻から決める（スレッドを作る時間も含めて数える）。
/// lParam で素通しが決まるときは `work` を動かさない。
pub fn evaluate<F>(lparam: u32, deadline: Instant, work: F) -> Decision
where
    F: FnOnce() -> anyhow::Result<Findings> + Send + 'static,
{
    if let Some(pass) = check_flags(lparam) {
        return Decision::Allow(pass);
    }
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("guard-detect".into())
        .spawn(move || {
            let result = panic::catch_unwind(AssertUnwindSafe(work));
            // 受け手が時間切れでいなくなっていても構わない
            let _ = tx.send(result);
        });
    if let Err(e) = spawned {
        return Decision::Allow(Pass::Failed(format!("スレッドを作れない: {e}")));
    }
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Ok(Ok(findings))) => decide(findings),
        Ok(Ok(Err(e))) => Decision::Allow(Pass::Failed(format!("{e:#}"))),
        Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => Decision::Allow(Pass::Panicked),
        Err(RecvTimeoutError::Timeout) => Decision::Allow(Pass::TimedOut),
    }
}

/// 起動時に読んでおく判定の材料。
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// 過去 30 日にシャットダウンを遅らせた exe のパス（小文字）
    pub delayed: HashSet<String>,
    /// 学習リストで承認された exe のパス（小文字）
    pub learned: HashSet<String>,
}

/// いま動いている候補（止める段・見張りの段）を集める。
pub fn scan(inputs: &Inputs, config: &Config) -> anyhow::Result<Vec<Candidate>> {
    let self_pid = std::process::id();
    let session_id =
        sys::process::session_id(self_pid).context("自分のセッション ID を取れない")?;
    let system_root = std::env::var("SystemRoot").ok();
    let include = config.include_patterns();
    let ignore = config.ignore_patterns();
    let rules = Rules {
        interpreters: &config.detect.interpreters,
        include: &include,
        ignore: &ignore,
        learned: &inputs.learned,
        system_root: system_root.as_deref(),
        self_pid,
        session_id,
        delayed_paths: &inputs.delayed,
    };
    let procs = sys::process::snapshot(|name| rules.wants_details(name), session_id)?;
    Ok(detect::find_candidates(&procs, &rules))
}

/// WM_QUERYENDSESSION のときの判定材料を集める（別スレッドで動く）。
pub fn collect(inputs: &Inputs, config: &Config) -> anyhow::Result<Findings> {
    let mut findings = Findings {
        mode: config.mode,
        to_block: Vec::new(),
        by_windows_update: false,
        kind: None,
        reason: String::new(),
    };
    if config.mode == Mode::Off {
        return Ok(findings);
    }
    findings.to_block = scan(inputs, config)?
        .into_iter()
        .filter(|c| c.level == Level::Block)
        .collect();
    if findings.to_block.is_empty() || config.mode == Mode::Notify {
        return Ok(findings);
    }
    // 止める候補があるときだけ、直近の 1074 を見る（Windows Update か、元の操作は何か）
    let latest = eventlog::latest_shutdown_start(UPDATE_LOOKBACK_MS)?
        .as_ref()
        .and_then(report::shutdown_start_from);
    findings.by_windows_update =
        !config.block_on_update_restart && latest.as_ref().is_some_and(|s| s.by_windows_update);
    findings.kind = latest.map(|s| s.kind);
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn soon() -> Instant {
        Instant::now() + TIME_LIMIT
    }

    fn candidate(name: &str) -> Candidate {
        Candidate {
            pid: 1,
            parent_pid: 0,
            exe_name: "python.exe".into(),
            exe_path: Some(r"C:\x\python.exe".into()),
            name: Some(name.into()),
            parent_name: None,
            level: Level::Block,
            why: detect::Why::Record,
            has_visible_window: false,
            created: None,
        }
    }

    fn found(names: &[&str], update: bool) -> Findings {
        Findings {
            mode: Mode::Ask,
            to_block: names.iter().map(|n| candidate(n)).collect(),
            by_windows_update: update,
            kind: Some(ShutdownKind::Restart),
            reason: names.join(","),
        }
    }

    #[test]
    fn flags_pass_without_running_detection() {
        let boom = || -> anyhow::Result<Findings> { panic!("動かしてはいけない") };
        assert_eq!(
            evaluate(ENDSESSION_CRITICAL, soon(), boom),
            Decision::Allow(Pass::Critical)
        );
        assert_eq!(
            evaluate(ENDSESSION_LOGOFF, soon(), boom),
            Decision::Allow(Pass::Logoff)
        );
        assert_eq!(
            evaluate(ENDSESSION_CLOSEAPP, soon(), boom),
            Decision::Allow(Pass::CloseApp)
        );
        // CRITICAL と LOGOFF が両方立っていても素通し
        assert_eq!(
            evaluate(ENDSESSION_CRITICAL | ENDSESSION_LOGOFF, soon(), boom),
            Decision::Allow(Pass::Critical)
        );
    }

    #[test]
    fn blocks_only_when_there_is_something_to_block() {
        assert_eq!(
            evaluate(0, soon(), || Ok(found(&["mail-hub-mcp"], false))),
            Decision::Block {
                candidates: vec![candidate("mail-hub-mcp")],
                reason: "mail-hub-mcp".into(),
                kind: Some(ShutdownKind::Restart),
            }
        );
        let with_mode = |mode| {
            let mut f = found(&["x"], false);
            f.mode = mode;
            decide(f)
        };
        assert_eq!(with_mode(Mode::Off), Decision::Allow(Pass::ModeOff));
        assert_eq!(with_mode(Mode::Notify), Decision::Allow(Pass::ModeNotify));
        // 止める候補がなければ、notify でも「止める対象なし」
        let mut none = found(&[], false);
        none.mode = Mode::Notify;
        assert_eq!(decide(none), Decision::Allow(Pass::NothingToBlock));
        assert_eq!(
            evaluate(0, soon(), || Ok(found(&[], false))),
            Decision::Allow(Pass::NothingToBlock)
        );
        assert_eq!(
            evaluate(0, soon(), || Ok(found(&["x"], true))),
            Decision::Allow(Pass::WindowsUpdate)
        );
    }

    #[test]
    fn timeout_passes_and_returns_promptly() {
        let start = Instant::now();
        let d = evaluate(0, Instant::now() + Duration::from_millis(50), || {
            thread::sleep(Duration::from_millis(500));
            Ok(found(&["late"], false))
        });
        assert_eq!(d, Decision::Allow(Pass::TimedOut));
        assert!(
            start.elapsed() < Duration::from_millis(400),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn errors_and_panics_pass() {
        assert!(matches!(
            evaluate(0, soon(), || anyhow::bail!("壊れた")),
            Decision::Allow(Pass::Failed(m)) if m.contains("壊れた")
        ));
        assert_eq!(
            evaluate(0, soon(), || -> anyhow::Result<Findings> {
                panic!("わざと")
            }),
            Decision::Allow(Pass::Panicked)
        );
    }
}
