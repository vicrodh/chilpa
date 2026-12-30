//! The network the servers' protocols are handed, and how a server stored
//! in the library becomes one a request can be built for.

use super::keys::Keys;
use chilpa_models::SourceId;
use chilpa_servers::{Client, Credential, Details, Kind, Net, Reply, Request, Server};

/// `chilpa_core::call_server`: plain http allowed, no redirect followed,
/// the system's certificates (ADR-017 §7-8).
pub(crate) struct Network;

/// The largest answer taken from a server: a page of its catalogue, or a
/// cover.
const MAX_REPLY: usize = 32 * 1024 * 1024;

impl Net for Network {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        let body = request.body.as_ref().map(|(kind, bytes)| (kind.as_str(), bytes.as_slice()));
        let mut headers = request.headers.clone();
        with_carried(&mut headers, &request.url);
        let call = chilpa_core::Call {
            method: request.method,
            url: &request.url,
            headers: &headers,
            body,
            timeout: request.timeout,
            max_bytes: MAX_REPLY,
        };
        match chilpa_core::call_server(&call) {
            Ok(reply) => Ok(Reply { status: reply.status, headers: reply.headers, body: reply.body }),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// The headers a server's proxy asks for, by the origin of each of its
/// addresses (`Keys::headers`): every request to them carries them, its
/// streams and covers included. Filled as a server is asked (`key`), and
/// by the setup for the address it tries.
static CARRIED: std::sync::RwLock<std::collections::BTreeMap<String, Vec<(String, String)>>> = std::sync::RwLock::new(std::collections::BTreeMap::new());

/// `scheme://host:port`, as a browser compares two addresses.
fn origin(address: &str) -> Option<String> {
    let origin = url::Url::parse(address).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

/// Requests to these addresses carry `headers` from now on; none carry
/// nothing.
pub(crate) fn carry<'a>(addresses: impl IntoIterator<Item = &'a str>, headers: &[(String, String)]) {
    let Ok(mut carried) = CARRIED.write() else { return };
    for origin in addresses.into_iter().filter_map(origin) {
        if headers.is_empty() {
            carried.remove(&origin);
        } else if carried.get(&origin).is_none_or(|now| now.as_slice() != headers) {
            carried.insert(origin, headers.to_vec());
        }
    }
}

/// Adds what `url`'s server asks for to `headers`, but a name they hold
/// already.
pub(crate) fn with_carried(headers: &mut Vec<(String, String)>, url: &str) {
    let Some(origin) = origin(url) else { return };
    let Ok(carried) = CARRIED.read() else { return };
    for (name, value) in carried.get(&origin).into_iter().flatten() {
        if !headers.iter().any(|(held, _)| held.eq_ignore_ascii_case(name)) {
            headers.push((name.clone(), value.clone()));
        }
    }
}

/// Every address a stored server is kept with.
pub(crate) fn addresses(stored: &chilpa_library::StoredServer) -> Vec<String> {
    let details = serde_json::from_str::<Details>(&stored.details).unwrap_or_default();
    std::iter::once(stored.address.clone()).chain(details.connections).collect()
}

/// Asks the servers' protocols, once for each request the program sends,
/// whether it must not go now, and where a connection for it may go: a
/// stream sends its password itself with every window, and the network can
/// change between two. A limit: through a proxy the environment names, the
/// proxy resolves the server's name, so a request the gate lets go is not
/// pinned to the addresses it gave.
struct HeldBack;

impl chilpa_core::network::Gate for HeldBack {
    fn pins(&self, uri: &str) -> Result<Option<Vec<std::net::SocketAddr>>, chilpa_core::network::Refusal> {
        chilpa_servers::subsonic::pins(uri).map_err(refusal)
    }
}

/// A server that has not answered yet may answer at the next try, as one
/// waking up; anything else that holds a request back is final.
fn refusal(failure: chilpa_servers::Failure) -> chilpa_core::network::Refusal {
    let passing = matches!(failure, chilpa_servers::Failure::Unreachable(_));
    chilpa_core::network::Refusal { why: failure.to_string(), passing }
}

/// Installs `HeldBack`, once per process. Another gate installed before it
/// would let a password held to a network go anywhere: that stops here.
pub(crate) fn hold_back_streams() {
    static OURS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ours = *OURS.get_or_init(|| chilpa_core::network::gate_with(Box::new(HeldBack)));
    assert!(ours, "another gate holds the requests to the servers");
}

/// How Chilpa introduces itself to one server. The device id is the
/// server's instance: kept, and different for each server.
pub(crate) fn client(instance: &str) -> Client {
    let platform = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    };
    Client {
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: platform.to_string(),
        device: format!("Chilpa ({platform})"),
        id: instance.to_string(),
    }
}

/// A server as the library keeps it, as the protocols want it.
pub(crate) fn server(stored: &chilpa_library::StoredServer) -> Option<Server> {
    let kind = Kind::from_provider(&stored.provider)?;
    let mut details = serde_json::from_str::<Details>(&stored.details).unwrap_or_default();
    // A Plex playlist write names the server by its machineIdentifier,
    // which is the identity the library keeps for it.
    if kind == Kind::Plex && details.machine.is_empty() {
        details.machine = stored.identity.clone();
    }
    Some(Server { kind, address: stored.address.clone(), client: client(&stored.instance), libraries: serde_json::from_str(&stored.libraries).unwrap_or_default(), details })
}

/// The credential a stored server is asked with: the sealed one for a kind
/// that signs in, and none, without opening the keys, for one that does not.
/// Opening it also has its proxy's headers carried to each of its addresses.
pub(crate) fn key(keys: &Keys, stored: &chilpa_library::StoredServer) -> Option<Credential> {
    let key = match Kind::from_provider(&stored.provider) {
        Some(kind) if !kind.signs_in() => Some(Credential::Anonymous),
        _ => keys.get(&stored.instance),
    }?;
    carry(addresses(stored).iter().map(String::as_str), &keys.headers(&stored.instance));
    Some(key)
}

/// The queue entry of a server's track: what the library keeps as its
/// `external_id`.
pub(crate) fn entry(stored: &chilpa_library::StoredServer, id: &str) -> String {
    chilpa_models::RemoteEntry::new(SourceId::new(stored.provider.clone(), stored.instance.clone()), id).to_entry()
}

/// A protocol's credits in the library's words.
pub(super) fn credits(c: chilpa_servers::model::Credits) -> chilpa_library::ServerCredits {
    chilpa_library::ServerCredits {
        composers: c.composers,
        roles: c.roles,
        work: c.work,
        work_mbid: c.work_mbid,
        movement: c.movement,
        movement_number: c.movement_number,
        movement_total: c.movement_total,
    }
}

/// A protocol's track in the library's words.
pub(crate) fn track(stored: &chilpa_library::StoredServer, t: chilpa_servers::Track) -> chilpa_library::ServerTrack {
    chilpa_library::ServerTrack {
        credits: credits(t.credits),
        external_id: entry(stored, &t.id),
        title: t.title,
        artist: t.artist,
        artists: t.artists,
        album: t.album,
        album_artist: t.album_artist,
        album_key: t.album_id,
        cover: t.cover,
        disc_number: t.disc,
        disc_total: t.discs,
        track_number: t.number,
        year: t.year,
        genres: t.genres,
        duration_ms: t.duration_ms,
        codec: t.codec,
        bit_depth: t.bits,
        sample_rate_hz: t.rate,
        channels: t.channels,
        isrc: t.isrc,
        recording_mbid: t.recording_mbid,
        revision: t.revision,
        added_at: t.added_at,
        loudness: chilpa_library::ServerLoudness { track: t.gain.track, track_peak: t.gain.track_peak, album: t.gain.album, album_peak: t.gain.album_peak },
        explicit: t.explicit,
        bitrate_kbps: t.kbps,
    }
}

#[cfg(test)]
mod tests;
