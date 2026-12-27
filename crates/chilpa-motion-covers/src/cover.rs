//! Where a record's moving cover may be, and showing it.
use crate::{pictures, Frame, GoOn, Kept, Reel};
use std::path::PathBuf;
use std::sync::Arc;

/// The places to look in. Nothing was looked at yet.
pub struct MovingCover {
    kept: Arc<Kept>,
    folders: Vec<PathBuf>,
    shown: Option<PathBuf>,
}

impl MovingCover {
    /// In the folders of a record, the one above the others first, and then
    /// in the cover it shows, which a server may have given moving. `None`
    /// when there is nowhere to look.
    pub fn new(kept: Arc<Kept>, mut folders: Vec<PathBuf>, shown: &str) -> Option<Self> {
        folders.sort_by_key(|folder| folder.components().count());
        let shown = Some(PathBuf::from(shown)).filter(|path| {
            path.extension().and_then(|end| end.to_str()).is_some_and(|end| ["webp", "gif"].contains(&end.to_lowercase().as_str()))
        });
        (shown.is_some() || !folders.is_empty()).then_some(Self { kept, folders, shown })
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Shows it `side` pixels wide, off the caller's thread, which is never
    /// made to wait for a disk. See `Reel::start`.
    pub fn start(self, side: u32, show: impl FnMut(Option<Frame>) + Send + 'static) -> Option<Reel> {
        let find = move |go_on: GoOn| self.folders.iter().flat_map(|folder| pictures(folder, go_on)).chain(self.shown).collect();
        Reel::start(self.kept, side, find, show)
    }
}
