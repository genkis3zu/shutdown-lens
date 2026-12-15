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
