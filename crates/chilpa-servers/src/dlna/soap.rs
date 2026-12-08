//! What goes to a media server's ContentDirectory, and how what comes
//! back is read as text.

use super::*;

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
        200..=299 => String::from_utf8(reply.body).map_err(|_| not_a_listing()),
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

pub(super) fn browse(id: &str, start: u64) -> String {
    format!(
        "<ObjectID>{}</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>*</Filter>\
         <StartingIndex>{start}</StartingIndex><RequestedCount>{PAGE}</RequestedCount><SortCriteria></SortCriteria>",
        escape(id)
    )
}

pub(super) fn search(id: &str, start: u64) -> String {
    format!(
        "<ContainerID>{}</ContainerID><SearchCriteria>{}</SearchCriteria><Filter>*</Filter>\
         <StartingIndex>{start}</StartingIndex><RequestedCount>{PAGE}</RequestedCount><SortCriteria></SortCriteria>",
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
