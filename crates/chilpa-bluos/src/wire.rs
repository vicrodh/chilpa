//! One request and one answer. Every read has a time limit and a size limit.
use crate::{Error, Result};
use std::{net::{IpAddr, SocketAddr}, time::Duration};

pub const DEFAULT_PORT: u16 = 11000;
/// No answer of a player comes near this.
const MAX_BYTES: u64 = 256 * 1024;
const MAX_TAGS: usize = 600;
const COMMAND: Duration = Duration::from_secs(5);
/// A player opens the address before it answers.
const HANDOVER: Duration = Duration::from_secs(10);

/// A player as it describes itself in `/SyncStatus`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sync {
    /// The MAC address in lower case, with the port when it is not the usual
    /// one: a multi-zone player answers as one player per port.
    pub id: String,
    pub name: String, pub brand: String, pub model: String,
    /// Major and minor of the firmware.
    pub version: (u32, u32),
    /// One half of a fixed pair, or a player with a fixed companion.
    pub paired: bool,
    /// Playing together with others, as their first player or not.
    pub grouped: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word { Playing, Connecting, Paused, #[default] Stopped }

/// What `/Status` says of the track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub etag: String,
    pub word: Word,
    /// The address being streamed. None when the player plays its own queue.
    pub url: Option<String>,
    pub seconds: f64,
    pub total: Option<f64>,
    pub can_seek: bool,
    pub level: Level,
}
/// A volume as the player reports it. `percent` is what sounds when it is
/// not muted; None for a fixed volume, or for a mute that hides it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level { pub percent: Option<u8>, pub fixed: bool, pub muted: bool }
impl Level {
    fn read(volume: Option<i32>, muted: bool, before: Option<i32>) -> Self {
        let fixed = volume.is_some_and(|v| v < 0);
        // Muted, a player reports 0: the level is the one it had before.
        let heard = if muted { before } else { volume };
        Self { percent: heard.filter(|v| !fixed && *v >= 0).map(|v| v.min(100) as u8), fixed, muted }
    }
}

/// The address a player is described at: what discovery hands over and what
/// is asked again later.
pub fn location(address: SocketAddr) -> String { format!("http://{address}/SyncStatus") }
/// The player at a `location`; None for any other address.
pub fn located(location: &str) -> Option<SocketAddr> {
    location.strip_prefix("http://")?.strip_suffix("/SyncStatus")?.parse().ok()
}
/// An address typed by hand: an IP, with a port or without one.
pub fn typed(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let text = text.strip_prefix("http://").unwrap_or(text).trim_end_matches('/');
    text.parse().ok().or_else(|| Some(SocketAddr::new(text.trim_matches(['[', ']']).parse::<IpAddr>().ok()?, DEFAULT_PORT)))
}

pub fn describe(address: SocketAddr, limit: Duration) -> Result<Sync> { read_sync(&get(address, "/SyncStatus", limit)?, address.port()) }

/// One player's commands. Nothing here is sent twice.
#[derive(Clone, Copy, Debug)]
pub struct Player { pub address: SocketAddr }
impl Player {
    pub fn status(&self) -> Result<Status> { read_status(&get(self.address, "/Status", COMMAND)?) }
    /// The status now, for a decision that cannot wait long for it.
    pub fn status_now(&self) -> Result<Status> { read_status(&get(self.address, "/Status", Duration::from_millis(1500))?) }
    /// Answers as soon as the status stops being the one `etag` names, or
    /// after `wait` seconds.
    pub fn status_after(&self, etag: &str, wait: u64) -> Result<Status> {
        let path = format!("/Status?timeout={wait}&etag={}", encoded(etag));
        read_status(&get(self.address, &path, Duration::from_secs(wait) + COMMAND)?)
    }
    /// The player's own volume. In a group `/Status` gives the group's.
    pub fn level(&self) -> Result<Level> { read_level(&get(self.address, "/Volume", COMMAND)?) }
    /// `named` sends the title and the cover too. Neither is in the document;
    /// they are the names `/Status` gives them back under.
    pub fn stream(&self, url: &str, named: Option<(&str, &str)>) -> Result<()> {
        let mut path = format!("/Play?url={}", encoded(url));
        if let Some((title, image)) = named {
            if !title.is_empty() { path.push_str(&format!("&title1={}", encoded(title))); }
            if !image.is_empty() { path.push_str(&format!("&image={}", encoded(image))); }
        }
        get(self.address, &path, HANDOVER).map(drop)
    }
    pub fn play(&self) -> Result<()> { self.command("/Play") }
    pub fn pause(&self) -> Result<()> { self.command("/Pause") }
    pub fn stop(&self) -> Result<()> { self.command("/Stop") }
    pub fn seek(&self, seconds: u64) -> Result<()> { self.command(&format!("/Play?seek={seconds}")) }
    /// `tell_slaves=0`: this player only, whoever plays along with it.
    pub fn set_level(&self, percent: u8) -> Result<()> { self.command(&format!("/Volume?level={}&tell_slaves=0", percent.min(100))) }
    pub fn mute(&self, muted: bool) -> Result<()> { self.command(&format!("/Volume?mute={}&tell_slaves=0", u8::from(muted))) }
    fn command(&self, path: &str) -> Result<()> { get(self.address, path, COMMAND).map(drop) }
}

