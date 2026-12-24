//! 常駐用の非表示トップレベルウィンドウ（SPEC 4.1・4.6）。
//!
//! - WM_QUERYENDSESSION / WM_ENDSESSION を受ける（メッセージ専用ウィンドウは受け取れないので使わない）
//! - トレイアイコン、バルーン通知、右クリックメニュー
//! - シャットダウンを止める理由文（ShutdownBlockReason*）
//!
//! フェイルオープン：処理側（`Handler`）が panic したとき、処理中に同じウィンドウへ
//! メッセージが入れ子で来たとき（メニュー表示中など）は、WM_QUERYENDSESSION を素通し（TRUE）にする。

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Shutdown::{
    ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy, ShutdownBlockReasonQuery,
};
use windows::Win32::System::Threading::SetProcessShutdownParameters;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, HICON, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND,
    MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
    WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_ENDSESSION, WM_NULL,
    WM_QUERYENDSESSION, WNDCLASSEXW, WS_OVERLAPPED,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use super::copy_to_wide_buf;

const CALLBACK_MSG: u32 = WM_APP + 1;
/// `WindowRef::post` で使うメッセージ（`APP_MSG + id`）
const APP_MSG: u32 = WM_APP + 0x100;
const APP_MSG_MAX_ID: u32 = 0xFF;
const ICON_ID: u32 = 1;
/// キーボードでの選択（NIN_SELECT | NINF_KEY）
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;

/// トレイアイコンで起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// 左クリック（キーボードでの選択も含む）
    Select,
    /// バルーン通知のクリック
    BalloonClick,
    /// 右クリック
    ContextMenu,
}

/// ウィンドウに届いたことを処理する側。
pub trait Handler {
    /// ウィンドウができた直後に 1 回だけ呼ばれる（トレイアイコンを出す等）。
    fn started(&mut self, hwnd: HWND);
    /// WM_QUERYENDSESSION。true で素通し、false で止める（止めるときは先に理由文を設定する）。
    fn query_end_session(&mut self, hwnd: HWND, lparam: u32) -> bool;
    /// WM_ENDSESSION。`ending` が false ならシャットダウンは取りやめになった。
    fn end_session(&mut self, hwnd: HWND, ending: bool);
    fn tray(&mut self, hwnd: HWND, event: TrayEvent);
    /// エクスプローラーが再起動した（トレイアイコンを出し直す）。
    fn taskbar_created(&mut self, hwnd: HWND);
    /// `WindowRef::post` で送られた知らせ（別スレッドの処理が終わった等）。
    fn app_message(&mut self, _hwnd: HWND, _id: u32) {}
    /// 別の ShutdownLens が起動しようとして、こちらに譲った（`their_version` は向こうの版の数）。
    fn another_started(&mut self, _hwnd: HWND, _their_version: u32) {}
}

thread_local! {
    static HANDLER: RefCell<Option<Box<dyn Handler>>> = RefCell::new(None);
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// 版の問い合わせ（`sys::instance::QUERY_VERSION`）の番号と、答える版の数
    static QUERY_VERSION: Cell<u32> = const { Cell::new(0) };
    static VERSION_CODE: Cell<u32> = const { Cell::new(0) };
    /// 別の ShutdownLens が起動しようとしたことの知らせ（`sys::instance::ANOTHER_STARTED`）の番号
    static ANOTHER_STARTED: Cell<u32> = const { Cell::new(0) };
}

/// 処理側を取り出して呼ぶ。入れ子で呼ばれたとき（取り出し中）と panic したときは `None`。
fn with_handler<R>(f: impl FnOnce(&mut dyn Handler) -> R) -> Option<R> {
    let mut h = HANDLER.with(|c| c.borrow_mut().take())?;
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut *h)));
    HANDLER.with(|c| *c.borrow_mut() = Some(h));
    r.ok()
}

/// 別スレッドからウィンドウに知らせるための参照（HWND はスレッドをまたいで渡せないので数値で持つ）。
#[derive(Debug, Clone, Copy)]
pub struct WindowRef(isize);

impl WindowRef {
    pub fn new(hwnd: HWND) -> Self {
        Self(hwnd.0 as isize)
    }

