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

/// `pid` のプロセスを閉じる。`expected_path` と `expected_created` が一致しなければ別のプロセスとみなし、触らない。
/// 見えるウィンドウがあれば WM_CLOSE を送って `grace` 待ち、残っていれば強制終了する。
pub fn close_process(
    pid: u32,
    expected_path: &str,
    expected_created: Option<u64>,
    grace: Duration,
) -> CloseResult {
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
    let same_time = expected_created.is_none_or(|t| creation_time(process.0) == Some(t));
    if !same_path || !same_time {
        return CloseResult::AlreadyGone;
    }
    // SAFETY: process は SYNCHRONIZE 付きで開いたハンドル。0 ms は待たずに状態を見る。
    if unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0 {
        return CloseResult::AlreadyGone;
    }

    if post_close_to_windows(pid) > 0 {
        let ms = u32::try_from(grace.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: 同上。
        if unsafe { WaitForSingleObject(process.0, ms) } == WAIT_OBJECT_0 {
            return CloseResult::Closed;
        }
    }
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

/// `pid` の見えるトップレベルウィンドウに WM_CLOSE を送る。送った数を返す。
fn post_close_to_windows(pid: u32) -> usize {
    let mut targets: (u32, Vec<isize>) = (pid, Vec::new());
    // SAFETY: lparam は呼び出しの間だけ生きる targets を指し、コールバックはこのスレッドで同期的に呼ばれる。
    let _ = unsafe {
        EnumWindows(
            Some(collect_windows),
            LPARAM(&mut targets as *mut _ as isize),
        )
    };
    for &h in &targets.1 {
        let hwnd = HWND(h as *mut core::ffi::c_void);
        // SAFETY: 列挙で得たウィンドウに、引数なしの WM_CLOSE を送るだけ（待たない）。
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    targets.1.len()
}

extern "system" fn collect_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam は post_close_to_windows の targets を指す（EnumWindows の間だけ有効）。
    let targets = unsafe { &mut *(lparam.0 as *mut (u32, Vec<isize>)) };
    let mut owner = 0u32;
    // SAFETY: owner はスタック上の変数。hwnd は EnumWindows が渡した有効なウィンドウ。
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
    // SAFETY: 同上。
    if owner == targets.0 && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        targets.1.push(hwnd.0 as isize);
    }
    BOOL(1)
}

/// やり直す操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Restart,
    PowerOff,
}

/// シャットダウン・再起動を始める（SeShutdownPrivilege を有効にする。管理者権限は要らない）。
pub fn initiate(op: Operation) -> windows::core::Result<()> {
    enable_shutdown_privilege()?;
    let flags = match op {
        Operation::Restart => SHUTDOWN_RESTART,
        Operation::PowerOff => SHUTDOWN_POWEROFF,
    };
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    // SAFETY: ローカルの PC（None）、メッセージなし、猶予 0 秒。
    let r = unsafe { InitiateShutdownW(PCWSTR::null(), PCWSTR::null(), 0, flags, reason) };
    if r == 0 {
        Ok(())
    } else {
        Err(windows::core::Error::from_hresult(
            windows::core::HRESULT::from_components(1, 7, r & 0xFFFF),
        ))
    }
}

fn enable_shutdown_privilege() -> windows::core::Result<()> {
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
    // SAFETY: privileges は有効な構造体。前の状態は受け取らない。
    unsafe { AdjustTokenPrivileges(token.0, false, Some(&privileges), 0, None, None) }?;
    // 成功でも一部が割り当てられなかったときは ERROR_NOT_ALL_ASSIGNED
    // SAFETY: 直前の呼び出しの結果を読むだけ。
    if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
        return Err(windows::core::Error::from_hresult(
            windows::core::HRESULT::from_components(1, 7, ERROR_NOT_ALL_ASSIGNED.0),
        ));
    }
    Ok(())
}
