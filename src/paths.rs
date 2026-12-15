//! データの置き場所。すべて %LOCALAPPDATA%\ShutdownLens の下（消せば完全に消える）。
//!
//! 開発・確認用に環境変数 `SHUTDOWN_LENS_INSTANCE` で別名の常駐にすると、データと設定も
//! `ShutdownLens.<名前>` の下に分かれる（SPEC 4.8）。値が使えないときは置き場所を返さない。

use std::env;
use std::path::PathBuf;

pub const APP_DIR: &str = "ShutdownLens";
const INSTANCE_VAR: &str = "SHUTDOWN_LENS_INSTANCE";

/// どの常駐として動くか（SPEC 4.8）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Instance {
    /// 通常
    Default,
    /// 開発・確認用の別名（データも設定も別。Guard は止めず、自動起動にも触れない）
    Dev(String),
    /// `SHUTDOWN_LENS_INSTANCE` が指定されているが使えない値（通常の常駐に戻さず、何もしない）
    Invalid(String),
}

/// `SHUTDOWN_LENS_INSTANCE` の値を読む。英数字と `-` だけ、1〜32 文字。
/// 小文字にそろえる（mutex の名前は大文字小文字を区別するが、フォルダー名は区別しないので、
/// `Test` と `test` が別の常駐なのに同じデータを使うことのないように）。
pub fn parse_instance(value: Option<&str>) -> Instance {
    match value {
        None => Instance::Default,
        Some(s)
            if (1..=32).contains(&s.len())
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
        {
            Instance::Dev(s.to_ascii_lowercase())
        }
        Some(s) => Instance::Invalid(s.to_string()),
    }
}

pub fn instance() -> Instance {
    let value = env::var_os(INSTANCE_VAR).map(|v| v.to_string_lossy().into_owned());
    parse_instance(value.as_deref())
}

/// データと設定のフォルダー名。使えない別名なら `None`。
fn app_dir_name() -> Option<String> {
    match instance() {
        Instance::Default => Some(APP_DIR.to_string()),
        Instance::Dev(name) => Some(format!("{APP_DIR}.{name}")),
        Instance::Invalid(_) => None,
    }
}

/// `%LOCALAPPDATA%\ShutdownLens`
pub fn data_dir() -> Option<PathBuf> {
    let name = app_dir_name()?;
    env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(name))
}

pub fn reports_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("reports"))
}

pub fn logs_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("logs"))
}

/// パスの伏せ字に使う `%USERPROFILE%` の値。
pub fn user_profile() -> Option<String> {
    env::var("USERPROFILE").ok().filter(|v| !v.is_empty())
}

/// `%APPDATA%\ShutdownLens\config.toml`（設定は移動プロファイルに載る側に置く）
pub fn config_file() -> Option<PathBuf> {
    let name = app_dir_name()?;
    env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(name).join("config.toml"))
}

/// Guard の状態（`state.json`）
pub fn state_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("state.json"))
}

/// シャットダウンの履歴（`history.jsonl`）
pub fn history_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("history.jsonl"))
}

/// 学習リスト（`learned.json`）
pub fn learned_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("learned.json"))
}

/// 一時停止（`pause.json`）
pub fn pause_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("pause.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_names_are_checked() {
        assert_eq!(parse_instance(None), Instance::Default);
        assert_eq!(parse_instance(Some("t1")), Instance::Dev("t1".into()));
        assert_eq!(parse_instance(Some("a-b-3")), Instance::Dev("a-b-3".into()));
        // 大文字小文字の違いは同じ常駐（フォルダー名は区別されないため）
        assert_eq!(parse_instance(Some("Test")), parse_instance(Some("test")));
        // 使えない値は通常の常駐に戻さない
        for bad in ["", "test_1", "a b", "../x", "ｔ", &"x".repeat(33)] {
            assert_eq!(
                parse_instance(Some(bad)),
                Instance::Invalid(bad.to_string()),
                "{bad}"
            );
        }
    }
}
