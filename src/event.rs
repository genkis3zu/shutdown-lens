//! イベントログの 1 件と、その XML（EvtRender / wevtutil / Get-WinEvent の ToXml と同じ形）の読み取り。
//!
//! OS には触らない。実機から読むときもテストのフィクスチャも、同じこの関数を通す。

use crate::time::Timestamp;

/// イベントログの 1 件。判定に使う項目だけを持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// `System` / `Application` など
    pub channel: String,
    pub provider: String,
    pub id: u32,
    pub time: Timestamp,
    pub record_id: u64,
    /// `<EventData>` の `<Data>`。名前（`Name` 属性）がないものもある。
    pub data: Vec<(Option<String>, String)>,
}

impl Event {
    /// 名前付きの `<Data>` の値。
    pub fn data(&self, name: &str) -> Option<&str> {
        self.data
            .iter()
            .find(|(n, _)| n.as_deref() == Some(name))
            .map(|(_, v)| v.as_str())
    }

    /// `i` 番目の `<Data>` の値（名前の有無は問わない）。
    pub fn data_at(&self, i: usize) -> Option<&str> {
        self.data.get(i).map(|(_, v)| v.as_str())
    }

    pub fn is(&self, provider: &str, id: u32) -> bool {
        self.id == id && self.provider.eq_ignore_ascii_case(provider)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("XML として読めない: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("<{0}> がない")]
    Missing(&'static str),
    #[error("<{field}> の値が不正: {value}")]
    BadValue { field: &'static str, value: String },
}

/// `<Event>` 1 件の XML を読む。
pub fn parse_event(xml: &str) -> Result<Event, ParseError> {
    let doc = roxmltree::Document::parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "Event" {
        return Err(ParseError::Missing("Event"));
    }
    event_from_node(root)
}

/// `<Event>` が並んだ XML を読む。全体を `<Events>` で包んだものでも、包んでいないものでもよい。
pub fn parse_events(xml: &str) -> Result<Vec<Event>, ParseError> {
    let trimmed = xml.trim_start_matches('\u{feff}').trim();
    let wrapped;
    let text = if trimmed.starts_with("<Events") {
        trimmed
    } else {
        wrapped = format!("<Events>{trimmed}</Events>");
        &wrapped
    };
    let doc = roxmltree::Document::parse(text)?;
    doc.root_element()
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Event")
        .map(event_from_node)
        .collect()
}

fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

fn event_from_node(event: roxmltree::Node<'_, '_>) -> Result<Event, ParseError> {
    let system = child(event, "System").ok_or(ParseError::Missing("System"))?;

    let provider = child(system, "Provider")
        .and_then(|p| p.attribute("Name"))
        .ok_or(ParseError::Missing("Provider"))?
        .to_string();

    let id_text = child(system, "EventID")
        .and_then(|n| n.text())
        .ok_or(ParseError::Missing("EventID"))?;
    let id = id_text.trim().parse().map_err(|_| ParseError::BadValue {
        field: "EventID",
        value: id_text.to_string(),
    })?;

    let time_text = child(system, "TimeCreated")
        .and_then(|n| n.attribute("SystemTime"))
        .ok_or(ParseError::Missing("TimeCreated"))?;
    let time = Timestamp::parse_iso8601(time_text).ok_or_else(|| ParseError::BadValue {
        field: "TimeCreated",
        value: time_text.to_string(),
    })?;

    let record_id = child(system, "EventRecordID")
        .and_then(|n| n.text())
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);

    let channel = child(system, "Channel")
        .and_then(|n| n.text())
        .unwrap_or_default()
        .to_string();

    let data = child(event, "EventData")
        .map(|ed| {
            ed.children()
                .filter(|n| n.is_element() && n.tag_name().name() == "Data")
                .map(|d| {
                    let name = d.attribute("Name").map(str::to_string);
                    let value = d.text().unwrap_or_default().to_string();
                    (name, value)
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Event {
        channel,
        provider,
        id,
        time,
        record_id,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINSRVEXT_100: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='winsrvext' Guid='{2b9537f0-4a90-557b-1313-d0ce2827a94a}'/><EventID>100</EventID><Version>0</Version><Level>3</Level><TimeCreated SystemTime='2026-12-15T04:19:55.6543524Z'/><EventRecordID>262469</EventRecordID><Channel>System</Channel><Computer>TEST-PC</Computer></System><EventData><Data Name='ProcessImageFileNameWin32'>C:\\Users\\testuser\\AppData\\Local\\uv\\cache\\archive-v0\\x\\Scripts\\python.exe</Data><Data Name='ShutdownDuration'>5000</Data></EventData></Event>";

    #[test]
    fn reads_named_data() {
        let e = parse_event(WINSRVEXT_100).unwrap();
        assert!(e.is("winsrvext", 100));
        assert_eq!(e.channel, "System");
        assert_eq!(e.record_id, 262_469);
        assert_eq!(e.data("ShutdownDuration"), Some("5000"));
        assert!(
            e.data("ProcessImageFileNameWin32")
                .unwrap()
                .ends_with("python.exe")
        );
        assert_eq!(e.data("Missing"), None);
    }

    #[test]
    fn reads_unnamed_data_and_qualifiers() {
        let xml = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='EventLog'/><EventID Qualifiers='32768'>6008</EventID><TimeCreated SystemTime='2026-12-15T04:31:17.3072484Z'/><Channel>System</Channel></System><EventData><Data>12:57:04</Data><Data></Data><Binary>EA07</Binary></EventData></Event>";
        let e = parse_event(xml).unwrap();
        assert_eq!(e.id, 6008);
        assert_eq!(e.data_at(0), Some("12:57:04"));
        assert_eq!(e.data_at(1), Some(""));
        assert_eq!(e.data_at(2), None);
        assert_eq!(e.record_id, 0);
    }

    #[test]
    fn reads_sequence_with_or_without_wrapper() {
        let two = format!("{WINSRVEXT_100}\n{WINSRVEXT_100}");
        assert_eq!(parse_events(&two).unwrap().len(), 2);
        let wrapped = format!("\u{feff}<Events>\n{two}\n</Events>\n");
        assert_eq!(parse_events(&wrapped).unwrap().len(), 2);
        assert_eq!(parse_events("").unwrap().len(), 0);
    }

    #[test]
    fn reports_broken_input() {
        assert!(matches!(parse_event("<Event>"), Err(ParseError::Xml(_))));
        assert!(matches!(
            parse_event("<Event><System/></Event>"),
            Err(ParseError::Missing("Provider"))
        ));
        let bad_id = WINSRVEXT_100.replace("<EventID>100<", "<EventID>x<");
        assert!(matches!(
            parse_event(&bad_id),
            Err(ParseError::BadValue {
                field: "EventID",
                ..
            })
        ));
        let bad_time = WINSRVEXT_100.replace("2026-12-15T04", "2026-12-15X04");
        assert!(matches!(
            parse_event(&bad_time),
            Err(ParseError::BadValue {
                field: "TimeCreated",
                ..
            })
        ));
    }
}
