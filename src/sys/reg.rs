//! レジストリ（HKLM）の値を読む（`doctor` 用）。

use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::HSTRING;

/// HKLM の文字列の値。なければ `None`。
pub fn hklm_string(subkey: &str, value: &str) -> Option<String> {
    let (k, v) = (HSTRING::from(subkey), HSTRING::from(value));
    let mut bytes = 0u32;
    // SAFETY: データなしで呼ぶと bytes に必要な大きさが入る。
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &k,
            &v,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    }
    .ok()
    .ok()?;
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: buf は size バイトの領域。
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &k,
            &v,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// HKLM の DWORD の値。なければ `None`。
pub fn hklm_dword(subkey: &str, value: &str) -> Option<u32> {
    let (k, v) = (HSTRING::from(subkey), HSTRING::from(value));
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: data は 4 バイトの領域。
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &k,
            &v,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    Some(data)
}
