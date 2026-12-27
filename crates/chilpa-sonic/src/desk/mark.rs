//! That the listener stopped the passes, said where nobody else writes. The
//! library may be taken for longer than Chilpa takes to close, and what they
//! stopped has to stay so.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// An empty file beside the library. While it is there nothing begins, and
/// everything asked for until then is to be paused in the library.
pub(crate) struct Mark(PathBuf);

impl Mark {
    pub fn beside(library: &Path) -> Self {
        Self(library.with_file_name("mood-stopped"))
    }

    pub fn stands(&self) -> bool {
        self.0.exists()
    }

    pub fn put(&self) -> io::Result<()> {
        File::create(&self.0).map(drop)
    }

    /// Once the library says it.
    pub fn lift(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            done => done,
        }
    }
}
