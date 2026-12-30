//! Where the converted moving covers are, beside the covers of the files.

use std::path::Path;

use chilpa_motion_covers::Kept;

/// What the converted covers may take on disk.
pub const ROOM: u64 = 512 * 1024 * 1024;
/// Their folder, in the cache of the covers.
pub const FOLDER: &str = "moving-covers";

/// Lets go of the converted covers of the cache at `root`.
pub fn clear(root: &Path) {
    Kept::new(root.join("artwork").join(FOLDER), ROOM).clear();
}
