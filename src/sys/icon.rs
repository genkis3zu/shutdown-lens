//! `icon::render` の絵から HICON を作る。

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, IDI_APPLICATION, LoadIconW, SM_CXSMICON,
};

/// トレイ用の小さいアイコンの大きさ（画面の拡大率に合わせた値）。
pub fn small_icon_size() -> u32 {
    // SAFETY: 引数は定数。
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
    u32::try_from(n)
        .ok()
        .filter(|&n| (16..=256).contains(&n))
        .unwrap_or(16)
}

/// OS 標準のアプリケーションのアイコン（自分のアイコンを作れなかったとき用）。
pub fn fallback() -> HICON {
    // SAFETY: OS 標準のアイコンを読むだけ。
    unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
}

/// 0xAARRGGBB（上の行から）の絵から HICON を作る。失敗したら `None`。
pub fn from_pixels(size: u32, pixels: &[u32]) -> Option<HICON> {
    if pixels.len() != (size * size) as usize {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // 負の高さ＝上の行から
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: bmi は有効な 32 ビットの DIB の説明。bits に書き込み先が返る。
    let color = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        // SAFETY: 作ったばかりのビットマップ。
        let _ = unsafe { DeleteObject(color.into()) };
        return None;
    }
    // SAFETY: bits は size×size 個の 32 ビット画素の領域（直前に作った DIB）。
    unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len()) };

    // 透明マスクは全部 0（アルファで透明を表す）
    let mask_bytes = vec![0u8; (size.div_ceil(16) * 2 * size) as usize];
    // SAFETY: mask_bytes は 1 ビット × size×size（行は 2 バイト境界）分ある。
    let mask = unsafe {
        CreateBitmap(
            size as i32,
            size as i32,
            1,
            1,
            Some(mask_bytes.as_ptr().cast()),
        )
    };

    let info = ICONINFO {
        fIcon: true.into(),
        hbmMask: mask,
        hbmColor: color,
        ..Default::default()
    };
    // SAFETY: info のビットマップはどちらも有効。CreateIconIndirect は複製を作るので、後で消してよい。
    let icon = unsafe { CreateIconIndirect(&info) }.ok();
    // SAFETY: 自分で作ったビットマップ。
    unsafe {
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
    }
    icon
}
