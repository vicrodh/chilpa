//! Which of a server's addresses to use from here (`Details::connections`):
//! the one in use while it answers; another when it stops, the first that
//! answers as that same server; and the best one again once it answers,
//! as at home after a trip.
//!
//! An address is tried briefly (`QUICK`), and as that server before it is
//! sent the key where the protocol can tell: Plex says its
//! `machineIdentifier` and Jellyfin its `Id` to anyone who asks. An
//! OpenSubsonic server says nothing of itself until signed in, so it is
//! only asked signed in, as the one address it had always was.

use std::time::Duration;

use crate::model::{Credential, Kind, Server};
use crate::net::{Net, Within};
use crate::{jellyfin, ping, plex};

/// How long an address is given to answer when it is tried.
pub const QUICK: Duration = Duration::from_secs(4);

/// Whether the server answers at `address`, as itself and signed in.
pub fn answers_at(net: &dyn Net, server: &Server, key: &Credential, identity: &str, address: &str) -> bool {
    let quick = Within { net, within: QUICK };
    let there = Server { address: address.to_string(), ..server.clone() };
    let itself = match server.kind {
        Kind::Plex => plex::reach(&quick, &server.client, identity, &[address.to_string()]).is_ok(),
        Kind::Jellyfin => jellyfin::probe(&quick, address).is_ok_and(|found| !identity.is_empty() && found.identity == identity),
        Kind::Subsonic => true,
        Kind::Dlna => false,
    };
    itself && ping(&quick, &there, key).is_ok()
}

/// Another of its addresses, best first, where it answers while the one in
/// use does not.
pub fn elsewhere(net: &dyn Net, server: &Server, key: &Credential, identity: &str) -> Option<String> {
    server.details.connections.iter().filter(|address| **address != server.address).find(|address| answers_at(net, server, key, identity, address)).cloned()
}

/// The best of its addresses, when another is in use and the best answers
/// again.
pub fn back(net: &dyn Net, server: &Server, key: &Credential, identity: &str) -> Option<String> {
    let best = server.details.connections.first()?;
    (*best != server.address && answers_at(net, server, key, identity, best)).then(|| best.clone())
}

#[cfg(test)]
mod tests;
