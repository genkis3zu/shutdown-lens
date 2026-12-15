//! イベントログを読んで判定し、HTML レポートを保存する（CLI と常駐の両方が使う）。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use tracing::info;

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

/// 直近 30 日のイベントから、前回のシャットダウンの判定と、シャットダウンを遅らせた exe のパスを得る。
pub fn analyze_recent() -> Result<(Report, HashSet<String>)> {
    let events = eventlog::read_recent(eventlog::DEFAULT_DAYS)?;
    info!("イベントを {} 件読んだ", events.len());
    let report = report::analyze(&events, &Options::default());
    info!("判定: {:?}", report.outcome);
    Ok((report, detect::delayed_paths(&events)))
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
