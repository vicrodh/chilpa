//! The place given by hand that is being looked at: one at a time, on a
//! thread of its own, so the checks of known renderers never wait for it.
use super::controller::Network;
use crate::{manual::{self, Place}, Device, Result};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

#[derive(Default)]
pub(super) struct Adding { alive: Arc<AtomicBool>, running: Arc<AtomicBool>, wanted: Option<Place>, flying: Option<u64> }

/// The thread gives its place back when it ends, not when it is cancelled.
struct Alive(Arc<AtomicBool>);
impl Drop for Alive { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

impl Adding {
    /// The last place typed is the one that is wanted: one still being looked
    /// at stops, and what it finds no longer counts.
    pub fn ask(&mut self, place: Place) { self.cancel(); self.wanted = Some(place); }
    pub fn cancel(&mut self) { self.running.store(false, Ordering::Release); self.wanted = None; self.flying = None; }
    pub fn looking(&self) -> bool { self.wanted.is_some() || self.flying.is_some() }
    pub fn waits(&self) -> bool { self.wanted.is_some() }
    /// Something still holds the thread or waits for it.
    pub fn busy(&self) -> bool { self.wanted.is_some() || self.alive.load(Ordering::Acquire) }
    /// The look whose thread has already ended: it reported all it ever will.
    pub fn ended(&self) -> Option<u64> { self.flying.filter(|_| !self.alive.load(Ordering::Acquire)) }
    /// An answer for `operation` arrived; whether it is the one waited for.
    pub fn take(&mut self, operation: u64) -> bool { self.flying.take_if(|flying| *flying == operation).is_some() }

    /// Starts the place that waits once the thread before it has ended.
    /// `false` when no thread could be started.
    pub fn launch(&mut self, operation: u64, network: Arc<dyn Network>, report: impl FnOnce(Result<Device>) + Send + 'static) -> bool {
        if self.alive.load(Ordering::Acquire) { return true; }
        let Some(place) = self.wanted.take() else { return true };
        let running = Arc::new(AtomicBool::new(true));
        self.running = running.clone();
        self.alive.store(true, Ordering::Release);
        let alive = Alive(self.alive.clone());
        let spawned = std::thread::Builder::new().name("chilpa-endpoint-add".into()).spawn(move || {
            let _alive = alive;
            report(network.at(&place, manual::LIMIT, &running));
        });
        if spawned.is_err() { return false; }
        self.flying = Some(operation);
        true
    }
}
