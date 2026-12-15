//! イベントログを読んで判定し、HTML レポートを保存する（CLI と常駐の両方が使う）。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use tracing::info;

use crate::config::Config;
use crate::history::{self, GuardState};
use crate::i18n::Lang;
use crate::render::{self, Context};
use crate::report::{self, Options, Report};
use crate::time::TimeZone;
use crate::{detect, eventlog, paths, sys};

/// 表示に使う OS の情報。
pub struct DisplayEnv {
    pub lang: Lang,
    pub user_profile: Option<String>,
    pub tz: sys::tz::SystemTimeZone,
    pub version: &'static str,
}

impl DisplayEnv {
    pub fn new(lang: Lang, version: &'static str) -> Self {
        Self {
            lang,
            user_profile: paths::user_profile(),
            tz: sys::tz::SystemTimeZone,
            version,
        }
    }

    pub fn context(&self) -> Context<'_> {
        Context {
            lang: self.lang,
            tz: &self.tz,
            user_profile: self.user_profile.as_deref(),
            version: self.version,
        }
    }
}

/// 直近 30 日のイベントを読んだ結果。
pub struct Analysis {
    /// 前回のシャットダウンの判定（止まった段階と Guard の記録は、状態ファイルがあれば埋める）
    pub report: Report,
    /// シャットダウンを遅らせた exe のパス（小文字）ごとの回数
    pub delay_counts: HashMap<String, u32>,
}

impl Analysis {
    /// シャットダウンを遅らせた exe のパス（小文字）
    pub fn delayed(&self) -> HashSet<String> {
        self.delay_counts.keys().cloned().collect()
    }
}

/// 直近 30 日のイベントを読み、前回のシャットダウンを判定する。
/// `state` は前回の起動中に書かれた状態ファイル（止まった段階の推定と、Guard の記録に使う）。
pub fn analyze_recent(config: &Config, state: Option<&GuardState>) -> Result<Analysis> {
    let events = eventlog::read_recent(eventlog::DEFAULT_DAYS)?;
    info!("イベントを {} 件読んだ", events.len());
    let options = Options {
        slow_threshold_secs: i64::from(config.slow_threshold_seconds),
    };
    let mut report = report::analyze(&events, &options);
    report.stage = history::estimate_stage(&report, state);
    report.guard = history::guard_note(&report, state);
    info!("判定: {:?}（段階 {:?}）", report.outcome, report.stage);
    Ok(Analysis {
        report,
        delay_counts: detect::delay_counts(&events),
    })
}

/// 判定を履歴に 1 行足す（同じシャットダウンは 1 回だけ）。失敗してもログだけ。
pub fn record_history(report: &Report) {
    let (Some(path), Some(entry)) = (paths::history_file(), history::entry_from_report(report))
    else {
        return;
    };
    match history::append_history(&path, &entry) {
        Ok(true) => info!("履歴に追加"),
        Ok(false) => {}
        Err(e) => tracing::warn!("履歴に書けない: {e}"),
    }
}

/// HTML を書く。返り値の bool は「新しく作ったか」（同じシャットダウンのレポートがすでにあれば false）。
pub fn save_html(report: &Report, env: &DisplayEnv, out: Option<&Path>) -> Result<(PathBuf, bool)> {
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => {
            let dir = paths::reports_dir().ok_or_else(|| anyhow!(env.lang.err_no_data_dir()))?;
            fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
            let stamp = report
                .key_time()
                .map(|t| env.tz.to_local(t).file_stamp())
                .unwrap_or_else(|| "unknown".to_string());
            dir.join(format!("{stamp}.html"))
        }
    };
    let existed = path.exists();
    fs::write(&path, render::html(report, &env.context()))
        .with_context(|| path.display().to_string())?;
    Ok((path, !existed))
}
