//! That the listener stopped the passes, said where nobody else writes. The
//! library may be taken for longer than Chilpa takes to close, and what they
//! stopped has to stay so.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// An empty file beside the library. While it is there nothing begins, and
/// everything asked for until then is to be paused in the library. With
/// something in it, or as anything but a file, it is none.
pub(crate) struct Mark(PathBuf);

impl Mark {
    pub fn beside(library: &Path) -> Self {
        Self(library.with_file_name("mood-stopped"))
    }

    pub fn stands(&self) -> bool {
        std::fs::metadata(&self.0).is_ok_and(|file| file.is_file() && file.len() == 0)
    }

    pub fn put(&self) -> io::Result<()> {
        File::create(&self.0).map(drop)
    }

    /// Once the library says it. One that cannot be removed says that it does,
    /// or it would stop what is asked for later as well.
    pub fn lift(&self) -> io::Result<()> {
        if !self.stands() || std::fs::remove_file(&self.0).is_ok() {
            return Ok(());
        }
        std::fs::write(&self.0, "written")
    }
}
