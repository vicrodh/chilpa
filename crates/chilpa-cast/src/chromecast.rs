use crate::{Error, Metadata, RemoteTransport, Result, State, Status};
use serde_json::{json, Value};
use std::{net::{SocketAddr, TcpStream}, time::{Duration, Instant}};
#[path = "cast_wire.rs"]
mod wire;
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const PAUSE_ATTEMPTS: u32 = 5;

pub struct Chromecast {
    stream: native_tls::TlsStream<TcpStream>, request: u64,
    transport: String, session: String, media_session: Option<i64>,
}
/// What a Cast receiver takes; anything else is refused without asking it.
pub fn plays(mime: &str) -> bool {
    matches!(mime, "audio/flac" | "audio/mpeg" | "audio/mp4" | "audio/wav" | "audio/aac" | "audio/ogg" | "audio/opus")
}

impl Chromecast {
    pub fn connect(address: SocketAddr) -> Result<Self> {
        let socket = TcpStream::connect_timeout(&address, Duration::from_secs(4)).map_err(|_| Error::Network)?;
        socket.set_read_timeout(Some(Duration::from_secs(4))).map_err(|_| Error::Network)?;
        socket.set_write_timeout(Some(Duration::from_secs(4))).map_err(|_| Error::Network)?;
        // Cast uses self-signed device certificates, including X.509 v1.
        // I trust the selected LAN peer, not a public CA or DNS identity.
        // The TLS backend still checks handshake signatures. No origin
        // credential crosses this unauthenticated LAN connection.
        let tls = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true).build().map_err(|_| Error::Network)?;
        let stream = tls.connect(&address.ip().to_string(), socket).map_err(|_| Error::Network)?;
        let mut cast = Self { stream, request: 0, transport: String::new(), session: String::new(), media_session: None };
        cast.send("receiver-0", CONNECTION, &json!({"type":"CONNECT"}))?;
        Ok(cast)
    }
    fn send(&mut self, destination: &str, namespace: &str, payload: &Value) -> Result<()> {
        wire::send(&mut self.stream, "sender-chilpa", destination, namespace, payload)
    }
    fn ask(&mut self, destination: &str, namespace: &str, mut payload: Value) -> Result<Value> {
        self.request += 1;
        payload["requestId"] = self.request.into();
        self.send(destination, namespace, &payload)?;
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            let (source, channel, answer) = wire::receive(&mut self.stream)?;
            if channel == HEARTBEAT && answer["type"] == "PING" { self.send(&source, HEARTBEAT, &json!({"type":"PONG"}))?; continue; }
            if channel == CONNECTION && answer["type"] == "CLOSE" { return Err(Error::Network); }
            if channel != namespace || answer["requestId"].as_u64() != Some(self.request) { continue; }
            if matches!(answer["type"].as_str(), Some("LOAD_FAILED" | "LOAD_CANCELLED" | "INVALID_REQUEST" | "LAUNCH_ERROR")) { return Err(Error::Unsupported); }
            return Ok(answer);
        }
        Err(Error::Network)
    }
    fn media(&mut self, mut payload: Value) -> Result<Value> {
        if let Some(id) = self.media_session { payload["mediaSessionId"] = id.into(); }
        let target = self.transport.clone();
        if target.is_empty() { return Err(Error::Protocol); }
        self.ask(&target, MEDIA, payload)
    }
    fn ensure_launched(&mut self) -> Result<()> {
        if !self.transport.is_empty() { return Ok(()); }
        let reply = self.ask("receiver-0", RECEIVER, json!({"type":"LAUNCH","appId":"CC1AD845"}))?;
        let app = reply["status"]["applications"].as_array().and_then(|a| a.iter().find(|a| a["appId"] == "CC1AD845")).ok_or(Error::Protocol)?;
        self.transport = app["transportId"].as_str().ok_or(Error::Protocol)?.into();
        self.session = app["sessionId"].as_str().ok_or(Error::Protocol)?.into();
        self.send(&self.transport.clone(), CONNECTION, &json!({"type":"CONNECT"}))
    }
}

