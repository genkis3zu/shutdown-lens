//! トレイのバルーン通知（Windows 10/11 ではトーストとして出る。AUMID の登録は要らない）。
//!
//! 非表示のトップレベルウィンドウを 1 つ作り、通知アイコンを出し、クリックされるか時間切れまで待つ。
//! このウィンドウは WM_QUERYENDSESSION を既定処理（DefWindowProc は TRUE）に任せるので、
//! シャットダウンを止めない。

use std::cell::{Cell, RefCell};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IDI_INFORMATION,
    IDI_WARNING, LoadIconW, MSG, PostQuitMessage, RegisterClassExW, SetTimer, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, w};

use super::copy_to_wide_buf;

const CALLBACK_MSG: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;
const TIMER_ID: usize = 1;

pub struct Balloon<'a> {
    pub title: &'a str,
    pub body: &'a str,
    /// トレイアイコンにマウスを載せたときの文
    pub tip: &'a str,
    pub warning: bool,
}

thread_local! {
    static ON_CLICK: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    static FINISHED: Cell<bool> = const { Cell::new(false) };
}

/// 通知を出して待つ。クリック（通知またはトレイアイコン）で `on_click` を呼んで戻る。
/// 右クリックか `max_wait` が過ぎたら、何もせずに戻る。
pub fn show_and_wait(
    balloon: &Balloon<'_>,
    max_wait: Duration,
    on_click: Box<dyn FnOnce()>,
) -> windows::core::Result<()> {
    ON_CLICK.with(|c| *c.borrow_mut() = Some(on_click));
    FINISHED.with(|f| f.set(false));

    // SAFETY: None は自分の exe。
    let instance = unsafe { GetModuleHandleW(None) }?.into();
    let class_name = w!("ShutdownLensNotify");
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: class は有効な構造体。2 回目以降の登録失敗（登録済み）は無視してよい。
    unsafe { RegisterClassExW(&class) };

    // SAFETY: 登録したクラス名と NUL 終端の文字列。親なしのトップレベルで、表示はしない。
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            &HSTRING::from("ShutdownLens"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }?;

    let icon_name = if balloon.warning {
        IDI_WARNING
    } else {
        IDI_INFORMATION
    };
    // SAFETY: OS 標準のアイコンを読むだけ。
    let icon = unsafe { LoadIconW(None, icon_name) }.unwrap_or_default();

    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: CALLBACK_MSG,
        hIcon: icon,
        ..Default::default()
    };
    copy_to_wide_buf(&mut nid.szTip, balloon.tip);
    nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;

    // アイコンを出してから版を決め、そのあと通知を出す（版 4 の通知イベントを受け取るため）
    // SAFETY: nid は有効な構造体で、hwnd はこのスレッドのウィンドウ。
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
    if !added {
        // SAFETY: 自分で作ったウィンドウ。
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err(windows::core::Error::from_thread());
    }
    // SAFETY: 同上
    let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &nid) };

    nid.uFlags = NIF_INFO;
    copy_to_wide_buf(&mut nid.szInfoTitle, balloon.title);
    copy_to_wide_buf(&mut nid.szInfo, balloon.body);
    nid.dwInfoFlags = if balloon.warning {
        NIIF_WARNING
    } else {
        NIIF_INFO
    };
    // SAFETY: 同上
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };

    let ms = u32::try_from(max_wait.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: このスレッドのウィンドウに WM_TIMER を送らせる。コールバック関数は使わない。
    unsafe { SetTimer(Some(hwnd), TIMER_ID, ms, None) };

    let mut msg = MSG::default();
    loop {
        // SAFETY: msg はスタック上の構造体。0 は WM_QUIT、-1 はエラー。
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break;
        }
        // SAFETY: GetMessageW が埋めた msg をそのまま渡す。
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// 通知アイコンを消し、ウィンドウを閉じる（→ WM_DESTROY → メッセージループ終了）。
fn finish(hwnd: HWND) {
    if FINISHED.with(|f| f.replace(true)) {
        return;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    // SAFETY: 自分で追加したアイコンと、自分で作ったウィンドウ。
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        let _ = DestroyWindow(hwnd);
    }
}

fn run_on_click() {
    if let Some(f) = ON_CLICK.with(|c| c.borrow_mut().take()) {
        // ウィンドウプロシージャの外へ panic を出さない
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        CALLBACK_MSG => {
            // 版 4 では lParam の下位 16 ビットがイベント
            let event = (lparam.0 as u32) & 0xFFFF;
            match event {
                NIN_BALLOONUSERCLICK | NIN_SELECT => {
                    run_on_click();
                    finish(hwnd);
                }
                WM_CONTEXTMENU => finish(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            finish(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: このスレッドのメッセージループを終わらせるだけ。
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // WM_QUERYENDSESSION を含め、ほかは既定処理（シャットダウンを止めない）
        // SAFETY: 受け取った引数をそのまま渡す。
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
