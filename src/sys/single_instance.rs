//! 名前付き mutex で、同時に 1 つだけ動くようにする。

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// 持っている間は、同じ名前で `acquire` しても `None` になる。
pub struct InstanceLock(HANDLE);

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // SAFETY: CreateMutexW が返した有効なハンドルで、閉じるのはここだけ。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// 取れなければ（すでに動いている、または作れない）`None`。
pub fn acquire(name: &str) -> Option<InstanceLock> {
    let name = HSTRING::from(name);
    // SAFETY: 名前は NUL 終端。セキュリティ属性は既定。
    let handle = unsafe { CreateMutexW(None, false, &name) }.ok()?;
    // SAFETY: 直前の API 呼び出しの結果を読むだけ。
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let lock = InstanceLock(handle);
    if already { None } else { Some(lock) }
}
