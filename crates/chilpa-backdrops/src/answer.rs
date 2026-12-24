//! What the proxy answers: `{"backgrounds":[{"id","url","likes"}]}`, the
//! best liked first.
use serde_json::Value;

/// Addresses kept of an answer: what a page tries, and one more.
const KEPT: usize = 3;

/// The addresses in an answer, or `None` when it is not one.
pub(crate) fn addresses(body: &[u8]) -> Option<Vec<String>> {
    let answer: Value = serde_json::from_slice(body).ok()?;
    Some(answer["backgrounds"].as_array()?.iter()
        .filter_map(|picture| picture["url"].as_str()).filter(|url| from_service(url))
        .take(KEPT).map(str::to_string).collect())
}

/// Only fanart.tv's own hosts, over https, on no odd port or account.
fn from_service(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").filter(|_| url.len() <= 1024) else { return false; };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host == "fanart.tv" || host.strip_suffix(".fanart.tv").is_some_and(|sub| {
        !sub.is_empty() && sub.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pictures_of_the_service_are_taken_and_only_a_few() {
        let body = br#"{"backgrounds":[{"url":"http://assets.fanart.tv/a.jpg"},{"url":"https://evil.example/fanart.tv/a.jpg"},
            {"url":"https://evil@assets.fanart.tv/a.jpg"},{"url":"https://notfanart.tv/a.jpg"},{"url":"https://assets.fanart.tv:81/a.jpg"},
            {"url":"https://assets.fanart.tv/1.jpg"},{"url":"https://assets.fanart.tv/2.jpg"},{"url":"https://fanart.tv/3.jpg"},{"url":"https://fanart.tv/4.jpg"}]}"#;
        assert_eq!(addresses(body).unwrap(), ["https://assets.fanart.tv/1.jpg", "https://assets.fanart.tv/2.jpg", "https://fanart.tv/3.jpg"]);
    }

    #[test]
    fn an_artist_without_pictures_is_an_answer_and_an_error_page_is_not() {
        assert_eq!(addresses(br#"{"backgrounds":[]}"#), Some(Vec::new()));
        assert_eq!(addresses(b"<html>"), None);
        assert_eq!(addresses(br#"{"error":"later"}"#), None);
    }
}
