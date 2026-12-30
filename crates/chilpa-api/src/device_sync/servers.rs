//! What a device sync asks of my servers, with the keys that sign it.
use std::sync::Arc;

use chilpa_device_sync::{Access, Servers};
use chilpa_device_sources::Lease;
use chilpa_library::{store::offline::{Copy, Track}, Library};

use crate::servers::{keys::Keys, offline, session::{self, Scope}};

struct Signed(Option<Arc<Keys>>);

impl Servers for Signed {
    fn request(&self, library: &Library, track: &Track) -> Result<chilpa_core::RangedRequest, String> {
        let keys = self.0.as_ref().ok_or_else(session::changed)?;
        let server = library.server(track.source).ok().flatten().filter(|server| server.enabled).ok_or_else(session::changed)?;
        offline::original(library, keys, track, &Scope::of(&server))
    }
    fn hold(&self, copy: &Copy, cancelled: &dyn Fn() -> bool) -> Option<Lease> {
        offline::checked(copy, cancelled).ok().map(|(_, lease)| lease)
    }
}

pub(super) fn access(keys: Option<Arc<Keys>>) -> Access { Access(Arc::new(Signed(keys))) }

#[cfg(test)]
#[path = "servers_tests.rs"]
mod tests;
