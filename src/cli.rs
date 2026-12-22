//! コマンドライン引数の解釈（純粋関数）。

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// 引数なし。常駐する（トレイ・Guard・起動時の通知）
    Startup,
    /// 前回のシャットダウンのレポートを表示し、HTML を保存する
    Report {
        open: bool,
        out: Option<PathBuf>,
    },
    /// 今シャットダウンしたら止めるプロセスを一覧にする
    Check,
    /// 自分のウィンドウに WM_QUERYENDSESSION を送って Guard を確かめる（lParam を指定）
    Simulate {
        lparam: u32,
    },
    /// 自動起動の登録を消す
    Uninstall,
    /// シャットダウンの履歴を表示する
    History,
    /// 状態と設定を表示する（常駐の版、効いている設定、動作環境）
    Doctor,
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgError {
    Unknown(String),
    MissingValue(&'static str),
}

pub fn parse(args: &[String]) -> Result<Command, ArgError> {
    let mut it = args.iter();
    let Some(first) = it.next() else {
        return Ok(Command::Startup);
    };
    match first.as_str() {
        "-h" | "--help" | "help" | "/?" => Ok(Command::Help),
        "-V" | "--version" => Ok(Command::Version),
        "check" => match it.next() {
            None => Ok(Command::Check),
            Some(a) => Err(ArgError::Unknown(a.clone())),
        },
        "--uninstall" => match it.next() {
            None => Ok(Command::Uninstall),
            Some(a) => Err(ArgError::Unknown(a.clone())),
        },
        "history" => match it.next() {
            None => Ok(Command::History),
            Some(a) => Err(ArgError::Unknown(a.clone())),
        },
        "doctor" => match it.next() {
            None => Ok(Command::Doctor),
            Some(a) => Err(ArgError::Unknown(a.clone())),
        },
        "--simulate" => {
            let mut lparam = 0u32;
            for a in it {
                match a.as_str() {
                    "--critical" => lparam |= crate::guard::ENDSESSION_CRITICAL,
                    "--logoff" => lparam |= crate::guard::ENDSESSION_LOGOFF,
                    other => return Err(ArgError::Unknown(other.to_string())),
                }
            }
            Ok(Command::Simulate { lparam })
        }
        "report" => {
            let mut open = false;
            let mut out = None;
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--open" => open = true,
                    // 前回分のみ対応（SPEC 4.5 の `report --last`）
                    "--last" => {}
                    "--out" => {
                        let v = it.next().ok_or(ArgError::MissingValue("--out"))?;
                        out = Some(PathBuf::from(v));
                    }
                    other => return Err(ArgError::Unknown(other.to_string())),
                }
            }
            Ok(Command::Report { open, out })
        }
        other => Err(ArgError::Unknown(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, ArgError> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn parses_commands() {
        assert_eq!(p(&[]), Ok(Command::Startup));
        assert_eq!(p(&["--help"]), Ok(Command::Help));
        assert_eq!(p(&["-V"]), Ok(Command::Version));
        assert_eq!(p(&["check"]), Ok(Command::Check));
        assert_eq!(p(&["--uninstall"]), Ok(Command::Uninstall));
        assert_eq!(p(&["history"]), Ok(Command::History));
        assert_eq!(p(&["doctor"]), Ok(Command::Doctor));
        assert_eq!(p(&["--simulate"]), Ok(Command::Simulate { lparam: 0 }));
        assert_eq!(
            p(&["--simulate", "--critical", "--logoff"]),
            Ok(Command::Simulate {
                lparam: 0xC000_0000
            })
        );
        assert_eq!(
            p(&["report"]),
            Ok(Command::Report {
                open: false,
                out: None
            })
        );
        assert_eq!(
            p(&["report", "--last", "--open", "--out", "r.html"]),
            Ok(Command::Report {
                open: true,
                out: Some(PathBuf::from("r.html"))
            })
        );
    }

    #[test]
    fn rejects_bad_args() {
        assert_eq!(p(&["stats"]), Err(ArgError::Unknown("stats".into())));
        assert_eq!(p(&["doctor", "-v"]), Err(ArgError::Unknown("-v".into())));
        assert_eq!(p(&["check", "-x"]), Err(ArgError::Unknown("-x".into())));
        assert_eq!(
            p(&["--simulate", "--now"]),
            Err(ArgError::Unknown("--now".into()))
        );
        assert_eq!(p(&["report", "-x"]), Err(ArgError::Unknown("-x".into())));
        assert_eq!(
            p(&["report", "--out"]),
            Err(ArgError::MissingValue("--out"))
        );
    }
}
