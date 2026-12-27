//! Writes down that the listener stopped everything. The pass that hears it
//! does so as well, but there may be none: one that made way for a folder has
//! left already, others wait for their turn in the library alone, and what was
//! just asked for is not even there.

use crate::job::LEAVE;
use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::Library;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// It waits for the library on a thread of its own, and closing Chilpa waits
/// for it as long as for a pass.
pub(super) struct Pause {
    thread: Option<JoinHandle<()>>,
    began: Instant,
}

impl Pause {
    /// Everything asked for in the library at `path`, and `wanted`, that no
    /// pass wrote down yet, once the stop `before` this one is written.
    pub fn everything(path: &Path, wanted: Vec<Scope>, before: Option<Self>) -> Self {
        let before = before.and_then(|mut before| before.thread.take());
        let path = path.to_path_buf();
        let thread = std::thread::Builder::new().name("chilpa-mood-pause".into()).spawn(move || {
            if let Some(before) = before {
                let _ = before.join();
            }
            // Without a library there is nothing to hear.
            if !path.exists() {
                return;
            }
            let write = || {
                let library = Library::open_existing(&path)?;
                for scope in &wanted {
                    library.ask_sonic_pass(scope)?;
                }
                library.pause_sonic_passes()
            };
            // SQLite has waited five seconds for its turn by the second.
            if let Err(error) = write().or_else(|_| write()) {
                eprintln!("chilpa-sonic: that the passes were stopped was not written: {error}");
            }
        });
        Self { thread: thread.ok(), began: Instant::now() }
    }

    pub fn is_written(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        while !self.is_written() && self.began.elapsed() < LEAVE {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
