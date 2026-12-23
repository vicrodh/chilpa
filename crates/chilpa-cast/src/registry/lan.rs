//! The real network behind the registry. Every call here only asks who is
//! there: a description GET, an SSDP search, an mDNS browse, a BluOS search.
use super::Network;
use crate::{bluos, discovery::{self, Sighting}, dlna, Device, Result};
use std::{sync::atomic::AtomicBool, time::Duration};

pub struct Lan;
impl Network for Lan {
    fn describe(&self, location: &str, limit: Duration) -> Result<Device> {
        bluos::described(location, limit).unwrap_or_else(|| dlna::describe_within(location, limit))
    }
    fn search(&self, window: Duration, running: &AtomicBool) -> Result<Vec<String>> { discovery::renderers(window, running) }
    fn players(&self, window: Duration, running: &AtomicBool) -> Result<Vec<String>> { bluos::players(window, running) }
    fn browse(&self, window: Duration, running: &AtomicBool, found: &mut dyn FnMut(Sighting) -> bool) -> Result<()> {
        discovery::browse(window, running, found)
    }
}
