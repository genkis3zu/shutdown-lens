//! 閉じてから続行：プロセスを閉じる、シャットダウン・再起動をやり直す（SPEC 4.7）。
//!
//! 閉じる前に、PID が別のプロセスに使い回されていないかを、exe のパスと起動時刻で確かめる。

use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_NOT_ALL_ASSIGNED, FILETIME, GetLastError, HANDLE, HWND, LPARAM, LUID,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Shutdown::{
    InitiateShutdownW, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
    SHTDN_REASON_MINOR_OTHER, SHUTDOWN_POWEROFF, SHUTDOWN_RESTART,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

/// 閉じた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseResult {
    Closed,
    /// もう終わっていた（または PID が別のプロセスに使われていた）
    AlreadyGone,
    Failed(String),
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: OpenProcess / OpenProcessToken が返した有効なハンドルで、閉じるのはここだけ。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// プロセスの起動時刻（FILETIME の値）。取れなければ `None`。
pub fn creation_time(process: HANDLE) -> Option<u64> {
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: process は有効なハンドル。4 つともスタック上の構造体。
    unsafe { GetProcessTimes(process, &mut c, &mut e, &mut k, &mut u) }.ok()?;
    let FILETIME {
        dwLowDateTime: lo,
        dwHighDateTime: hi,
    } = c;
    Some((u64::from(hi) << 32) | u64::from(lo))
}

fn image_path(process: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 32_768];
    let mut size = buf.len() as u32;
    // SAFETY: buf は size 文字分の書き込み可能な領域。
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(
        &buf[..(size as usize).min(buf.len())],
    ))
}

/// `pid` のプロセスの起動時刻（FILETIME の値）。開けなければ `None`。
pub fn process_creation_time(pid: u32) -> Option<u64> {
    // SAFETY: 読み取り専用の最小権限で開く。
    let process =
        Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    creation_time(process.0)
}

/// `pid` のプロセスを閉じる。`expected_path` と `expected_created` の両方が一致しなければ、
/// 別のプロセス（PID の使い回し）とみなして触らない。起動時刻が分からなければ確かめられないので閉じない。
/// 見えるウィンドウがあれば WM_CLOSE を送って `grace` 待ち、残っていれば強制終了する。
pub fn close_process(
    pid: u32,
    expected_path: &str,
    expected_created: Option<u64>,
    grace: Duration,
) -> CloseResult {
    let Some(expected_created) = expected_created else {
        return CloseResult::Failed("起動時刻が分からず、同じプロセスか確かめられない".into());
    };
    let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    // SAFETY: 必要な権限だけで開く。失敗は下で扱う。
    let process = match unsafe { OpenProcess(access, false, pid) } {
        Ok(h) => Owned(h),
        Err(e) => {
            // 終わったプロセスは開けない（ERROR_INVALID_PARAMETER）
            return if e.code().0 as u32 == 0x8007_0057 {
                CloseResult::AlreadyGone
            } else {
                CloseResult::Failed(e.message())
            };
        }
    };
    let same_path = image_path(process.0).is_some_and(|p| p.eq_ignore_ascii_case(expected_path));
    let same_time = creation_time(process.0) == Some(expected_created);
    if !same_path || !same_time {
        return CloseResult::AlreadyGone;
    }
    // SAFETY: process は SYNCHRONIZE 付きで開いたハンドル。0 ms は待たずに状態を見る。
    if unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0 {
        return CloseResult::AlreadyGone;
    }

    // 見えるウィンドウがあれば、送れたかどうかにかかわらず猶予を待つ（予告した猶予を飛ばさない）
    if post_close_to_windows(pid) > 0 {
        let ms = u32::try_from(grace.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: 同上。
        if unsafe { WaitForSingleObject(process.0, ms) } == WAIT_OBJECT_0 {
            return CloseResult::Closed;
        }
    }
    // 確かめた同じハンドルで終了させる（PID で開き直さない）
    // SAFETY: PROCESS_TERMINATE 付きで開いた、確かめ済みのプロセス。
    if let Err(e) = unsafe { TerminateProcess(process.0, 1) } {
        return CloseResult::Failed(e.message());
    }
    // SAFETY: 同上。終わるのを最大 5 秒待つ。
    if unsafe { WaitForSingleObject(process.0, 5_000) } == WAIT_OBJECT_0 {
        CloseResult::Closed
    } else {
        CloseResult::Failed("終了を待ちきれなかった".into())
    }
}

/// `pid` の見えるトップレベルウィンドウに WM_CLOSE を送る。見つけたウィンドウの数を返す（送れなかったものも数える）。
/// ウィンドウのハンドルは取っておかず、持ち主を確かめたその場で送る（ハンドルの使い回しの間を狭くする）。
fn post_close_to_windows(pid: u32) -> usize {
    let mut target: (u32, usize) = (pid, 0);
    // SAFETY: lparam は呼び出しの間だけ生きる target を指し、コールバックはこのスレッドで同期的に呼ばれる。
    let _ = unsafe { EnumWindows(Some(close_if_owned), LPARAM(&mut target as *mut _ as isize)) };
    target.1
}

extern "system" fn close_if_owned(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam は post_close_to_windows の target を指す（EnumWindows の間だけ有効）。
    let target = unsafe { &mut *(lparam.0 as *mut (u32, usize)) };
    let mut owner = 0u32;
    // SAFETY: owner はスタック上の変数。hwnd は EnumWindows が渡した有効なウィンドウ。
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
    // SAFETY: 同上。持ち主と表示を確かめた直後に、引数なしの WM_CLOSE を送るだけ（待たない）。
    if owner == target.0 && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        target.1 += 1;
        // SAFETY: 同上。
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    BOOL(1)
}

/// やり直す操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Restart,
    PowerOff,
}

