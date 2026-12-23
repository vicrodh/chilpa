//! A renderer added by hand, for a network that carries no discovery. What
//! was typed is understood here; `Controller::add` asks what is there.
use crate::{bluos, dlna, Device, Error, Kind, Result};
use std::{sync::atomic::AtomicBool, time::Duration};

/// The kinds an address is enough for, in the order they are offered. A Cast
/// receiver is known by its own mDNS answer, which another network never sees.
pub const KINDS: [Kind; 2] = [Kind::Dlna, Kind::Bluos];
/// How long an address may be looked at.
pub const LIMIT: Duration = Duration::from_secs(12);
/// How long one description may take: no longer than a later check gives it,
/// or it would enter the list and never answer again.
const EACH: Duration = crate::registry::PROBE_LIMIT;

/// Where the person says a renderer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place(Said);
#[derive(Clone, Debug, PartialEq, Eq)]
enum Said { Player(String), Renderer(chilpa_upnp_locate::Typed) }

impl Place {
    /// What was typed for a renderer of this kind, when it says a place.
    pub fn typed(kind: Kind, text: &str) -> Option<Self> {
        match kind {
            Kind::Dlna => chilpa_upnp_locate::typed(text).map(Said::Renderer),
            Kind::Bluos => bluos::typed(text).map(Said::Player),
            Kind::Chromecast => None,
        }.map(Self)
    }
    /// The renderer there, as its own description says it. `describe` reads
    /// the player's.
    pub(crate) fn device(&self, limit: Duration, running: &AtomicBool, describe: impl Fn(&str, Duration) -> Result<Device>) -> Result<Device> {
        match &self.0 {
            Said::Player(url) => describe(url, limit.min(EACH)),
            Said::Renderer(typed) => chilpa_upnp_locate::locate(typed, limit, running, |url, left| dlna::describe_within(url, left.min(EACH)).ok()).ok_or(Error::Network),
        }
    }
}
