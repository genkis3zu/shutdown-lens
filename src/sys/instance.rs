//! 常駐どうしのやりとり（SPEC 4.8）。
//!
//! 起動したときにすでに常駐が動いていたら、そのウィンドウを探して版を問い合わせ、
//! 古ければ終了を頼む（`WM_CLOSE`）。同じ版か新しければ、起動しようとしたことを知らせる。
//! 答える側は `sys::window` のウィンドウ（登録メッセージで版を返す）。

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
    SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_CLOSE,
};
use windows::core::HSTRING;

/// 版を問い合わせる登録メッセージ。答えは `instance::version_code` の数。
pub(super) const QUERY_VERSION: &str = "ShutdownLens.QueryVersion";
/// 別の ShutdownLens が起動しようとしたことを知らせる登録メッセージ（wParam は向こうの版）。
pub(super) const ANOTHER_STARTED: &str = "ShutdownLens.AnotherStarted";

/// 登録メッセージの番号（同じ名前なら、どのプロセスでも同じ番号）。失敗は 0。
pub(super) fn register(name: &str) -> u32 {
    // SAFETY: NUL 終端の文字列を登録するだけ。
    unsafe { RegisterWindowMessageW(&HSTRING::from(name)) }
}

/// 動いている常駐のウィンドウ（HWND はスレッドをまたいで渡せないので数値で持つ）。
#[derive(Debug, Clone, Copy)]
pub struct Resident(isize);

/// クラス名とタイトルが一致するトップレベルウィンドウを探す（同じデスクトップの中だけ）。
pub fn find(class_name: &str, title: &str) -> Option<Resident> {
    // SAFETY: どちらも NUL 終端の文字列。見つからなければエラーが返る。
    let hwnd = unsafe { FindWindowW(&HSTRING::from(class_name), &HSTRING::from(title)) }.ok()?;
    (!hwnd.is_invalid()).then_some(Resident(hwnd.0 as isize))
}

impl Resident {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut core::ffi::c_void)
    }

    /// 版を問い合わせる。0 は答えなかった（0.3 以前）。時間切れ・固まっている・もうないときは `None`。
    pub fn version(self, timeout: Duration) -> Option<u32> {
        let msg = register(QUERY_VERSION);
        if msg == 0 {
            return None;
        }
        let mut result = 0usize;
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: result はスタック上の変数。相手が固まっていれば ms で戻る。
        let r = unsafe {
            SendMessageTimeoutW(
                self.hwnd(),
                msg,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                ms,
                Some(&mut result),
            )
        };
        (r.0 != 0).then_some(result as u32)
    }

    /// ウィンドウを持つプロセスの ID。
    pub fn pid(self) -> Option<u32> {
        let mut pid = 0u32;
        // SAFETY: pid はスタック上の変数。
        let tid = unsafe { GetWindowThreadProcessId(self.hwnd(), Some(&mut pid)) };
        (tid != 0 && pid != 0).then_some(pid)
    }

    /// 終了を頼む（`WM_CLOSE`。0.3 以前も、これでトレイアイコンを消して終わる）。待たずに戻る。
    pub fn request_exit(self) -> bool {
        // SAFETY: どのスレッドから送ってもよい。ウィンドウがもうなければ失敗するだけ。
        unsafe { PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
    }

    /// 起動しようとしたこと（自分の版）を知らせる。動いている方がトレイ通知を出す。
    pub fn tell_another_started(self, our_version: u32) -> bool {
        let msg = register(ANOTHER_STARTED);
        if msg == 0 {
            return false;
        }
        // SAFETY: 同上
        unsafe {
            PostMessageW(
                Some(self.hwnd()),
                msg,
                WPARAM(our_version as usize),
                LPARAM(0),
            )
        }
        .is_ok()
    }
}
