//! Tracks that live inside another file.
//!
//! A queue, a playlist and the library hold one string per track. When many
//! tracks share a file, each is `<prefix><file>#<number>`: `sacd:` for a
//! track of a SACD image (the form QBZ used) and `cue:` for a track a CUE
//! sheet cuts from its audio file. What a screen asks of such a path -- is it
//! a file of its own, and which file is it in -- is answered here once, for
//! every layer that has no business knowing the prefixes.

/// The prefix of a track of a SACD image.
pub const SACD: &str = "sacd:";
/// The prefix of a track of a CUE sheet.
pub const CUE: &str = "cue:";

/// True when the path names a track inside another file.
pub fn is_inside(path: &str) -> bool {
    path.starts_with(SACD) || path.starts_with(CUE)
}

/// True when the path names a track of a CUE sheet.
pub fn is_cue(path: &str) -> bool {
    path.starts_with(CUE)
}

/// The file a path's track is inside: the image or the sheet. `None` for a
/// path that is a file of its own, or a server's.
pub fn container_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(SACD).or_else(|| path.strip_prefix(CUE))?;
    // The last '#': a folder's name can carry one, a track number cannot.
    Some(rest.rsplit_once('#').map_or(rest, |(file, _)| file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_container_is_what_stands_before_the_last_hash() {
        assert_eq!(container_of("sacd:/m/Pink #1/disc.iso#3"), Some("/m/Pink #1/disc.iso"));
        assert_eq!(container_of("cue:/m/album.cue#12"), Some("/m/album.cue"));
        assert_eq!(container_of("/m/a.flac"), None);
        assert_eq!(container_of("remote:x/y/z"), None);
        assert!(is_inside("cue:/a.cue#1") && is_inside("sacd:/a.iso#1") && !is_inside("/a.flac"));
        assert!(is_cue("cue:/a.cue#1") && !is_cue("sacd:/a.iso#1"));
    }
}
