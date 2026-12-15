//! 設定（`%APPDATA%\ShutdownLens\config.toml`）。SPEC 6 章・4.7。
//!
//! ファイルがなければ既定値。読めなければ既定値で動き、理由を返す（呼ぶ側が知らせる）。

use std::path::Path;

use serde::Deserialize;

use crate::detect::DEFAULT_INTERPRETERS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 止めて名前を出す
    #[default]
    Ask,
    /// 止めない。動いていた候補を記録し、次の起動時のレポートに載せる
    Notify,
    /// Guard は何もしない
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub mode: Mode,
    pub block_on_update_restart: bool,
    pub slow_threshold_seconds: u32,
    pub detect: Detect,
    pub close: Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Detect {
    pub interpreters: Vec<String>,
    pub include: Vec<String>,
    pub ignore: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Close {
    pub grace_seconds: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Ask,
            block_on_update_restart: false,
            slow_threshold_seconds: 60,
            detect: Detect::default(),
            close: Close::default(),
        }
    }
}

impl Default for Detect {
    fn default() -> Self {
        Self {
            interpreters: DEFAULT_INTERPRETERS.iter().map(|s| s.to_string()).collect(),
            include: Vec::new(),
            ignore: Vec::new(),
        }
    }
}

impl Default for Close {
    fn default() -> Self {
        Self { grace_seconds: 5 }
    }
}

impl Config {
    pub fn include_patterns(&self) -> Vec<Pattern> {
        self.detect
            .include
            .iter()
            .map(|s| Pattern::new(s))
            .collect()
    }

    pub fn ignore_patterns(&self) -> Vec<Pattern> {
        self.detect.ignore.iter().map(|s| Pattern::new(s)).collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("close.grace_seconds は 0〜60 で指定する（{0}）")]
    Grace(u32),
    #[error("slow_threshold_seconds は 1 以上で指定する（{0}）")]
    SlowThreshold(u32),
    #[error("ファイルを読めない: {0}")]
    Io(#[from] std::io::Error),
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let config: Config = toml::from_str(text)?;
    if config.close.grace_seconds > 60 {
        return Err(ConfigError::Grace(config.close.grace_seconds));
    }
    if config.slow_threshold_seconds == 0 {
        return Err(ConfigError::SlowThreshold(0));
    }
    Ok(config)
}

/// 読み込んだ結果。読めなかったときは既定値と、その理由。
#[derive(Debug, Clone)]
pub struct Loaded {
    pub config: Config,
    pub error: Option<String>,
}

/// `path` を読む。`None` かファイルがなければ既定値（エラーなし）。
pub fn load(path: Option<&Path>) -> Loaded {
    let Some(path) = path else {
        return Loaded {
            config: Config::default(),
            error: None,
        };
    };
    let result = match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(ConfigError::Io(e)),
    };
    match result {
        Ok(config) => Loaded {
            config,
            error: None,
        },
        Err(e) => Loaded {
            config: Config::default(),
            error: Some(e.to_string()),
        },
    }
}

/// 「設定ファイルを開く」で、ファイルがないときに書く雛形。既定値と同じ内容になる。
pub const TEMPLATE: &str = r#"# ShutdownLens の設定
# 書き換えると、再起動しなくても次のシャットダウンから効きます。
# 書き方を間違えると、直すまでシャットダウンは止めず、トレイ通知で知らせます。

# ask    : 止めて名前を出す（既定）
# notify : 止めない。動いていたものを記録して、次の起動時のレポートに載せる
# off    : 何もしない
mode = "ask"

# Windows Update による再起動も止めるか（既定は止めない）
block_on_update_restart = false

# レポートで「遅かった」とする秒数
slow_threshold_seconds = 60

[detect]
# ウィンドウを持たずに動くことが多い exe。過去にシャットダウンを遅らせた記録があれば止める
interpreters = ["python.exe", "pythonw.exe", "node.exe", "bun.exe", "deno.exe", "uv.exe", "uvx.exe", "java.exe", "javaw.exe", "dotnet.exe", "ruby.exe", "php.exe"]

# いつでも止めるもの。exe 名か、パス（* と ? が使える。大文字小文字は区別しない）
# 例: include = ['my-server.exe', 'D:\Dev\*\.venv\Scripts\python.exe']
include = []

# 絶対に止めないもの（書き方は include と同じ。include より優先）
# 例: ignore = ['C:\Users\*\AppData\Roaming\Elgato\StreamDeck\*']
ignore = []

