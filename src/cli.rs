//! コマンドライン引数の解釈（純粋関数）。

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// 引数なし。ログオン時の動作：判定して、問題があれば通知する
    Startup,
    /// 前回のシャットダウンのレポートを表示し、HTML を保存する
    Report {
        open: bool,
        out: Option<PathBuf>,
    },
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
        assert_eq!(p(&["check"]), Err(ArgError::Unknown("check".into())));
        assert_eq!(p(&["report", "-x"]), Err(ArgError::Unknown("-x".into())));
        assert_eq!(
            p(&["report", "--out"]),
            Err(ArgError::MissingValue("--out"))
        );
    }
}
