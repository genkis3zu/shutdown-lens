//! プロセスの一覧と、各プロセスのパス・コマンドライン・見えるウィンドウの有無を集める（SPEC 4.4）。
//!
//! 開くときは `PROCESS_QUERY_LIMITED_INFORMATION` だけを使い、他のプロセスのメモリは読まない。

use std::collections::HashSet;

use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, UNICODE_STRING};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, PWSTR};

use crate::detect::ProcessInfo;

/// 閉じ忘れないための HANDLE の入れ物。
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: OpenProcess / CreateToolhelp32Snapshot が返した有効なハンドルで、閉じるのはここだけ。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// プロセスが属するセッション。取れなければ `None`。
pub fn session_id(pid: u32) -> Option<u32> {
    let mut id = 0u32;
    // SAFETY: id はスタック上の変数。
    unsafe { ProcessIdToSessionId(pid, &mut id) }.ok()?;
    Some(id)
}

/// すべてのプロセスを列挙する。`deep(exe 名)` が true のものだけ、開いてセッション・パス・コマンドラインを取る。
pub fn snapshot(deep: impl Fn(&str) -> bool) -> windows::core::Result<Vec<ProcessInfo>> {
    let visible = visible_window_pids();

    // SAFETY: フラグは定数、0 は「全プロセス」。
    let snap = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: entry は dwSize を設定した有効な構造体。
    unsafe { Process32FirstW(snap.0, &mut entry) }?;

    let mut out = Vec::new();
    loop {
        let exe_name = from_wide_nul(&entry.szExeFile);
        let pid = entry.th32ProcessID;
        let mut info = ProcessInfo {
            pid,
            parent_pid: entry.th32ParentProcessID,
            has_visible_window: visible.contains(&pid),
            ..Default::default()
        };
        if pid != 0 && deep(&exe_name) {
            info.session_id = session_id(pid);
            if let Some(h) = open_limited(pid) {
                info.exe_path = image_path(&h);
                info.command_line = command_line(&h);
            }
        }
        info.exe_name = exe_name;
        out.push(info);

        // SAFETY: 同上。終わりに達するとエラー（ERROR_NO_MORE_FILES）になる。
        if unsafe { Process32NextW(snap.0, &mut entry) }.is_err() {
            break;
        }
    }
    Ok(out)
}

fn from_wide_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn open_limited(pid: u32) -> Option<Owned> {
    // SAFETY: 読み取り専用の最小権限で開く。失敗は None。
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .ok()
        .map(Owned)
}

fn image_path(h: &Owned) -> Option<String> {
    let mut buf = vec![0u16; 32_768];
    let mut size = buf.len() as u32;
    // SAFETY: buf は size 文字分の書き込み可能な領域。
    unsafe {
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size)
    }
    .ok()?;
    Some(String::from_utf16_lossy(
        &buf[..(size as usize).min(buf.len())],
    ))
}

/// `NtQueryInformationProcess(ProcessCommandLineInformation)` でコマンドラインを取る。
fn command_line(h: &Owned) -> Option<String> {
    // 返ってくるのは UNICODE_STRING と、その後ろに続く文字列本体。
    // UNICODE_STRING の並びに合わせるため u64 の配列で確保する。
    let mut needed = 0u32;
    let mut buf: Vec<u64> = vec![0; 512];
    for _ in 0..2 {
        let bytes = (buf.len() * 8) as u32;
        // SAFETY: buf は bytes バイトの書き込み可能な領域。needed はスタック上の変数。
        let status = unsafe {
            NtQueryInformationProcess(
                h.0,
                ProcessCommandLineInformation,
                buf.as_mut_ptr().cast(),
                bytes,
                &mut needed,
            )
        };
        if status.is_ok() {
            return read_unicode_string(&buf);
        }
        if needed as usize <= buf.len() * 8 || needed > 1 << 20 {
            return None;
        }
        buf = vec![0; (needed as usize).div_ceil(8)];
    }
    None
}

fn read_unicode_string(buf: &[u64]) -> Option<String> {
    let base = buf.as_ptr() as usize;
    let end = base + buf.len() * 8;
    // SAFETY: buf の先頭は UNICODE_STRING として OS が書いた。大きさは足りている（u64 × 512 以上）。
    let us: UNICODE_STRING = unsafe { std::ptr::read(buf.as_ptr().cast::<UNICODE_STRING>()) };
    let start = us.Buffer.0 as usize;
    let len = us.Length as usize;
    if len == 0 {
        return Some(String::new());
    }
    // 本体が確保した領域の中を指しているときだけ読む
    if start < base || start.checked_add(len)? > end || !start.is_multiple_of(2) {
        return None;
    }
    // SAFETY: 直前で、範囲が buf の中にあり 2 バイト境界であることを確かめた。
    let units = unsafe { std::slice::from_raw_parts(start as *const u16, len / 2) };
    Some(String::from_utf16_lossy(units))
}

/// 見えるトップレベルウィンドウを持つプロセスの ID。
fn visible_window_pids() -> HashSet<u32> {
    let mut set: HashSet<u32> = HashSet::new();
    // SAFETY: lparam は呼び出しの間だけ生きる set を指し、コールバックはこのスレッドで同期的に呼ばれる。
    let _ = unsafe { EnumWindows(Some(collect_visible), LPARAM(&mut set as *mut _ as isize)) };
    set
}

extern "system" fn collect_visible(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam は visible_window_pids の set を指す（EnumWindows の間だけ有効）。
    let set = unsafe { &mut *(lparam.0 as *mut HashSet<u32>) };
    // SAFETY: EnumWindows が渡した有効なウィンドウ。
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        let mut pid = 0u32;
        // SAFETY: pid はスタック上の変数。
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != 0 {
            set.insert(pid);
        }
    }
    BOOL(1)
}
