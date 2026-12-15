//! System / Application ログから、判定に使うイベントを読む。
//!
//! クエリ文字列を作る部分は純粋関数、読む部分は `sys::evt` を呼ぶ。

use tracing::warn;

use crate::event::{Event, parse_event};
use crate::report::source::{APP_HANG, APPLICATION_IDS, SYSTEM_IDS};
use crate::sys;

/// 何日前まで読むか。前回の起動（6005）が入る長さにする。
pub const DEFAULT_DAYS: u32 = 30;

fn id_filter(ids: &[u32]) -> String {
    ids.iter()
        .map(|id| format!("EventID={id}"))
        .collect::<Vec<_>>()
        .join(" or ")
}

fn time_filter(days: u32) -> String {
    let ms = u64::from(days) * 86_400_000;
    format!("TimeCreated[timediff(@SystemTime) <= {ms}]")
}

/// System ログ用の XPath。発行元はここでは絞らず、判定側で確かめる。
pub fn system_query(days: u32) -> String {
    format!(
        "*[System[({}) and {}]]",
        id_filter(SYSTEM_IDS),
        time_filter(days)
    )
}

/// Application ログ用の XPath。
pub fn application_query(days: u32) -> String {
    format!(
        "*[System[Provider[@Name='{APP_HANG}'] and ({}) and {}]]",
        id_filter(APPLICATION_IDS),
        time_filter(days)
    )
}

#[derive(Debug, thiserror::Error)]
#[error("System ログを読めない: {0}")]
pub struct ReadError(#[from] windows::core::Error);

/// 直近 `days` 日のイベントを読む。System が読めなければエラー、Application は読めなくても続ける。
/// 読めなかった 1 件は飛ばす。
pub fn read_recent(days: u32) -> Result<Vec<Event>, ReadError> {
    let mut events = Vec::new();
    collect(
        &mut events,
        sys::evt::query_xml("System", &system_query(days))?,
    );
    match sys::evt::query_xml("Application", &application_query(days)) {
        Ok(xmls) => collect(&mut events, xmls),
        Err(e) => warn!("Application ログを読めない: {e}"),
    }
    Ok(events)
}

fn collect(out: &mut Vec<Event>, xmls: Vec<String>) {
    for xml in xmls {
        match parse_event(&xml) {
            Ok(e) => out.push(e),
            Err(e) => warn!("イベントを読めない: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries() {
        let q = system_query(30);
        assert!(
            q.starts_with("*[System[(EventID=41 or EventID=1074 or "),
            "{q}"
        );
        assert!(
            q.ends_with("and TimeCreated[timediff(@SystemTime) <= 2592000000]]]"),
            "{q}"
        );
        assert_eq!(
            application_query(1),
            "*[System[Provider[@Name='Application Hang'] and (EventID=1002) and TimeCreated[timediff(@SystemTime) <= 86400000]]]"
        );
    }
}