    /// ウィンドウのスレッドで `Handler::app_message(id)` を呼ばせる。待たずに戻る。
    pub fn post(self, id: u32) -> bool {
        if id > APP_MSG_MAX_ID {
            return false;
        }
        let hwnd = HWND(self.0 as *mut core::ffi::c_void);
        // SAFETY: PostMessageW はどのスレッドから呼んでもよい。ウィンドウがもうなければ失敗するだけ。
        unsafe { PostMessageW(Some(hwnd), APP_MSG + id, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

/// アプリの中で最初にシャットダウンの通知を受け取るようにする（0x3FF はアプリ用の最も早い順位）。
pub fn request_first_shutdown_notification() -> bool {
    // SAFETY: 引数は定数。自分のプロセスの設定を変えるだけ。
    unsafe { SetProcessShutdownParameters(0x3FF, 0) }.is_ok()
}

/// 非表示のトップレベルウィンドウを作る。表示はしない。
/// `title` は、二重に起動したときに `sys::instance::find` で探すのに使う。
/// `version_code` は版の問い合わせへの答え（0 なら答えない）。
pub fn create(
    class_name: &str,
    title: &str,
    version_code: u32,
    handler: Box<dyn Handler>,
) -> windows::core::Result<HWND> {
    HANDLER.with(|c| *c.borrow_mut() = Some(handler));
    // SAFETY: 定数の文字列を登録するだけ。
    let msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TASKBAR_CREATED.with(|c| c.set(msg));
    QUERY_VERSION.with(|c| c.set(super::instance::register(super::instance::QUERY_VERSION)));
    VERSION_CODE.with(|c| c.set(version_code));
    ANOTHER_STARTED.with(|c| c.set(super::instance::register(super::instance::ANOTHER_STARTED)));

    // SAFETY: None は自分の exe。
    let instance = unsafe { GetModuleHandleW(None) }?.into();
    let class = HSTRING::from(class_name);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    // SAFETY: wc は有効な構造体で、class は呼び出しの間生きている。登録済みの失敗は無視してよい。
    unsafe { RegisterClassExW(&wc) };
    // SAFETY: 登録したクラス名。親なしのトップレベルで、表示はしない。
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            &class,
            &HSTRING::from(title),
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
    with_handler(|h| h.started(hwnd));
    Ok(hwnd)
}

/// WM_QUIT が来るまでメッセージを処理する。
pub fn run_message_loop() {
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
}

/// ウィンドウを閉じる（→ WM_DESTROY → メッセージループ終了）。
pub fn destroy(hwnd: HWND) {
    // SAFETY: 自分で作ったウィンドウ。
    let _ = unsafe { DestroyWindow(hwnd) };
}

fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// トレイアイコンを出す。
pub fn tray_add(hwnd: HWND, icon: HICON, tip: &str) -> bool {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = CALLBACK_MSG;
    nid.hIcon = icon;
    copy_to_wide_buf(&mut nid.szTip, tip);
    nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: nid は有効な構造体で、hwnd はこのスレッドのウィンドウ。
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
    if added {
        // SAFETY: 同上
        let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &nid) };
    }
    added
}

/// トレイアイコンの絵と説明を変える。
pub fn tray_update(hwnd: HWND, icon: HICON, tip: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.hIcon = icon;
    copy_to_wide_buf(&mut nid.szTip, tip);
    // SAFETY: 同上
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

/// バルーン通知を出す（Windows 10/11 ではトーストとして出る）。トレイアイコンがない等で
/// Windows が受け付けなければ false。
pub fn tray_balloon(hwnd: HWND, title: &str, body: &str, warning: bool) -> bool {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_INFO;
    copy_to_wide_buf(&mut nid.szInfoTitle, title);
    copy_to_wide_buf(&mut nid.szInfo, body);
    nid.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
    // SAFETY: 同上
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool()
}

pub fn tray_remove(hwnd: HWND) {
    let nid = base_nid(hwnd);
    // SAFETY: 同上
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    Normal,
    Disabled,
    Checked,
    Separator,
}

pub struct MenuItem<'a> {
    pub id: u32,
    pub text: &'a str,
    pub kind: MenuKind,
}

/// マウスの位置にメニューを出し、選ばれた項目の ID を返す（選ばれなければ `None`）。
pub fn popup_menu(hwnd: HWND, items: &[MenuItem<'_>]) -> Option<u32> {
    // SAFETY: 新しいメニューを作るだけ。
    let menu = unsafe { CreatePopupMenu() }.ok()?;
    for item in items {
        let text = HSTRING::from(item.text);
        let flags = match item.kind {
            MenuKind::Normal => MF_STRING,
            MenuKind::Disabled => MF_STRING | MF_GRAYED,
            MenuKind::Checked => MF_STRING | MF_CHECKED,
            MenuKind::Separator => MF_SEPARATOR,
        };
        // SAFETY: menu は作ったばかりの有効なメニュー。text は呼び出しの間生きている。
        let _ = unsafe { AppendMenuW(menu, flags, item.id as usize, &text) };
    }
    let mut pt = POINT::default();
    // SAFETY: pt はスタック上の構造体。
    let _ = unsafe { GetCursorPos(&mut pt) };
    // メニューの外をクリックしたら閉じるように、先に前面にする（TrackPopupMenu の決まり）
    // SAFETY: 自分のウィンドウ。
    let _ = unsafe { SetForegroundWindow(hwnd) };
    // SAFETY: menu と hwnd は有効。TPM_RETURNCMD で選ばれた ID を戻り値で受け取る。
    let chosen = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
    };
    // SAFETY: 決まりどおり空のメッセージを送り、メニューを片づける。
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
    (chosen.0 != 0).then_some(chosen.0 as u32)
}

/// シャットダウンを止める理由文を設定する。
pub fn block_reason_set(hwnd: HWND, text: &str) -> bool {
    let text = HSTRING::from(text);
    // SAFETY: 自分のウィンドウと NUL 終端の文字列。
    unsafe { ShutdownBlockReasonCreate(hwnd, &text) }.is_ok()
}

pub fn block_reason_clear(hwnd: HWND) {
    // SAFETY: 自分のウィンドウ。理由文がなくても害はない。
    let _ = unsafe { ShutdownBlockReasonDestroy(hwnd) };
}

/// 設定されている理由文（`--simulate` の確認用）。
pub fn block_reason_get(hwnd: HWND) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: バッファーなしで呼ぶと len に必要な文字数が入る。
    unsafe { ShutdownBlockReasonQuery(hwnd, None, &mut len) }.ok()?;
    let mut buf = vec![0u16; len as usize + 1];
    let mut cap = buf.len() as u32;
    // SAFETY: buf は cap 文字分の領域。
    unsafe { ShutdownBlockReasonQuery(hwnd, Some(PWSTR(buf.as_mut_ptr())), &mut cap) }.ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// 自分のウィンドウに WM_QUERYENDSESSION を送る（`--simulate` 用）。戻り値は素通しなら true。
pub fn send_query_end_session(hwnd: HWND, lparam: u32) -> bool {
    // SAFETY: 自分のウィンドウへの同期送信。
    let r = unsafe {
        SendMessageW(
            hwnd,
            WM_QUERYENDSESSION,
            Some(WPARAM(0)),
            Some(LPARAM(lparam as isize)),
        )
    };
    r.0 != 0
}

/// 自分のウィンドウに WM_ENDSESSION を送る（`--simulate` 用）。
pub fn send_end_session(hwnd: HWND, ending: bool) {
    // SAFETY: 同上
    unsafe {
        SendMessageW(
            hwnd,
            WM_ENDSESSION,
            Some(WPARAM(usize::from(ending))),
            Some(LPARAM(0)),
        )
    };
}

/// はい／いいえを聞く。
pub fn ask_yes_no(text: &str, caption: &str) -> bool {
    let text = HSTRING::from(text);
    let caption = HSTRING::from(caption);
    // SAFETY: 文字列は呼び出しの間生きている。親なし。
    let r = unsafe {
        MessageBoxW(
            None,
            &text,
            &caption,
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND,
        )
    };
    r == IDYES
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => {
            // 処理できなければ素通し（フェイルオープン）
            let allow =
                with_handler(|h| h.query_end_session(hwnd, lparam.0 as u32)).unwrap_or(true);
            LRESULT(isize::from(allow))
        }
        WM_ENDSESSION => {
            with_handler(|h| h.end_session(hwnd, wparam.0 != 0));
            LRESULT(0)
        }
        CALLBACK_MSG => {
            // 版 4 では lParam の下位 16 ビットがイベント
            let event = match (lparam.0 as u32) & 0xFFFF {
                NIN_SELECT | NIN_KEYSELECT => Some(TrayEvent::Select),
                NIN_BALLOONUSERCLICK => Some(TrayEvent::BalloonClick),
                WM_CONTEXTMENU => Some(TrayEvent::ContextMenu),
                _ => None,
            };
            if let Some(e) = event {
                with_handler(|h| h.tray(hwnd, e));
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            tray_remove(hwnd);
            // SAFETY: このスレッドのメッセージループを終わらせるだけ。
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        m if (APP_MSG..=APP_MSG + APP_MSG_MAX_ID).contains(&m) => {
            with_handler(|h| h.app_message(hwnd, m - APP_MSG));
            LRESULT(0)
        }
        m if m != 0 && m == TASKBAR_CREATED.with(Cell::get) => {
            with_handler(|h| h.taskbar_created(hwnd));
            LRESULT(0)
        }
        // 版の問い合わせには、処理側を通さずに答える（メニュー表示中などの入れ子でも答えられるように）
        m if m != 0 && m == QUERY_VERSION.with(Cell::get) => {
            LRESULT(VERSION_CODE.with(Cell::get) as isize)
        }
        m if m != 0 && m == ANOTHER_STARTED.with(Cell::get) => {
            with_handler(|h| h.another_started(hwnd, wparam.0 as u32));
            LRESULT(0)
        }
        // SAFETY: 受け取った引数をそのまま渡す。
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

impl WindowRef {
    /// 別スレッドからバルーン通知を出す（Shell_NotifyIcon はどのスレッドから呼んでもよい）。
    pub fn balloon(self, title: &str, body: &str, warning: bool) {
        tray_balloon(HWND(self.0 as *mut core::ffi::c_void), title, body, warning);
    }
}
