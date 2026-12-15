//! 時刻。内部では UTC の Unix ミリ秒で持ち、表示のときだけ現地時刻に直す。
//!
//! 依存を増やさないため、暦の計算は自前で持つ（Howard Hinnant の days_from_civil）。

use std::fmt;

/// UTC の時刻（Unix 紀元からのミリ秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

/// FILETIME（1601-01-01 からの 100ns 単位）と Unix 紀元の差（ミリ秒）。
const FILETIME_UNIX_DIFF_MS: i64 = 11_644_473_600_000;

impl Timestamp {
    pub const fn from_unix_millis(ms: i64) -> Self {
        Self(ms)
    }

    pub const fn unix_millis(self) -> i64 {
        self.0
    }

    /// 今の時刻（OS の時計）。
    pub fn now() -> Self {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Self(ms)
    }

    /// FILETIME の値から作る。0 は「記録なし」として `None`。
    pub fn from_filetime(ticks: u64) -> Option<Self> {
        if ticks == 0 {
            return None;
        }
        let ms = i64::try_from(ticks / 10_000).ok()?;
        Some(Self(ms - FILETIME_UNIX_DIFF_MS))
    }

    /// FILETIME（100ns 単位）に直す。1601 年より前は `None`。
    pub fn to_filetime(self) -> Option<u64> {
        let ms = self.0.checked_add(FILETIME_UNIX_DIFF_MS)?;
        u64::try_from(ms).ok()?.checked_mul(10_000)
    }

    /// イベントログの `SystemTime` 属性（`2026-12-15T04:19:51.8130465Z`）を読む。
    /// 末尾の `Z` 必須。小数部は何桁でもよく、ミリ秒より細かい桁は切り捨てる。
    pub fn parse_iso8601(s: &str) -> Option<Self> {
        let s = s.strip_suffix('Z')?;
        let (date, time) = s.split_once('T')?;

        let mut d = date.split('-');
        let year: i64 = d.next()?.parse().ok()?;
        let month: u32 = d.next()?.parse().ok()?;
        let day: u32 = d.next()?.parse().ok()?;
        if d.next().is_some() {
            return None;
        }

        let (hms, frac) = match time.split_once('.') {
            Some((hms, frac)) => (hms, Some(frac)),
            None => (time, None),
        };
        let mut t = hms.split(':');
        let hour: i64 = t.next()?.parse().ok()?;
        let minute: i64 = t.next()?.parse().ok()?;
        let second: i64 = t.next()?.parse().ok()?;
        if t.next().is_some() {
            return None;
        }

        let millis = match frac {
            Some(f) if !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => {
                let mut digits = f.bytes().take(3).map(|b| i64::from(b - b'0'));
                let mut ms = 0;
                for _ in 0..3 {
                    ms = ms * 10 + digits.next().unwrap_or(0);
                }
                ms
            }
            Some(_) => return None,
            None => 0,
        };

        if !(1..=12).contains(&month)
            || day < 1
            || day > days_in_month(year, month)
            || !(0..24).contains(&hour)
            || !(0..60).contains(&minute)
            || !(0..61).contains(&second)
        {
            return None;
        }

        let days = days_from_civil(year, month, day);
        let secs = days * 86_400 + hour * 3_600 + minute * 60 + second;
        Some(Self(secs * 1_000 + millis))
    }

    /// `earlier` からの経過秒（切り捨て）。
    pub fn secs_since(self, earlier: Timestamp) -> i64 {
        (self.0 - earlier.0).div_euclid(1_000)
    }

    /// UTC の暦に直す。
    pub fn to_utc_civil(self) -> CivilTime {
        let days = self.0.div_euclid(86_400_000);
        let ms_of_day = self.0.rem_euclid(86_400_000);
        let (year, month, day) = civil_from_days(days);
        let secs = ms_of_day / 1_000;
        CivilTime {
            year,
            month,
            day,
            hour: (secs / 3_600) as u32,
            minute: (secs / 60 % 60) as u32,
            second: (secs % 60) as u32,
        }
    }
}

/// 暦の日時（タイムゾーンは持たない）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivilTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl CivilTime {
    /// `20261215-131951`（ファイル名用）
    pub fn file_stamp(&self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-12-15`
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `13:19:51`
    pub fn hms(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}

impl fmt::Display for CivilTime {
    /// `2026-12-15 13:19:51`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// UTC → 現地時刻の変換。本番は OS のタイムゾーン設定（`sys::tz`）、テストは固定の時差を使う。
pub trait TimeZone {
    fn to_local(&self, t: Timestamp) -> CivilTime;
}

/// 固定の時差（分）。夏時間は扱わない。
#[derive(Debug, Clone, Copy)]
pub struct FixedOffset(pub i64);

impl TimeZone for FixedOffset {
    fn to_local(&self, t: Timestamp) -> CivilTime {
        Timestamp::from_unix_millis(t.unix_millis() + self.0 * 60_000).to_utc_civil()
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// 1970-01-01 からの日数。
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `days_from_civil` の逆。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_event_log_time() {
        let t = Timestamp::parse_iso8601("2026-12-15T04:19:51.8130465Z").unwrap();
        let c = t.to_utc_civil();
        assert_eq!(c.to_string(), "2026-12-15 04:19:51");
        assert_eq!(t.unix_millis() % 1_000, 813);
    }

    #[test]
    fn parses_without_fraction() {
        let t = Timestamp::parse_iso8601("1970-01-01T00:00:01Z").unwrap();
        assert_eq!(t.unix_millis(), 1_000);
    }

    #[test]
    fn rejects_malformed() {
        for s in [
            "",
            "2026-12-15T04:19:51",      // Z がない
            "2026-12-15 04:19:51Z",     // T がない
            "2026-13-01T00:00:00Z",     // 13 月
            "2026-02-29T00:00:00Z",     // 閏年でない
            "2026-12-15T24:00:00Z",     // 24 時
            "2026-12-15T04:19:51.Z",    // 小数部が空
            "2026-12-15T04:19:51.8a1Z", // 小数部に数字以外
            "2026-12-15-01T04:19:51Z",  // 日付の要素が多い
            "2026-12-15T04:19:51:00Z",  // 時刻の要素が多い
        ] {
            assert_eq!(Timestamp::parse_iso8601(s), None, "{s}");
        }
    }

    #[test]
    fn civil_round_trip_across_eras() {
        for days in [-800_000, -1, 0, 1, 11_016, 20_437, 2_000_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days, "{y}-{m}-{d}");
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
    }

    #[test]
    fn filetime_power_button_timestamp() {
        // 2026-12-15 の Kernel-Power 41 にあった PowerButtonTimestamp
        let t = Timestamp::from_filetime(134_417_826_334_541_006).unwrap();
        assert_eq!(t.to_utc_civil().to_string(), "2026-12-15 04:30:33");
        assert_eq!(Timestamp::from_filetime(0), None);
        let back = t.to_filetime().unwrap();
        assert_eq!(back, 134_417_826_334_540_000);
    }

    #[test]
    fn fixed_offset_to_local() {
        let t = Timestamp::parse_iso8601("2026-12-15T16:00:00Z").unwrap();
        let jst = FixedOffset(9 * 60).to_local(t);
        assert_eq!(jst.to_string(), "2026-12-16 01:00:00");
        assert_eq!(jst.file_stamp(), "20261216-010000");
        assert_eq!(jst.hms(), "01:00:00");
    }

    #[test]
    fn secs_since_truncates() {
        let a = Timestamp::from_unix_millis(1_000);
        let b = Timestamp::from_unix_millis(207_900);
        assert_eq!(b.secs_since(a), 206);
    }
}
