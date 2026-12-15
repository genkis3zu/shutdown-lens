//! Windows イベントログ API（wevtapi）でイベントを XML として読む。

use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
    EvtRender, EvtRenderEventXml,
};
use windows::core::{HRESULT, HSTRING};

/// EvtNext 1 回の待ち時間の上限（ミリ秒）。
const NEXT_TIMEOUT_MS: u32 = 10_000;
/// EvtNext 1 回で受け取る件数。
const BATCH: usize = 64;

/// 閉じ忘れないための EVT_HANDLE の入れ物。
struct Handle(EVT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Evt* が返した有効なハンドルで、閉じるのはここだけ。
        let _ = unsafe { EvtClose(self.0) };
    }
}

/// HRESULT_FROM_WIN32 と同じ変換で、エラーが `code` か確かめる。
fn is(e: &windows::core::Error, code: windows::Win32::Foundation::WIN32_ERROR) -> bool {
    const FACILITY_WIN32: u32 = 7;
    e.code() == HRESULT::from_components(1, FACILITY_WIN32, code.0 & 0xFFFF)
}

/// 読む順と件数。
#[derive(Debug, Clone, Copy)]
pub enum Order {
    OldestFirst,
    NewestFirst,
}

/// `channel`（`System` など）に XPath `query` を投げ、該当するイベントを XML で返す。
/// `max` 件に達したらそこで止める。
pub fn query_xml(
    channel: &str,
    query: &str,
    order: Order,
    max: usize,
) -> windows::core::Result<Vec<String>> {
    let channel = HSTRING::from(channel);
    let query = HSTRING::from(query);
    let flags = match order {
        Order::OldestFirst => EvtQueryChannelPath.0,
        Order::NewestFirst => EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
    };
    // SAFETY: 文字列は NUL 終端で呼び出しの間は生きている。session は None（ローカル）。
    let results = Handle(unsafe { EvtQuery(None, &channel, &query, flags) }?);

    let mut out = Vec::new();
    let mut batch = [0isize; BATCH];
    loop {
        let mut returned = 0u32;
        // SAFETY: batch は BATCH 件分の領域。returned はスタック上の変数。
        let r = unsafe { EvtNext(results.0, &mut batch, NEXT_TIMEOUT_MS, 0, &mut returned) };
        match r {
            Ok(()) => {}
            Err(e) if is(&e, ERROR_NO_MORE_ITEMS) => break,
            Err(e) => return Err(e),
        }
        // 受け取ったハンドルは、途中でエラーになっても必ず閉じる
        let handles: Vec<Handle> = batch[..(returned as usize).min(BATCH)]
            .iter()
            .map(|&h| Handle(EVT_HANDLE(h)))
            .collect();
        for h in &handles {
            if out.len() >= max {
                return Ok(out);
            }
            out.push(render_xml(&h.0)?);
        }
    }
    Ok(out)
}

fn render_xml(event: &EVT_HANDLE) -> windows::core::Result<String> {
    let mut used = 0u32;
    let mut count = 0u32;
    // まず必要な大きさ（バイト）を聞く
    // SAFETY: バッファーなし（大きさ 0）で呼ぶと used に必要量が入る。
    let r = unsafe {
        EvtRender(
            None,
            *event,
            EvtRenderEventXml.0,
            0,
            None,
            &mut used,
            &mut count,
        )
    };
    match r {
        Ok(()) => return Ok(String::new()),
        Err(e) if is(&e, ERROR_INSUFFICIENT_BUFFER) => {}
        Err(e) => return Err(e),
    }

    let mut buf = vec![0u16; (used as usize).div_ceil(2)];
    let size = u32::try_from(buf.len() * 2).unwrap_or(u32::MAX);
    // SAFETY: buf は size バイトの書き込み可能な領域。
    unsafe {
        EvtRender(
            None,
            *event,
            EvtRenderEventXml.0,
            size,
            Some(buf.as_mut_ptr().cast()),
            &mut used,
            &mut count,
        )
    }?;
    let len = (used as usize / 2).min(buf.len());
    let text = &buf[..len];
    let text = match text.iter().position(|&c| c == 0) {
        Some(nul) => &text[..nul],
        None => text,
    };
    Ok(String::from_utf16_lossy(text))
}