[close]
# 「閉じてから続行」で、ウィンドウを閉じてから強制終了するまで待つ秒数（0〜60）
grace_seconds = 5
"#;

/// exe 名か、パスの glob（`*` と `?`）。大文字小文字は区別しない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    chars: Vec<char>,
    /// `\` か `/` を含む＝パス全体と照らす
    is_path: bool,
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        let normalized = text.trim().replace('/', "\\").to_lowercase();
        Self {
            is_path: normalized.contains('\\'),
            chars: normalized.chars().collect(),
        }
    }

    /// パスと照らすパターンか（照らすにはプロセスを開いてパスを取る必要がある）。
    pub fn is_path(&self) -> bool {
        self.is_path
    }

    pub fn matches(&self, exe_name: &str, exe_path: Option<&str>) -> bool {
        if self.chars.is_empty() {
            return false;
        }
        let target = if self.is_path {
            match exe_path {
                Some(p) => p.replace('/', "\\").to_lowercase(),
                None => return false,
            }
        } else {
            exe_name.to_lowercase()
        };
        let text: Vec<char> = target.chars().collect();
        glob_match(&self.chars, &text)
    }
}

/// `*`（0 文字以上）と `?`（1 文字）だけの glob。
fn glob_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_to_defaults() {
        assert_eq!(parse(TEMPLATE).unwrap(), Config::default());
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn parses_values() {
        let c = parse(
            r#"
mode = "notify"
slow_threshold_seconds = 90
[detect]
include = ["my.exe"]
[close]
grace_seconds = 10
"#,
        )
        .unwrap();
        assert_eq!(c.mode, Mode::Notify);
        assert_eq!(c.slow_threshold_seconds, 90);
        assert_eq!(c.detect.include, ["my.exe"]);
        // 書いていない項目は既定値
        assert_eq!(c.detect.interpreters.len(), DEFAULT_INTERPRETERS.len());
        assert_eq!(c.close.grace_seconds, 10);
    }

    #[test]
    fn rejects_mistakes() {
        assert!(matches!(
            parse("mode = \"block\""),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            parse("modee = \"ask\""),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            parse("[detect]\nincludes = []"),
            Err(ConfigError::Toml(_))
        ));
        assert!(matches!(
            parse("[close]\ngrace_seconds = 61"),
            Err(ConfigError::Grace(61))
        ));
        assert!(matches!(
            parse("slow_threshold_seconds = 0"),
            Err(ConfigError::SlowThreshold(0))
        ));
    }

    #[test]
    fn load_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!("shutdown-lens-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        let missing = load(Some(&path));
        assert_eq!(missing.config, Config::default());
        assert!(missing.error.is_none());

        std::fs::write(&path, "mode = 1").unwrap();
        let broken = load(Some(&path));
        assert_eq!(broken.config, Config::default());
        assert!(broken.error.is_some());

        std::fs::write(&path, "mode = \"off\"").unwrap();
        assert_eq!(load(Some(&path)).config.mode, Mode::Off);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn patterns_match_names_and_paths() {
        let name = Pattern::new("Node.exe");
        assert!(!name.is_path());
        assert!(name.matches("node.EXE", None));
        assert!(!name.matches("nodemon.exe", None));

        let star = Pattern::new("python*.exe");
        assert!(star.matches("pythonw.exe", None));
        assert!(star.matches("python.exe", None));
        assert!(!star.matches("ipython.exe", None));

        let path = Pattern::new(r"D:/Dev/*/.venv/Scripts/python.exe");
        assert!(path.is_path());
        assert!(path.matches(
            "python.exe",
            Some(r"d:\dev\mail-hub-mcp\.venv\scripts\python.exe")
        ));
        assert!(!path.matches("python.exe", Some(r"C:\Python313\python.exe")));
        assert!(!path.matches("python.exe", None));

        let q = Pattern::new("app?.exe");
        assert!(q.matches("app1.exe", None));
        assert!(!q.matches("app.exe", None));

        assert!(!Pattern::new("  ").matches("", None));
        assert!(Pattern::new("*").matches("anything.exe", None));
        assert!(
            Pattern::new(r"C:\Users\*\AppData\Roaming\Elgato\StreamDeck\*").matches(
                "node.exe",
                Some(r"C:\Users\taro\AppData\Roaming\Elgato\StreamDeck\NodeJS\20\node.exe")
            )
        );
    }
}