/// シャットダウン・再起動を始める（SeShutdownPrivilege を一時的に有効にする。管理者権限は要らない）。
pub fn initiate(op: Operation) -> windows::core::Result<()> {
    let privilege = ShutdownPrivilege::enable()?;
    let flags = match op {
        Operation::Restart => SHUTDOWN_RESTART,
        Operation::PowerOff => SHUTDOWN_POWEROFF,
    };
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    // SAFETY: ローカルの PC（None）、メッセージなし、猶予 0 秒。
    let r = unsafe { InitiateShutdownW(PCWSTR::null(), PCWSTR::null(), 0, flags, reason) };
    // 特権は呼び出しが終わったら元に戻す（成功でも失敗でも）
    drop(privilege);
    if r == 0 {
        Ok(())
    } else {
        Err(windows::core::Error::from_hresult(
            windows::core::HRESULT::from_components(1, 7, r & 0xFFFF),
        ))
    }
}

/// 有効にした SeShutdownPrivilege。捨てるときに元の状態に戻す。
struct ShutdownPrivilege {
    token: Owned,
    previous: TOKEN_PRIVILEGES,
}

impl ShutdownPrivilege {
    fn enable() -> windows::core::Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: 自分のプロセスの疑似ハンドル。token はスタック上の変数。
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        }?;
        let token = Owned(token);
        let mut luid = LUID::default();
        // SAFETY: 定数の特権名。luid はスタック上の変数。
        unsafe { LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid) }?;
        let privileges = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut len = 0u32;
        // SAFETY: privileges は有効な構造体。previous は 1 件分の TOKEN_PRIVILEGES で、その大きさを渡す。
        unsafe {
            AdjustTokenPrivileges(
                token.0,
                false,
                Some(&privileges),
                size_of::<TOKEN_PRIVILEGES>() as u32,
                Some(&mut previous),
                Some(&mut len),
            )
        }?;
        // 成功でも一部が割り当てられなかったときは ERROR_NOT_ALL_ASSIGNED
        // SAFETY: 直前の呼び出しの結果を読むだけ。
        if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
            return Err(windows::core::Error::from_hresult(
                windows::core::HRESULT::from_components(1, 7, ERROR_NOT_ALL_ASSIGNED.0),
            ));
        }
        Ok(Self { token, previous })
    }
}

impl Drop for ShutdownPrivilege {
    fn drop(&mut self) {
        // 変わったもの（previous に入ったもの）だけを元に戻す。PrivilegeCount が 0 なら元から有効だった
        if self.previous.PrivilegeCount > 0 {
            // SAFETY: previous は AdjustTokenPrivileges が書いた有効な構造体。
            if let Err(e) = unsafe {
                AdjustTokenPrivileges(self.token.0, false, Some(&self.previous), 0, None, None)
            } {
                tracing::warn!("SeShutdownPrivilege を元に戻せない: {e}");
            }
        }
    }
}