fn media_info(url: &str, mime: &str, m: &Metadata) -> Value {
    let mut metadata = json!({"metadataType":3,"title":m.title,"artist":m.artist,"albumName":m.album});
    if !m.artwork.is_empty() { metadata["images"] = json!([{"url":m.artwork}]); }
    json!({"contentId":url,"contentType":mime,"streamType":"BUFFERED","metadata":metadata})
}

fn queue_item(url: &str, mime: &str, m: &Metadata, preload_time: f64) -> Value {
    json!({
        "media": media_info(url, mime, m),
        "autoplay": true,
        "preloadTime": preload_time.max(0.0),
    })
}

fn queue_load_payload(session: &str, url: &str, mime: &str, m: &Metadata, preload_time: f64) -> Value {
    json!({
        "type": "QUEUE_LOAD",
        "sessionId": session,
        "startIndex": 0,
        "repeatMode": "REPEAT_OFF",
        "items": [queue_item(url, mime, m, preload_time)],
    })
}

fn queue_insert_payload(media_session: i64, url: &str, mime: &str, m: &Metadata, preload_time: f64) -> Value {
    json!({
        "type": "QUEUE_INSERT",
        "mediaSessionId": media_session,
        "items": [queue_item(url, mime, m, preload_time)],
    })
}

