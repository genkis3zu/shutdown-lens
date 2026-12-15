//! Win32 の呼び出し。`unsafe` はこのフォルダーの中だけで使い、各ブロックに `// SAFETY:` を書く。
//!
//! ここの関数は失敗しても panic しない（`Result` か既定値を返す）。

pub mod autostart;
pub mod console;
pub mod evt;
pub mod icon;
pub mod locale;
pub mod process;
pub mod shell;
pub mod single_instance;
pub mod tz;
pub mod window;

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
    use super::copy_to_wide_buf;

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
