//! プロセスの一覧と、各プロセスのパス・コマンドライン・見えるウィンドウの有無を集める（SPEC 4.4）。
//!
//! 開くときは `PROCESS_QUERY_LIMITED_INFORMATION`（とトークンの `TOKEN_QUERY`）だけを使い、
//! 他のプロセスのメモリは読まない。パスとコマンドラインを読むのは、自分と同じセッションで、
//! 自分と同じユーザーのプロセスだけ。

use std::collections::HashSet;

use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, HANDLE, HWND, LPARAM, UNICODE_STRING,
};
use windows::Win32::Security::{
    GetLengthSid, GetTokenInformation, IsValidSid, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, PWSTR};

use super::is_win32_error;
use crate::detect::ProcessInfo;

/// 閉じ忘れないための HANDLE の入れ物。
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: OpenProcess / OpenProcessToken / CreateToolhelp32Snapshot が返した有効なハンドルで、
        // 閉じるのはここだけ。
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

/// すべてのプロセスを列挙する。
/// `deep(exe 名)` が true で、`session` のセッションにあり、自分と同じユーザーのものだけ、
/// 開いてパスとコマンドラインを取る（それ以外は `exe_path` が `None` のまま）。
/// 列挙の途中でエラーになったら、途中までの結果は使わずにエラーを返す。
pub fn snapshot(
    deep: impl Fn(&str) -> bool,
    session: u32,
) -> windows::core::Result<Vec<ProcessInfo>> {
    let visible = visible_window_pids()?;
    // SAFETY: GetCurrentProcess は閉じなくてよい疑似ハンドルを返す。
    let own_sid = token_user_sid(unsafe { GetCurrentProcess() })
        .ok_or_else(windows::core::Error::from_thread)?;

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
            if info.session_id == Some(session)
                && let Some(h) = open_limited(pid)
                && token_user_sid(h.0).as_deref() == Some(own_sid.as_slice())
            {
                info.exe_path = image_path(&h);
                info.command_line = command_line(&h);
                info.created = super::power::creation_time(h.0);
            }
        }
        info.exe_name = exe_name;
        out.push(info);

        // SAFETY: 同上。
        match unsafe { Process32NextW(snap.0, &mut entry) } {
            Ok(()) => {}
            Err(e) if is_win32_error(&e, ERROR_NO_MORE_FILES) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// プロセスのトークンのユーザー SID（バイト列）。取れなければ `None`。
fn token_user_sid(process: HANDLE) -> Option<Vec<u8>> {
    let mut token = HANDLE::default();
    // SAFETY: process は有効なプロセスハンドル。token はスタック上の変数。
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Owned(token);

    let mut len = 0u32;
    // SAFETY: バッファーなしで呼ぶと len に必要な大きさが入る（戻り値はエラーになる）。
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &mut len) };
    if len < size_of::<TOKEN_USER>() as u32 || len > 4096 {
        return None;
    }
    // TOKEN_USER の並びに合わせるため u64 の配列で確保する
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    let cap = (buf.len() * 8) as u32;
    // SAFETY: buf は cap バイトの書き込み可能な領域。
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            cap,
            &mut len,
        )
    }
    .ok()?;
    // SAFETY: buf の先頭は OS が書いた TOKEN_USER で、大きさは確かめてある。
    let user: TOKEN_USER = unsafe { std::ptr::read(buf.as_ptr().cast::<TOKEN_USER>()) };
    let sid = user.User.Sid;
    // SAFETY: sid は OS が buf の中に書いた SID を指す。
    if !unsafe { IsValidSid(sid) }.as_bool() {
        return None;
    }
    // SAFETY: 直前で有効な SID であることを確かめた。
    let n = unsafe { GetLengthSid(sid) } as usize;
    let (start, base) = (sid.0 as usize, buf.as_ptr() as usize);
    if start < base || start.checked_add(n)? > base + buf.len() * 8 {
        return None;
    }
    // SAFETY: 直前で、範囲が buf の中にあることを確かめた。
    let bytes = unsafe { std::slice::from_raw_parts(start as *const u8, n) };
    Some(bytes.to_vec())
}

fn from_wide_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// プロセスの exe のパス（「状態と設定」で、動いている常駐の場所を出すため）。
pub fn exe_path(pid: u32) -> Option<String> {
    image_path(&open_limited(pid)?)
}

/// 自分と同じセッションで、自分と同じユーザーのプロセスか（入れ替えで終了を頼む相手の確認。SPEC 4.8）。
pub fn same_user_and_session(pid: u32) -> bool {
    let Some(own_session) = session_id(std::process::id()) else {
        return false;
    };
    if session_id(pid) != Some(own_session) {
        return false;
    }
    // SAFETY: GetCurrentProcess は閉じなくてよい疑似ハンドルを返す。
    let Some(own) = token_user_sid(unsafe { GetCurrentProcess() }) else {
        return false;
    };
    open_limited(pid)
        .and_then(|h| token_user_sid(h.0))
        .is_some_and(|sid| sid == own)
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
/// 列挙に失敗したらエラー（空の集合を返すと、ウィンドウのあるプロセスまで「ウィンドウなし」になる）。
fn visible_window_pids() -> windows::core::Result<HashSet<u32>> {
    let mut set: HashSet<u32> = HashSet::new();
    // SAFETY: lparam は呼び出しの間だけ生きる set を指し、コールバックはこのスレッドで同期的に呼ばれる。
    unsafe { EnumWindows(Some(collect_visible), LPARAM(&mut set as *mut _ as isize)) }?;
    Ok(set)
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