impl RemoteTransport for Chromecast {
    fn load(&mut self, url: &str, mime: &str, m: &Metadata) -> Result<()> {
        if !plays(mime) { return Err(Error::Unsupported); }
        self.ensure_launched()?;
        self.media_session = None;
        let reply = self.media(json!({"type":"LOAD","sessionId":self.session,"autoplay":true,"currentTime":0,"media":media_info(url, mime, m)}))?;
        self.media_session = reply["status"][0]["mediaSessionId"].as_i64();
        if self.media_session.is_none() { return Err(Error::Protocol); }
        if reply["status"][0]["idleReason"] == "ERROR" { return Err(Error::Unsupported); }
        Ok(())
    }
    fn load_queue(&mut self, url: &str, mime: &str, m: &Metadata, preload_time: f64) -> Result<()> {
        if !plays(mime) { return Err(Error::Unsupported); }
        self.ensure_launched()?;
        self.media_session = None;
        let reply = self.media(queue_load_payload(&self.session, url, mime, m, preload_time))?;
        self.media_session = reply["status"][0]["mediaSessionId"].as_i64();
        if self.media_session.is_none() { return Err(Error::Protocol); }
        if reply["status"][0]["idleReason"] == "ERROR" { return Err(Error::Unsupported); }
        Ok(())
    }
    fn queue_next(&mut self, url: &str, mime: &str, m: &Metadata, preload_time: f64) -> Result<()> {
        if !plays(mime) { return Err(Error::Unsupported); }
        let media_session = self.media_session.ok_or(Error::Protocol)?;
        let reply = self.media(queue_insert_payload(media_session, url, mime, m, preload_time))?;
        if reply["status"][0]["idleReason"] == "ERROR" { return Err(Error::Unsupported); }
        Ok(())
    }
    fn play(&mut self) -> Result<()> { self.media(json!({"type":"PLAY"})).map(|_| ()) }
    /// A receiver still opening the track has nothing to pause yet, and says
    /// so in an answer that is no failure: it is asked again, briefly. One
    /// that plays nothing any more needs no pause.
    fn pause(&mut self) -> Result<()> {
        for attempt in 1..=PAUSE_ATTEMPTS {
            if self.media(json!({"type":"PAUSE"}))?["type"] != "INVALID_PLAYER_STATE" { return Ok(()); }
            if !matches!(self.status()?.state, State::Playing | State::Buffering) { return Ok(()); }
            if attempt < PAUSE_ATTEMPTS { std::thread::sleep(Duration::from_millis(400)); }
        }
        Err(Error::Protocol)
    }
    fn stop(&mut self) -> Result<()> {
        if self.media_session.is_none() { return Ok(()); }
        let result = self.media(json!({"type":"STOP"})).map(|_| ()); self.media_session = None; result
    }
    fn seek(&mut self, seconds: f64) -> Result<()> { self.media(json!({"type":"SEEK","currentTime":seconds.max(0.0)})).map(|_| ()) }
    fn volume(&mut self, level: f64) -> Result<()> { self.ask("receiver-0", RECEIVER, json!({"type":"SET_VOLUME","volume":{"level":level.clamp(0.0,1.0)}})).map(|_| ()) }
    fn mute(&mut self, muted: bool) -> Result<()> { self.ask("receiver-0", RECEIVER, json!({"type":"SET_VOLUME","volume":{"muted":muted}})).map(|_| ()) }
    fn status(&mut self) -> Result<Status> {
        self.send("receiver-0", HEARTBEAT, &json!({"type":"PING"}))?;
        let receiver = self.ask("receiver-0", RECEIVER, json!({"type":"GET_STATUS"}))?;
        let reply = if self.media_session.is_some() { self.media(json!({"type":"GET_STATUS"}))? } else { json!({}) };
        let entry = &reply["status"][0];
        if entry["idleReason"] == "ERROR" { return Err(Error::Unsupported); }
        let state = match entry["playerState"].as_str() {
            Some("PLAYING") => State::Playing, Some("PAUSED") => State::Paused,
            Some("BUFFERING" | "LOADING") => State::Buffering,
            Some("IDLE") if entry["idleReason"] == "FINISHED" => State::Finished,
            // The track it is about to play says so apart.
            Some("IDLE") if entry["extendedStatus"]["playerState"] == "LOADING" => State::Buffering, _ => State::Stopped,
        };
        Ok(Status { state, position: entry["currentTime"].as_f64(), duration: entry["media"]["duration"].as_f64(), volume: receiver["status"]["volume"]["level"].as_f64(), muted: receiver["status"]["volume"]["muted"].as_bool(), transport: None, judged: false })
    }
    fn disconnect(&mut self) -> Result<()> {
        if !self.session.is_empty() { self.ask("receiver-0", RECEIVER, json!({"type":"STOP","sessionId":self.session}))?; }
        self.send("receiver-0", CONNECTION, &json!({"type":"CLOSE"}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_metadata(artwork: &str) -> Metadata {
        Metadata {
            title: "Track One".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            artwork: artwork.into(),
            duration: 180.0,
        }
    }

    #[test]
    fn queue_load_payload_includes_preload_and_artwork() {
        let m = sample_metadata("http://192.0.2.1/cover.jpg");
        let payload = queue_load_payload("sess-1", "http://192.0.2.1/1.flac", "audio/flac", &m, 10.0);
        assert_eq!(payload["type"], "QUEUE_LOAD");
        assert_eq!(payload["sessionId"], "sess-1");
        assert_eq!(payload["startIndex"], 0);
        let item = &payload["items"][0];
        assert_eq!(item["autoplay"], true);
        assert_eq!(item["preloadTime"], 10.0);
        assert_eq!(item["media"]["contentId"], "http://192.0.2.1/1.flac");
        assert_eq!(item["media"]["contentType"], "audio/flac");
        assert_eq!(item["media"]["metadata"]["images"][0]["url"], "http://192.0.2.1/cover.jpg");
    }

    #[test]
    fn queue_insert_payload_clamps_negative_preload_and_omits_empty_artwork() {
        let m = sample_metadata("");
        let payload = queue_insert_payload(42, "http://192.0.2.1/2.flac", "audio/flac", &m, -3.0);
        assert_eq!(payload["type"], "QUEUE_INSERT");
        assert_eq!(payload["mediaSessionId"], 42);
        let item = &payload["items"][0];
        assert_eq!(item["preloadTime"], 0.0);
        assert!(item["media"]["metadata"].get("images").is_none());
    }
}
