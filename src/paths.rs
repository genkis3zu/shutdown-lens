//! データの置き場所。すべて %LOCALAPPDATA%\ShutdownLens の下（消せば完全に消える）。

use std::env;
use std::path::PathBuf;

pub const APP_DIR: &str = "ShutdownLens";

/// `%LOCALAPPDATA%\ShutdownLens`
pub fn data_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(APP_DIR))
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
    env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(APP_DIR).join("config.toml"))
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
