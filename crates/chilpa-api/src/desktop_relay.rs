//! A process plugin's calls to its desktop companion, made by Chilpa.
//!
//! On Windows a process plugin runs in an AppContainer, and Windows keeps an
//! AppContainer off the loopback, where the companion listens. The plugin
//! hands Chilpa the path and body of one call; Chilpa makes it, with the
//! companion's key, to that plugin's own companion and nowhere else, and
//! hands back the status and the JSON reply. Audio is not carried here: the
//! engine reads it from the companion itself.

use crate::natives::Natives;
use serde_json::{json, Value};
use std::time::Duration;

/// The most a request or a reply may carry, as the plugin's own limit.
const LIMIT: usize = 2 * 1024 * 1024;
/// The longest a call may take; the plugin asks for less.
const LONGEST: u64 = 20;

pub(crate) fn forward(natives: &Natives, owner: &str, input: &Value) -> Result<Value, String> {
    let (port, key) = natives.companion_endpoint(owner).ok_or("The desktop companion is not running.")?;
    call(port, &key, input)
}

/// Whether `path` names one of the companion's calls: a single lowercase word.
fn valid_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= 32 && path.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}

fn call(port: u16, key: &str, input: &Value) -> Result<Value, String> {
    let path = input["path"].as_str().unwrap_or_default();
    if !valid_path(path) {
        return Err("The desktop companion has no such call.".into());
    }
    let body = serde_json::to_vec(&input["body"]).map_err(|_| "The request could not be written.")?;
    if body.len() > LIMIT {
        return Err("The request exceeds its limit.".into());
    }
    let seconds = input["timeout"].as_u64().unwrap_or(10).clamp(1, LONGEST);
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .max_redirects(0)
        // Straight to this machine: never through a proxy from the environment.
        .proxy(None)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let reply = agent.post(format!("http://127.0.0.1:{port}/{path}"))
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .send(&body[..])
        .map_err(|_| "The desktop companion did not answer.")?;
    let status = reply.status().as_u16();
    let bytes = reply.into_body().with_config().limit(LIMIT as u64).read_to_vec()
        .map_err(|_| "The desktop companion's reply was interrupted or too large.")?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| "The desktop companion's reply is not JSON.")?;
    Ok(json!({"status": status, "body": body}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// Answers one request with `status` and `body`, and hands back what came.
    fn companion(status: u16, body: &'static str) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" { break; }
            }
            let mut sent = vec![0; length];
            reader.read_exact(&mut sent).unwrap();
            let mut stream = stream;
            write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            head + &String::from_utf8(sent).unwrap()
        });
        (port, handle)
    }

    #[test]
    fn a_call_reaches_the_companion_with_its_key_and_brings_back_status_and_reply() {
        let (port, seen) = companion(409, r#"{"code":"pending"}"#);
        let answer = call(port, "k".repeat(43).as_str(), &json!({"path":"setup","body":{"action":"verified"},"timeout":5})).unwrap();
        assert_eq!(answer, json!({"status":409,"body":{"code":"pending"}}));
        let seen = seen.join().unwrap();
        assert!(seen.starts_with("POST /setup "), "{seen}");
        assert!(seen.contains(&format!("Bearer {}", "k".repeat(43))), "{seen}");
        assert!(seen.ends_with(r#"{"action":"verified"}"#), "{seen}");
    }

    #[test]
    fn only_a_plain_call_name_is_forwarded() {
        for path in ["", "../setup", "setup?x=1", "Setup", "a/b", "http://example.com", &"a".repeat(33)] {
            assert!(call(1, "key", &json!({"path":path,"body":{}})).is_err(), "{path}");
            assert!(!valid_path(path), "{path}");
        }
        assert!(valid_path("resolve") && valid_path("session"));
    }

    #[test]
    fn a_companion_that_is_not_there_is_said() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(call(port, "key", &json!({"path":"warm","body":{},"timeout":2})).unwrap_err(), "The desktop companion did not answer.");
    }
}
