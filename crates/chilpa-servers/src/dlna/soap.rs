//! What goes to a media server's ContentDirectory, and how what comes
//! back is read as text.

use super::*;
use std::borrow::Cow;

/// Sends one action to the ContentDirectory and returns the answer's text.
pub(super) fn call(net: &dyn Net, control: &str, action: &str, args: &str) -> Result<String, Failure> {
    call_within(net, control, action, args, None)
}

/// `call`, waiting at most `timeout` for the answer when one is given.
pub(super) fn call_within(
    net: &dyn Net,
    control: &str,
    action: &str,
    args: &str,
    timeout: Option<Duration>,
) -> Result<String, Failure> {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{SERVICE}\">{args}\
         </u:{action}></s:Body></s:Envelope>"
    );
    let headers = vec![("SOAPAction".to_string(), format!("\"{SERVICE}#{action}\""))];
    let kind = "text/xml; charset=\"utf-8\"".to_string();
    let mut request = Request::post(control.to_string(), headers, Some((kind, body.into_bytes())));
    if let Some(timeout) = timeout {
        request.timeout = timeout;
    }
    let reply = net.send(&request).map_err(Failure::Unreachable)?;
    match reply.status {
        200..=299 => {
            let (text, mended) = text_of(reply.body);
            if mended.bytes > 0 || mended.left > 0 {
                eprintln!(
                    "chilpa-servers: media server {action} answer: {} bytes that are not UTF-8 read as Windows-1252, {} characters XML does not allow left out",
                    mended.bytes, mended.left
                );
            }
            Ok(text)
        }
        300..=399 => Err(Failure::moved(
            reply
                .headers
                .get("location")
                .map(String::as_str)
                .unwrap_or(""),
        )),
        401 | 403 => Err(Failure::Unexpected(chilpa_i18n::t(
            "the media server does not let this computer in; allow it in its own settings",
        ))),
        500 => Err(fault(&reply.body)),
        status => Err(not_a_media_server_status(status)),
    }
}

/// A SOAP fault, by the code UPnP gave it.
fn fault(body: &[u8]) -> Failure {
    let text = String::from_utf8_lossy(body);
    let mut code = String::new();
    if let Some(doc) = parse(&text) {
        if let Some(found) = doc
            .descendants()
            .find(|n| n.has_tag_name("errorCode"))
            .and_then(|n| n.text())
        {
            code = found.trim().to_string();
        }
    }
    if code.is_empty() || code.len() > 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return not_a_media_server_status(500);
    }
    Failure::Unexpected(chilpa_i18n::t_args(
        "the media server refused the request (UPnP error {})",
        &[&code],
    ))
}

/// What a `Browse` or a `Search` answered.
pub(super) struct Answer {
    /// The DIDL-Lite document, as text.
    pub(super) result: String,
    pub(super) returned: u64,
    /// What the container counts. Zero when it does not say.
    pub(super) total: u64,
}

pub(super) fn answer(text: &str) -> Result<Answer, Failure> {
    let doc = parse(text).ok_or_else(not_a_listing)?;
    let value = |name: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
    };
    let result = doc
        .descendants()
        .find(|n| n.has_tag_name("Result"))
        .ok_or_else(not_a_listing)?;
    let result = result.text().unwrap_or("").to_string();
    let returned = value("NumberReturned")
        .and_then(|n| n.parse().ok())
        .ok_or_else(not_a_listing)?;
    let total = value("TotalMatches")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    Ok(Answer {
        result,
        returned,
        total,
    })
}

pub(super) fn browse(id: &str, start: u64, count: u64) -> String {
    format!(
        "<ObjectID>{}</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>*</Filter>\
         <StartingIndex>{start}</StartingIndex><RequestedCount>{count}</RequestedCount><SortCriteria></SortCriteria>",
        escape(id)
    )
}

