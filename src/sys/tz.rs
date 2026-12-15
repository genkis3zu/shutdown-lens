//! OS のタイムゾーン設定（夏時間を含む）で UTC を現地時刻に直す。

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

use crate::time::{CivilTime, TimeZone, Timestamp};

pub struct SystemTimeZone;

impl TimeZone for SystemTimeZone {
    /// 変換に失敗したら UTC のまま返す。
    fn to_local(&self, t: Timestamp) -> CivilTime {
        let fallback = t.to_utc_civil();
        let Some(ticks) = t.to_filetime() else {
            return fallback;
        };
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        // SAFETY: どちらもスタック上の有効な構造体を指す。
        if unsafe { FileTimeToSystemTime(&ft, &mut utc) }.is_err() {
            return fallback;
        }
        // SAFETY: None は「現在のタイムゾーン」。utc / local は有効な構造体を指す。
        if unsafe { SystemTimeToTzSpecificLocalTime(None, &utc, &mut local) }.is_err() {
            return fallback;
        }
        CivilTime {
            year: i64::from(local.wYear),
            month: u32::from(local.wMonth),
            day: u32::from(local.wDay),
            hour: u32::from(local.wHour),
            minute: u32::from(local.wMinute),
            second: u32::from(local.wSecond),
        }
    }
}
