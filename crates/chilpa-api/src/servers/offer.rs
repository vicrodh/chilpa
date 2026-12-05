//! What a Subsonic server offers, asked again before each sync.

use super::keys::Keys;
use chilpa_servers::{Details, ExtensionStatus, Kind, Net};
use std::sync::Mutex;

/// Asks a Subsonic server what it announces and keeps it: a server added
/// before the versions of its extensions were kept (2026-11-10) never
/// offered its lyrics, and one updated since may offer more. A reading
/// that failed keeps what was known; nothing is written when nothing
/// changed.
pub(crate) fn reread(lib: &chilpa_library::Library, net: &dyn Net, keys: &Keys, gate: &Mutex<()>, source: i64) {
    let Some(stored) = lib.server(source).ok().flatten().filter(|stored| stored.enabled) else { return };
    let Some(server) = super::net::server(&stored).filter(|server| server.kind == Kind::Subsonic) else { return };
    let Some(key) = super::net::key(keys, &stored) else { return };
    let (status, versions) = chilpa_servers::subsonic::announcement(net, &server, &key);
    if !matches!(status, ExtensionStatus::Known | ExtensionStatus::Unsupported) {
        return;
    }
    let session = super::session::Scope::of(&stored);
    let _writing = gate.lock().unwrap_or_else(|error| error.into_inner());
    // Read again under the gate: an edit made meanwhile is what is kept.
    let Some(now) = lib.server(source).ok().flatten().filter(|now| session.matches(now)) else { return };
    let mut details: Details = serde_json::from_str(&now.details).unwrap_or_default();
    let before = details.clone();
    details.announced(status, versions);
    if details == before {
        return;
    }
    if let Ok(json) = serde_json::to_string(&details) {
        if let Err(error) = lib.update_server(source, &now.label, &now.address, &now.product, &now.libraries, &json) {
            eprintln!("chilpa-servers: what source {source} offers was read and not kept: {error}");
        }
    }
}
