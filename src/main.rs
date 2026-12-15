//! ShutdownLens の exe。
//!
//! 常駐とログオン時の起動でコンソール窓を出さないよう、ウィンドウズ サブシステムで作る。
//! コマンドラインから使うときは親のコンソールにつないで出力する。

#![windows_subsystem = "windows"]
#![deny(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Result, anyhow};

use shutdown_lens::cli::{self, ArgError, Command};
use shutdown_lens::config;
use shutdown_lens::guard::{Decision, Inputs};
use shutdown_lens::history::{self, GuardState, Learned};
use shutdown_lens::i18n::Lang;
use shutdown_lens::render::mask_text;
use shutdown_lens::reports::{self, DisplayEnv};
use shutdown_lens::{guard, logging, paths, render, status, sys, tray};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lang = sys::locale::ui_lang();
    let command = cli::parse(&args);
    if command != Ok(Command::Startup) {
        sys::console::attach_parent();
    }
    logging::init(paths::logs_dir().as_deref());

    let result = match command {
        Ok(Command::Startup) => tray::run(lang, VERSION),
        Ok(Command::Report { open, out }) => report_command(lang, open, out),
        Ok(Command::Check) => check_command(lang),
        Ok(Command::Simulate { lparam }) => simulate_command(lang, lparam),
        Ok(Command::Uninstall) => uninstall_command(lang),
        Ok(Command::History) => history_command(lang),
        Ok(Command::Doctor) => doctor_command(lang),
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

    let code = match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("{}", lang.cli_error(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    };
    // 書き込み待ちのログを書き出してから終わる（長くは待たない）
    logging::flush(Duration::from_millis(500));
    code
}

fn load_config() -> config::Config {
    let loaded = config::load(paths::config_file().as_deref());
    if let Some(e) = &loaded.error {
        eprintln!(
            "config.toml: {}",
            mask_text(e, paths::user_profile().as_deref())
        );
    }
    loaded.config
}

fn report_command(lang: Lang, open: bool, out: Option<PathBuf>) -> Result<()> {
    let env = DisplayEnv::new(lang, VERSION);
    // 常駐が動いていれば、状態ファイルはすでに今回の起動のものになっている。
    // その場合は estimate_stage が「前回の起動のものではない」と判断して使わない
    let state: Option<GuardState> = paths::state_file().as_deref().and_then(history::read_json);
    let analysis = reports::analyze_recent(&load_config(), state.as_ref())?;
    print!("{}", render::text(&analysis.report, &env.context()));
    let (path, _) = reports::save_html(&analysis.report, &env, out.as_deref())?;
    println!("\n{}", lang.cli_report_saved(&path.display().to_string()));
    if open {
        sys::shell::open(&path)?;
    }
    Ok(())
}

fn check_command(lang: Lang) -> Result<()> {
    let config = load_config();
    let analysis = reports::analyze_recent(&config, None)?;
    let learned: Learned = paths::learned_file()
        .as_deref()
        .and_then(history::read_json)
        .unwrap_or_default();
    let inputs = Inputs {
        delayed: analysis.delayed(),
        learned: learned.approved_set(),
    };
    let cands = guard::scan(&inputs, &config)?;
    print!(
        "{}",
        render::check_text(&cands, lang, paths::user_profile().as_deref())
    );
    Ok(())
}

fn simulate_command(lang: Lang, lparam: u32) -> Result<()> {
    // 設定の誤りがあれば先に知らせる（判定は既定値で行われる）
    let _ = load_config();
    let sim = tray::simulate(lang, VERSION, lparam)?;
    println!(
        "{}",
        lang.simulate_result(sim.allowed, sim.lparam, sim.elapsed.as_millis())
    );
    if let Some(text) = &sim.reason_text {
        println!("{}", lang.simulate_detail(lang.label_reason_text(), text));
    }
    match sim.last.as_ref().map(|l| &l.decision) {
        Some(Decision::Allow(pass)) => {
            println!(
                "{}",
                lang.simulate_detail(lang.label_pass_reason(), &lang.pass_reason(pass))
            );
        }
        Some(Decision::Block {
            candidates: cands, ..
        }) => {
            for (label, n) in render::unique_labels(cands, lang) {
                let suffix = if n > 1 {
                    format!(" ×{n}")
                } else {
                    String::new()
                };
                println!("  - {label}{suffix}");
            }
        }
        None => {}
    }
    Ok(())
}

fn uninstall_command(lang: Lang) -> Result<()> {
    sys::autostart::remove()?;
    println!("{}", lang.uninstall_done());
    Ok(())
}

fn history_command(lang: Lang) -> Result<()> {
    let env = DisplayEnv::new(lang, VERSION);
    let entries = paths::history_file()
        .map(|p| history::read_history(&p))
        .unwrap_or_default();
    print!("{}", render::history_text(&entries, &env.context()));
    Ok(())
}

fn doctor_command(lang: Lang) -> Result<()> {
    let env = DisplayEnv::new(lang, VERSION);
    let title = tray::resident_window_title()?;
    let resident = status::query_resident(
        status::ResidentWindow {
            class: tray::RESIDENT_CLASS,
            title: &title,
        },
        env.user_profile.as_deref(),
    );
    let st = status::collect(VERSION, resident, status::Known::default());
    print!("{}", status::text(&st, &env.context()));
    Ok(())
}
