//! ファイルを既定のアプリ（HTML なら既定のブラウザー）で開く。

use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Debug, thiserror::Error)]
#[error("ファイルを開けない（ShellExecute の戻り値 {0}）")]
pub struct OpenError(isize);

pub fn open(path: &Path) -> Result<(), OpenError> {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: 文字列はすべて NUL 終端で、呼び出しの間は生きている。
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // 32 以下はエラー（ShellExecute の仕様）
    let code = r.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(OpenError(code))
    }
}