/// One object itself, not what it holds.
pub(super) fn metadata(id: &str) -> String {
    format!(
        "<ObjectID>{}</ObjectID><BrowseFlag>BrowseMetadata</BrowseFlag><Filter>*</Filter>\
         <StartingIndex>0</StartingIndex><RequestedCount>0</RequestedCount><SortCriteria></SortCriteria>",
        escape(id)
    )
}

pub(super) fn search(id: &str, start: u64, count: u64) -> String {
    format!(
        "<ContainerID>{}</ContainerID><SearchCriteria>{}</SearchCriteria><Filter>*</Filter>\
         <StartingIndex>{start}</StartingIndex><RequestedCount>{count}</RequestedCount><SortCriteria></SortCriteria>",
        escape(id),
        escape(AUDIO)
    )
}

pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// What `text_of` had to change in an answer to read it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Mended {
    /// Bytes that were not UTF-8, read as Windows-1252.
    pub(super) bytes: usize,
    /// Characters XML does not allow, and references to them, left out.
    pub(super) left: usize,
}

/// An answer's bytes as text an XML reader takes. Some servers pass a
/// library's tags on as they were written: in an 8-bit encoding inside a
/// UTF-8 answer, and with control characters XML does not allow. Each byte
/// that is not UTF-8 is read as Windows-1252, the encoding such tags are
/// most often in, and what XML does not allow is left out: one odd tag
/// costs its odd characters, not the page.
pub(super) fn text_of(body: Vec<u8>) -> (String, Mended) {
    let mut mended = Mended::default();
    let text = match String::from_utf8(body) {
        Ok(text) => text,
        Err(error) => {
            let body = error.into_bytes();
            let mut text = String::with_capacity(body.len() + body.len() / 8);
            let mut rest = body.as_slice();
            loop {
                match std::str::from_utf8(rest) {
                    Ok(tail) => {
                        text.push_str(tail);
                        break;
                    }
                    Err(error) => {
                        let (good, bad) = rest.split_at(error.valid_up_to());
                        text.push_str(std::str::from_utf8(good).unwrap_or_default());
                        let odd = error.error_len().unwrap_or(bad.len());
                        text.extend(bad[..odd].iter().map(|byte| windows_1252(*byte)));
                        mended.bytes += odd;
                        rest = &bad[odd..];
                    }
                }
            }
            text
        }
    };
    match allowed_only(&text) {
        (Cow::Borrowed(_), _) => (text, mended),
        (Cow::Owned(kept), left) => {
            mended.left = left;
            (kept, mended)
        }
    }
}

/// A byte above ASCII, as Windows-1252 reads it. The five it leaves
/// undefined are the replacement character.
fn windows_1252(byte: u8) -> char {
    const LOW: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
        '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
        '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    match byte {
        0x80..=0x9F => LOW[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// Whether XML 1.0 allows `c` in a document.
fn allowed(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// `text` without what XML does not allow in a document: such characters,
/// and character references to them (`&#25;`), which no XML reader takes
/// either. How many were left out.
pub(super) fn allowed_only(text: &str) -> (Cow<'_, str>, usize) {
    if text.chars().all(allowed) && !text.contains("&#") {
        return (Cow::Borrowed(text), 0);
    }
    let (mut kept, mut left) = (String::with_capacity(text.len()), 0);
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((length, named)) = reference(rest) {
            if !named.is_some_and(allowed) {
                left += 1;
                rest = &rest[length..];
                continue;
            }
        }
        if allowed(c) {
            kept.push(c);
        } else {
            left += 1;
        }
        rest = &rest[c.len_utf8()..];
    }
    if left == 0 {
        return (Cow::Borrowed(text), 0);
    }
    (Cow::Owned(kept), left)
}

/// The length of the character reference `text` starts with, and the
/// character it names, if any.
fn reference(text: &str) -> Option<(usize, Option<char>)> {
    let body = text.strip_prefix("&#")?;
    let end = body.find(';').filter(|end| (1..=8).contains(end))?;
    let digits = &body[..end];
    let value = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => digits.parse().ok()?,
    };
    Some(("&#".len() + end + 1, char::from_u32(value)))
}