fn get(address: SocketAddr, path: &str, limit: Duration) -> Result<String> {
    let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .http_status_as_error(false)
        .max_redirects(0)
        // A player on this network is never behind the environment's proxy.
        .proxy(None)
        // Players close connections as they please: none is kept.
        .max_idle_connections(0)
        .build());
    let reply = agent.get(format!("http://{address}{path}")).header("User-Agent", "Chilpa").call().map_err(|_| Error::Network)?;
    let status = reply.status().as_u16();
    if status != 200 { return Err(Error::Refused(status)); }
    reply.into_body().with_config().limit(MAX_BYTES).read_to_string().map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => Error::Answer,
        _ => Error::Network,
    })
}

/// Percent encoding for one query value.
pub fn encoded(text: &str) -> String {
    text.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

/// The reverse of `encoded`, for addresses a player repeats.
pub(crate) fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let Some(byte) = rest.first() {
        match rest.get(1..3).filter(|_| *byte == b'%').and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()) {
            Some(value) => { out.push(value); rest = &rest[3..]; }
            None => { out.push(*byte); rest = &rest[1..]; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The parser goes one call deeper per nested tag, and anything on the
/// network can answer: an answer with more tags than any player has is none.
fn parsed(xml: &str) -> Result<roxmltree::Document<'_>> {
    if xml.bytes().filter(|b| *b == b'<').count() > MAX_TAGS { return Err(Error::Answer); }
    roxmltree::Document::parse(xml).map_err(|_| Error::Answer)
}
fn read_sync(xml: &str, port: u16) -> Result<Sync> {
    let document = parsed(xml)?;
    let root = document.root_element();
    if root.tag_name().name() != "SyncStatus" { return Err(Error::Answer); }
    let text = |name: &str| root.attribute(name).unwrap_or_default().trim().to_string();
    let mac = text("mac").to_ascii_lowercase();
    if mac.is_empty() { return Err(Error::Answer); }
    let mut version = root.attribute("version").unwrap_or_default().split('.').map(|part| part.trim().parse().unwrap_or(0));
    let model = [text("modelName"), text("model")].into_iter().find(|m| !m.is_empty()).unwrap_or_default();
    let child = |name: &str| root.children().any(|node| node.has_tag_name(name));
    Ok(Sync {
        id: if port == DEFAULT_PORT { mac } else { format!("{mac}:{port}") },
        name: text("name"), brand: text("brand"), model,
        version: (version.next().unwrap_or(0), version.next().unwrap_or(0)),
        paired: ["zone", "zoneMaster", "zoneSlave"].iter().any(|name| root.attribute(*name).is_some_and(|v| !v.is_empty() && v != "false" && v != "0")),
        grouped: child("master") || child("slave"),
    })
}

fn read_status(xml: &str) -> Result<Status> {
    let document = parsed(xml)?;
    let root = document.root_element();
    if root.tag_name().name() != "status" { return Err(Error::Answer); }
    let text = |name: &str| root.children().find(|node| node.has_tag_name(name)).and_then(|node| node.text()).map(str::trim).filter(|t| !t.is_empty());
    let number = |name: &str| text(name).and_then(|t| t.parse::<f64>().ok()).filter(|n| n.is_finite() && *n >= 0.0);
    let whole = |name: &str| text(name).and_then(|t| t.parse::<i32>().ok());
    Ok(Status {
        etag: root.attribute("etag").unwrap_or_default().into(),
        word: match text("state") {
            Some("play" | "stream") => Word::Playing,
            Some("connecting") => Word::Connecting,
            Some("pause") => Word::Paused,
            _ => Word::Stopped,
        },
        url: text("streamUrl").map(str::to_string),
        seconds: number("secs").unwrap_or(0.0),
        total: number("totlen").filter(|n| *n > 0.0),
        can_seek: text("canSeek") == Some("1"),
        level: Level::read(whole("volume"), text("mute") == Some("1"), whole("muteVolume")),
    })
}

fn read_level(xml: &str) -> Result<Level> {
    let document = parsed(xml)?;
    let root = document.root_element();
    if root.tag_name().name() != "volume" { return Err(Error::Answer); }
    let volume = root.text().and_then(|t| t.trim().parse().ok());
    Ok(Level::read(volume, root.attribute("mute") == Some("1"), root.attribute("muteVolume").and_then(|t| t.trim().parse().ok())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_is_known_by_its_mac_and_each_zone_by_its_port_too() {
        let xml = r#"<SyncStatus etag="1" version="4.16.22" volume="24" name="Study &amp; hall" model="X1" modelName="Example One" brand="Example" mac="00:00:5E:00:53:0A"/>"#;
        let one = read_sync(xml, 11000).unwrap();
        assert_eq!((one.id.as_str(), one.name.as_str(), one.model.as_str(), one.version), ("00:00:5e:00:53:0a", "Study & hall", "Example One", (4, 16)));
        assert!(!one.paired && !one.grouped);
        assert_eq!(read_sync(xml, 11010).unwrap().id, "00:00:5e:00:53:0a:11010");
        assert_eq!(read_sync(r#"<SyncStatus name="No address"/>"#, 11000), Err(Error::Answer));
        assert_eq!(read_sync("<root><device/></root>", 11000), Err(Error::Answer));
        let pair = r#"<SyncStatus mac="a" zone="Pair" zoneMaster="true"><slave id="192.0.2.3" port="11000"/></SyncStatus>"#;
        let pair = read_sync(pair, 11000).unwrap();
        assert!(pair.paired && pair.grouped);
    }

    #[test]
    fn a_muted_player_keeps_its_level_and_a_fixed_volume_has_none() {
        let level = |body: &str| read_status(&format!("<status>{body}</status>")).unwrap().level;
        assert_eq!(level("<volume>30</volume><mute>0</mute>"), Level { percent: Some(30), fixed: false, muted: false });
        assert_eq!(level("<volume>0</volume><mute>1</mute><muteVolume>30</muteVolume>"), Level { percent: Some(30), fixed: false, muted: true });
        assert_eq!(level("<volume>0</volume><mute>1</mute>"), Level { percent: None, fixed: false, muted: true });
        assert_eq!(level("<volume>-1</volume>"), Level { percent: None, fixed: true, muted: false });
        assert_eq!(read_level(r#"<volume mute="1" muteVolume="11">0</volume>"#), Ok(Level { percent: Some(11), fixed: false, muted: true }));
    }

    #[test]
    fn a_typed_address_takes_the_usual_port_unless_it_has_one() {
        assert_eq!(typed(" 192.0.2.7 "), "192.0.2.7:11000".parse().ok());
        assert_eq!(typed("http://192.0.2.7:11010/"), "192.0.2.7:11010".parse().ok());
        assert_eq!(typed("2001:db8::7"), "[2001:db8::7]:11000".parse().ok());
        assert_eq!(typed("player.example"), None);
        for address in ["192.0.2.7:11000", "[2001:db8::7]:11000"] {
            let address = address.parse().unwrap();
            assert_eq!(located(&location(address)), Some(address));
        }
        assert_eq!(located("http://192.0.2.7:80/device.xml"), None);
    }

    #[test]
    fn an_address_travels_inside_another_whole() {
        assert_eq!(encoded("http://192.0.2.1:9876/audio/a/1.flac?x=1&y= é"), "http%3A%2F%2F192.0.2.1%3A9876%2Faudio%2Fa%2F1.flac%3Fx%3D1%26y%3D%20%C3%A9");
    }
    #[test]
    fn an_answer_nested_without_end_is_refused_before_it_is_parsed() {
        assert_eq!(read_status(&"<a>".repeat(80_000)), Err(Error::Answer));
        assert_eq!(read_sync(&"<a>".repeat(80_000), 11000), Err(Error::Answer));
    }
}
