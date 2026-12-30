//! A server's songs in a device sync: which ones, whether the server still
//! has them, and what signs the request (`chilpa-device-sources` does the rest).
use super::{failure, selection::LeftOut, UiError};
use chilpa_device_sources::{ask, refused, Answer, Lease, Origin, Sources, Stopped};
use chilpa_library::{store::offline::{Copy, Track}, Library};
use chilpa_sync::{Cancellation, Input, ReviewProgress, State};
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::Arc};

/// What a sync asks of my servers.
pub trait Servers: Send + Sync {
    /// The signed request for a song's own file, or why it cannot be asked for.
    fn request(&self, library: &Library, track: &Track) -> Result<chilpa_core::RangedRequest, String>;
    /// Checks an offline copy and keeps it from leaving while the lease lives.
    fn hold(&self, copy: &Copy, cancelled: &dyn Fn() -> bool) -> Option<Lease>;
}

/// What lets a device sync read from my servers.
#[derive(Clone)]
pub struct Access(pub Arc<dyn Servers>);

/// No server at all, until the open library grants its own.
struct Nobody;
impl Servers for Nobody {
    fn request(&self, _: &Library, _: &Track) -> Result<chilpa_core::RangedRequest, String> { Err(String::new()) }
    fn hold(&self, _: &Copy, _: &dyn Fn() -> bool) -> Option<Lease> { None }
}
impl Default for Access { fn default() -> Self { Access(Arc::new(Nobody)) } }

/// The server songs of a selection, by the id of their sync input.
pub(super) type Songs = HashMap<String, Track>;

struct Shelf<'a> { library: Library, access: &'a Access, songs: &'a Songs }
impl Shelf<'_> {
    fn copy(&self, id: &str) -> Option<Copy> {
        let track = self.songs.get(id)?;
        let server = self.library.server(track.source).ok()??;
        self.library.offline_copy(track.source, &server.account, &server.identity, &track.entry).ok()?
    }
}
impl Origin for Shelf<'_> {
    fn request(&self, id: &str) -> Result<chilpa_core::RangedRequest, String> {
        let track = self.songs.get(id).ok_or_else(String::new)?;
        self.access.0.request(&self.library, track)
    }
    fn kept(&self, id: &str, cancel: &Cancellation) -> Option<(PathBuf, Lease)> {
        let copy = self.copy(id)?;
        let lease = self.access.0.hold(&copy, &|| cancel.check().is_err())?;
        Some((copy.path.into(), lease))
    }
    fn title(&self, id: &str) -> String { self.songs.get(id).map(|track| track.title.clone()).unwrap_or_default() }
}

fn version(id: &str, track: &Track) -> String {
    format!("{id}\n{}\n{}", track.revision.as_deref().unwrap_or_default(), track.codec.as_deref().unwrap_or_default())
}

fn unread(error: impl std::fmt::Display) -> UiError { failure(chilpa_i18n::mark("I could not read this Library selection. Try again."), error) }

/// Finds how long each server song is: from the storage that already has it,
/// from its offline copy, or from the server. One the server no longer has,
/// or whose server does not answer, stays off the device this time. `gone`
/// names the ones the storage turned out not to have any more.
#[allow(clippy::too_many_arguments)]
pub(super) fn measure(library: &Path, access: &Access, folder: &Path, state: &State, songs: &Songs, gone: Option<&HashSet<String>>, sources: &Sources,
    inputs: &mut Vec<Input>, left_out: &mut Vec<LeftOut>, cancel: &Cancellation, progress: &mut dyn FnMut(ReviewProgress)) -> Result<(), UiError> {
    if songs.is_empty() { return Ok(()); }
    let total = gone.map_or(songs.len(), HashSet::len);
    let shelf = Shelf { library: Library::open_read_only(library).map_err(unread)?, access, songs };
    let held = state.remote_versions().map_err(UiError::from)?;
    let (mut silent, mut away, mut done) = (HashSet::new(), HashSet::new(), 0);
    let mut refusals = HashMap::<i64, usize>::new();
    for input in inputs.iter() {
        let Some(track) = songs.get(&input.id).filter(|_| gone.is_none_or(|gone| gone.contains(&input.id))) else { continue };
        progress(ReviewProgress { stage: "servers", completed: done, total, current_path: input.title.clone(), selected_bytes: 0 });
        done += 1;
        cancel.check().map_err(UiError::from)?;
        let version = version(&input.id, track);
        if let Some((length, extension)) = gone.is_none().then(|| held(input, &version)).flatten() {
            sources.add(&input.id, version, length, extension, false);
            continue;
        }
        let refused = refused(folder, &input.id, &version);
        let found = Some(()).and_then(|()| {
            let copy = shelf.copy(&input.id).filter(|copy| Path::new(&copy.path).is_file())?;
            Some((copy.bytes, copy.extension))
        }).or_else(|| {
            if refused || silent.contains(&track.source) { return None; }
            match shelf.request(&input.id).map(|request| ask(&request, track.codec.as_deref())) {
                Ok(Answer::There { length, extension }) => { refusals.remove(&track.source); Some((length, extension)) }
                Ok(Answer::Gone) | Err(_) => None,
                // One can be about that song; several in a row are about the server.
                Ok(Answer::Refused) => {
                    let row = refusals.entry(track.source).or_default();
                    *row += 1;
                    if *row >= 3 { silent.insert(track.source); }
                    None
                }
                Ok(Answer::Silent) => { silent.insert(track.source); None }
            }
        });
        match found {
            Some((length, extension)) => sources.add(&input.id, version, length, extension, true),
            None => { away.insert(input.id.clone()); }
        }
    }
    inputs.retain(|input| !away.contains(&input.id) || { left_out.push(LeftOut { key: input.id.clone(), title: input.title.clone() }); false });
    Ok(())
}

/// Where a profile's songs wait between their download and their copy.
pub(super) fn folder(profile: &str) -> PathBuf { chilpa_dirs::cache().join("device-sync").join(profile) }

/// Brings what the approved plan copies from my servers.
pub(super) fn bring(library: &Path, access: &Access, songs: &Songs, sources: &Sources, ids: &[&str], folder: &Path, cancel: &Cancellation,
    progress: &mut dyn FnMut(ReviewProgress)) -> Result<(), UiError> {
    if ids.is_empty() { return Ok(()); }
    let shelf = Shelf { library: Library::open_read_only(library).map_err(unread)?, access, songs };
    sources.bring(ids, &shelf, folder, |folder| chilpa_devices::transport::available(folder).ok(), cancel, &mut |completed, total, title, bytes|
        progress(ReviewProgress { stage: "fetching", completed, total, current_path: title.into(), selected_bytes: bytes })
    ).map_err(|stopped| match stopped {
        Stopped::Cancelled => failure(chilpa_i18n::mark("The download was cancelled. The device was not changed."), ""),
        Stopped::Folder => failure(chilpa_i18n::mark("The temporary folder for the music of your servers could not be written."), ""),
        Stopped::Space { required, available } => failure(chilpa_i18n::mark("This computer does not have enough space to download this music before copying it."),
            chilpa_i18n::t_args("It needs {} and has {} free.", &[&super::bytes(required), &super::bytes(available)])),
        Stopped::Songs(lost) => failure(chilpa_i18n::mark("Some songs could not be downloaded from your server. The device was not changed. Review again to continue without them."),
            lost.iter().take(5).map(|(title, why)| format!("{title}: {why}")).collect::<Vec<_>>().join("\n")),
    })
}
