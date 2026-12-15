//! ShutdownLens の exe。
//!
//! 常駐（v0.2 以降）とログオン時の起動でコンソール窓を出さないよう、ウィンドウズ サブシステムで作る。
//! コマンドラインから使うときは親のコンソールにつないで出力する。

#![windows_subsystem = "windows"]
#![deny(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use tracing::{info, warn};

use shutdown_lens::cli::{self, ArgError, Command};
use shutdown_lens::i18n::Lang;
use shutdown_lens::render::{self, Context};
use shutdown_lens::report::{self, Options, Report};
use shutdown_lens::sys::notify::Balloon;
use shutdown_lens::{eventlog, logging, paths, sys};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 同時に 1 つだけ動かすための mutex 名（同じログオンセッションの中で）
const INSTANCE_NAME: &str = "Local\\ShutdownLens";
/// 通知を出してから、クリックを待つ最長時間
const NOTIFY_WAIT: Duration = Duration::from_secs(10 * 60);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lang = sys::locale::ui_lang();
    let command = cli::parse(&args);
    if command != Ok(Command::Startup) {
        sys::console::attach_parent();
    }
    logging::init(paths::logs_dir().as_deref());

    let result = match command {
        Ok(Command::Startup) => startup(lang),
        Ok(Command::Report { open, out }) => report_command(lang, open, out),
        Ok(Command::Help) => {
            print!("{}", lang.cli_help(VERSION));
            Ok(())
        }
        Ok(Command::Version) => {
            println!("shutdown-lens {VERSION}");
            Ok(())
        }
        Err(ArgError::Unknown(arg)) => Err(anyhow!(lang.cli_unknown_arg(&arg))),
        Err(ArgError::MissingValue(flag)) => Err(anyhow!(lang.cli_missing_value(flag))),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("{}", lang.cli_error(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    }
}

/// 判定に使う OS の情報をまとめたもの。
struct Env {
    lang: Lang,
    user_profile: Option<String>,
    tz: sys::tz::SystemTimeZone,
}

impl Env {
    fn new(lang: Lang) -> Self {
        Self {
            lang,
            user_profile: paths::user_profile(),
            tz: sys::tz::SystemTimeZone,
        }
    }

    fn context(&self) -> Context<'_> {
        Context {
            lang: self.lang,
            tz: &self.tz,
            user_profile: self.user_profile.as_deref(),
            version: VERSION,
        }
    }
}

fn analyze_last_shutdown() -> Result<Report> {
    let events = eventlog::read_recent(eventlog::DEFAULT_DAYS)?;
    info!("イベントを {} 件読んだ", events.len());
    let report = report::analyze(&events, &Options::default());
    info!("判定: {:?}", report.outcome);
    Ok(report)
}

/// HTML を書く。返り値の bool は「新しく作ったか」（同じシャットダウンのレポートがすでにあれば false）。
fn save_html(report: &Report, env: &Env, out: Option<&Path>) -> Result<(PathBuf, bool)> {
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => {
            let dir = paths::reports_dir().ok_or_else(|| anyhow!(env.lang.err_no_data_dir()))?;
            fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
            let stamp = report
                .key_time()
                .map(|t| shutdown_lens::time::TimeZone::to_local(&env.tz, t).file_stamp())
                .unwrap_or_else(|| "unknown".to_string());
            dir.join(format!("{stamp}.html"))
        }
    };
    let existed = path.exists();
    fs::write(&path, render::html(report, &env.context()))
        .with_context(|| path.display().to_string())?;
    Ok((path, !existed))
}

fn report_command(lang: Lang, open: bool, out: Option<PathBuf>) -> Result<()> {
    let env = Env::new(lang);
    let report = analyze_last_shutdown()?;
    print!("{}", render::text(&report, &env.context()));
    let (path, _) = save_html(&report, &env, out.as_deref())?;
    println!("\n{}", lang.cli_report_saved(&path.display().to_string()));
    if open {
        sys::shell::open(&path)?;
    }
    Ok(())
}

/// ログオン時の動作。前回のシャットダウンに問題があり、まだ知らせていなければ通知する。
fn startup(lang: Lang) -> Result<()> {
    let Some(_lock) = sys::single_instance::acquire(INSTANCE_NAME) else {
        info!("すでに動いているので終了");
        return Ok(());
    };
    let env = Env::new(lang);
    let report = analyze_last_shutdown()?;
    let (path, created) = save_html(&report, &env, None)?;
    if !report.needs_attention() {
        return Ok(());
    }
    if !created {
        info!("このシャットダウンは通知済み: {}", path.display());
        return Ok(());
    }

    let ctx = env.context();
    let (title, body) = render::notification(&report, &ctx);
    let balloon = Balloon {
        title: &title,
        body: &body,
        tip: "ShutdownLens",
        warning: !matches!(report.outcome, report::Outcome::Slow { .. }),
    };
    let target = path.clone();
    sys::notify::show_and_wait(
        &balloon,
        NOTIFY_WAIT,
        Box::new(move || {
            if let Err(e) = sys::shell::open(&target) {
                warn!("レポートを開けない: {e}");
            }
        }),
    )?;
    Ok(())
}
