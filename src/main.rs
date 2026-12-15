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
use shutdown_lens::guard::Decision;
use shutdown_lens::i18n::Lang;
use shutdown_lens::reports::{self, DisplayEnv};
use shutdown_lens::{guard, logging, paths, render, sys, tray};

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

fn report_command(lang: Lang, open: bool, out: Option<PathBuf>) -> Result<()> {
    let env = DisplayEnv::new(lang, VERSION);
    let (report, _) = reports::analyze_recent()?;
    print!("{}", render::text(&report, &env.context()));
    let (path, _) = reports::save_html(&report, &env, out.as_deref())?;
    println!("\n{}", lang.cli_report_saved(&path.display().to_string()));
    if open {
        sys::shell::open(&path)?;
    }
    Ok(())
}

fn check_command(lang: Lang) -> Result<()> {
    let (_, delayed) = reports::analyze_recent()?;
    let cands = guard::scan(&delayed)?;
    print!(
        "{}",
        render::check_text(&cands, lang, paths::user_profile().as_deref())
    );
    Ok(())
}

fn simulate_command(lang: Lang, lparam: u32) -> Result<()> {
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
