//! Win32 の呼び出し。`unsafe` はこのフォルダーの中だけで使い、各ブロックに `// SAFETY:` を書く。
//!
//! ここの関数は失敗しても panic しない（`Result` か既定値を返す）。

pub mod autostart;
pub mod console;
pub mod evt;
pub mod icon;
pub mod instance;
pub mod locale;
pub mod power;
pub mod process;
pub mod reg;
pub mod shell;
pub mod single_instance;
pub mod tz;
pub mod window;

/// HRESULT_FROM_WIN32 と同じ変換で、エラーが Win32 のエラー `code` か確かめる。
pub(crate) fn is_win32_error(
    e: &windows::core::Error,
    code: windows::Win32::Foundation::WIN32_ERROR,
) -> bool {
    const FACILITY_WIN32: u32 = 7;
    e.code() == windows::core::HRESULT::from_components(1, FACILITY_WIN32, code.0 & 0xFFFF)
}

/// 固定長の UTF-16 バッファーに、入りきる分だけ NUL 終端で書く。
fn copy_to_wide_buf(dst: &mut [u16], s: &str) {
    let Some(max) = dst.len().checked_sub(1) else {
        return;
    };
    let mut n = 0;
    for unit in s.encode_utf16().take(max) {
        dst[n] = unit;
        n += 1;
    }
    // サロゲートペアの途中で切れたら、その半分も落とす
    if n > 0 && (0xD800..0xDC00).contains(&dst[n - 1]) {
        n -= 1;
    }
    dst[n..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::{copy_to_wide_buf, is_win32_error};
    use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, ERROR_NO_MORE_ITEMS};
    use windows::core::{Error, HRESULT};

    #[test]
    fn win32_error_matching() {
        // HRESULT_FROM_WIN32(ERROR_NO_MORE_FILES = 18)
        let e = Error::from(HRESULT(0x8007_0012_u32 as i32));
        assert!(is_win32_error(&e, ERROR_NO_MORE_FILES));
        assert!(!is_win32_error(&e, ERROR_NO_MORE_ITEMS));
    }

    #[test]
    fn truncates_and_terminates() {
        let mut buf = [0xFFFFu16; 4];
        copy_to_wide_buf(&mut buf, "abcdef");
        assert_eq!(buf, [b'a' as u16, b'b' as u16, b'c' as u16, 0]);
        copy_to_wide_buf(&mut buf, "a");
        assert_eq!(buf, [b'a' as u16, 0, 0, 0]);
    }

    #[test]
    fn does_not_split_surrogate_pair() {
        let mut buf = [0xFFFFu16; 3];
        copy_to_wide_buf(&mut buf, "a😀");
        assert_eq!(buf, [b'a' as u16, 0, 0]);
        let mut empty: [u16; 0] = [];
        copy_to_wide_buf(&mut empty, "a");
    }
}
