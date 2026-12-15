//! ファイルを既定のアプリ（HTML なら既定のブラウザー）で開く。

use std::path::Path;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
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

/// 別のスレッドでファイルを開く（呼んだスレッドは待たない）。
/// ShellExecute は COM のシェル拡張を使うことがあるので、そのスレッドで COM を初期化する。
pub fn open_in_background(
    path: std::path::PathBuf,
    on_error: impl FnOnce(OpenError) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("open-file".into())
        .spawn(move || {
            // SAFETY: このスレッドで初めての COM 初期化。成功したときだけ最後に解除する。
            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let result = open(&path);
            if hr.is_ok() {
                // SAFETY: 上の CoInitializeEx が成功したときだけ呼ぶ。
                unsafe { CoUninitialize() };
            } else {
                tracing::warn!("COM を初期化できない（そのまま開く）: {hr:?}");
            }
            // 知らせは COM を解除してから（知らせる側で何かあっても解除を飛ばさない）
            if let Err(e) = result {
                on_error(e);
            }
        });
    if spawned.is_err() {
        tracing::warn!("ファイルを開くスレッドを作れない");
    }
}

/// システムフォルダー（`C:\Windows\System32`）。取れなければ `None`。
/// 外部の exe は名前だけで起動せず、ここからの絶対パスで起動する（同じフォルダーの偽物を拾わない）。
pub fn system_directory() -> Option<std::path::PathBuf> {
    let mut buf = [0u16; 260];
    // SAFETY: buf は 260 文字分の書き込み可能な領域。戻り値は書いた文字数（足りなければ必要な数）。
    let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &buf[..n],
    )))
}
