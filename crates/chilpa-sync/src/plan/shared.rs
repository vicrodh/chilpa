//! Plans a sync against the storage's registry: content already there is claimed instead of
//! copied, and nothing another Chilpa still wants is removed.
use super::{Action, ActionInfo, Approval, Origin, Plan, Reason, Removals};
use crate::registry::{self, Instance, Record, Registered, Registry};
use crate::{component, conflict, invalid, model::{fingerprint, hash_text, Source}, state::{Managed, Operation},
    transport::Transport, AssetKind, Cancellation, Fingerprint, Input, Playlist, RelativePath, ReviewProgress, Result, State,
    MAX_ASSETS, MAX_METADATA_BYTES, SPACE_RESERVE};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// A picture for the album folders one (artist, album) pair fills, already a JPEG file.
#[derive(Clone, Debug)]
pub struct Cover { pub artist: String, pub album: String, pub source: PathBuf }
/// A file the person chose to remove: inside the sync root, or anywhere on its storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal { pub path: RelativePath, pub storage: bool, pub size: u64, pub from_chilpa: bool }
pub struct Request<'a> {
    pub instance: &'a Instance,
    pub inputs: &'a [Input],
    pub playlists: &'a [Playlist],
    pub covers: &'a [Cover],
    pub removals: &'a [Removal],
    pub remove_unselected: bool,
}
/// What a finished sync records after its last operation.
pub(crate) struct Shared {
    pub instance: Instance,
    pub base_revision: u64,
    pub next: Registry,
    pub adopt: Vec<(RelativePath, Managed)>,
    pub forget: Vec<RelativePath>,
    pub copied: Vec<RelativePath>,
    pub changed: bool,
}

/// A quick review against the storage's registry. The first one also writes that registry from
/// this computer's history, before anything else changes.
pub fn review(state: &State, transport: &mut dyn Transport, request: &Request, cancel: &Cancellation,
    progress: &mut (dyn FnMut(ReviewProgress) + Send)) -> Result<Plan> {
    progress(ReviewProgress { stage:"registry", completed:0, total:0, current_path:String::new(), selected_bytes:0 });
    let registered = registry::register(state, transport, request.instance, cancel)?;
    transport.set_cancellation(cancel);
    transport.begin_review();
    let result = plan(state, transport, request, registered, cancel, progress);
    transport.end_review();
    result
}

struct Draft { operations: Vec<Operation>, actions: Vec<Action>, removals: Removals }
impl Draft {
    #[allow(clippy::too_many_arguments)]
    fn remove(&mut self, path: &RelativePath, record: Option<&Record>, size: u64, previous: Fingerprint,
        origin: Origin, reason: Reason, approval: Approval, storage: bool) {
        match approval { Approval::Managed => self.removals.managed += 1, Approval::Other => self.removals.other += 1, Approval::Foreign => self.removals.foreign += 1 }
        let (kind, title, artist, album) = record.map_or_else(
            || (AssetKind::Media, path.filename().to_owned(), String::new(), String::new()),
            |r| (r.kind, r.title.clone(), r.artist.clone(), r.album.clone()));
        self.actions.push(Action::Remove { path:path.clone(), bytes:size, info:ActionInfo { key:String::new(), kind, title, artist, album, origin, reason, approval, storage } });
        self.operations.push(Operation { path:path.clone(), previous:Some(previous), desired:None, source:None, storage });
    }
    fn copy(&mut self, required: &mut u64, path: &RelativePath, record: &Managed, source: &Source, previous: Option<Fingerprint>) -> Result<()> {
        *required = required.checked_add(record.size()).ok_or_else(|| invalid("sync size overflow"))?;
        self.actions.push(Action::Copy { path:path.clone(), bytes:record.size(), replaces:previous.is_some(), info:ActionInfo::of(record, path) });
        self.operations.push(Operation { path:path.clone(), previous, desired:Some(record.clone()), source:Some(source.clone()), storage:false });
        Ok(())
    }
}

/// The registry row a copy will have; its digest is written once the transfer computed it.
fn planned(record: &Managed, origin: String, added: u64) -> Record {
    Record { kind:record.kind, sha256:record.fingerprint.as_ref().map_or_else(String::new, |d| d.sha256.clone()), size:record.size(),
        title:registry::clip(&record.title), artist:registry::clip(&record.artist), album:registry::clip(&record.album), origin, claims:BTreeSet::new(), added }
}

/// `Music/{artist}/{album}/{NN} - {title}--{content}.{ext}`: no library id, so the name does not
/// depend on the computer. Without the content yet, the metadata version stands in (`--m…`).
fn new_path(input: &Input, stamp: &crate::source::Stamp, digest: Option<&Fingerprint>) -> Result<RelativePath> {
    let extension = super::extension(input)?;
    let suffix = match digest { Some(digest) => digest.sha256[..16].to_owned(), None => format!("m{}", &stamp.version()[..15]) };
    RelativePath::new(format!("Music/{}/{}/{:02} - {}--{suffix}.{extension}", component(&input.artist), component(&input.album),
        input.track_number, component(&input.title)))
}

fn rank(kind: AssetKind) -> u8 { match kind { AssetKind::Playlist => 0, AssetKind::Cover => 1, AssetKind::Media => 2 } }

fn plan(state: &State, transport: &mut dyn Transport, request: &Request, registered: Registered,
    cancel: &Cancellation, progress: &mut (dyn FnMut(ReviewProgress) + Send)) -> Result<Plan> {
    let me = request.instance.id.as_str();
    let target = state.target()?.ok_or_else(|| invalid("pair a storage before planning"))?;
    if request.inputs.len() + request.playlists.len() + request.covers.len() + request.removals.len() > MAX_ASSETS {
        return Err(invalid("too many selected sync assets"));
    }
    if !request.removals.is_empty() { return Err(invalid("removals chosen in Device need the storage scope")); }
    if !request.covers.is_empty() { return Err(invalid("album covers are planned once the library provides them")); }
    let Registered { registry: base, walk, .. } = registered;
    let present = walk.files;
    let known = state.files()?;
    let mut by_key: BTreeMap<&str, Vec<(&RelativePath, &Managed)>> = BTreeMap::new();
    for (path, record) in &known { if record.kind == AssetKind::Media { by_key.entry(record.key.as_str()).or_default().push((path, record)); } }
    let keepers = registry::keepers(&base);
    let holders = registry::holders(&base, &keepers);
    let sizes: BTreeSet<u64> = base.files.values().filter(|r| r.kind == AssetKind::Media).map(|r| r.size).collect();
    let named: BTreeMap<(String, u64), RelativePath> = present.iter()
        .filter(|(path, _)| path.as_str().starts_with("Music/") && !base.files.contains_key(*path))
        .filter_map(|(path, size)| registry::named_digest(path.filename()).map(|digest| ((digest, *size), path.clone()))).collect();
    let named_sizes: BTreeSet<u64> = named.keys().map(|(_, size)| *size).collect();
    let mut cache = super::source_cache::Cache::load(state)?;
    let mut desired = BTreeMap::<RelativePath, (Managed, Source)>::new();
    let mut claimed_by_name = BTreeMap::<RelativePath, Fingerprint>::new();
    let mut tracks = BTreeMap::<&str, RelativePath>::new();
    let (mut metadata, mut selected) = (0usize, 0u64);
    let total = request.inputs.len();
    for (index, input) in request.inputs.iter().enumerate() {
        let shown = input.source.display().to_string();
        progress(ReviewProgress { stage:"sources", completed:index, total, current_path:shown.clone(), selected_bytes:selected });
        cancel.check()?;
        if input.id.is_empty() || input.id.len() > 4096 || tracks.contains_key(input.id.as_str()) {
            return Err(invalid("sync track identities must be unique and nonempty"));
        }
        metadata = metadata.saturating_add(input.id.len() + input.source.as_os_str().len() + input.artist.len() + input.album.len() + input.title.len() + 512);
        if metadata > MAX_METADATA_BYTES { return Err(invalid("sync selection exceeds its metadata budget")); }
        let source = input.source.canonicalize()?;
        if !source.is_file() { return Err(invalid("selected sync source is not a regular file")); }
        let stamp = crate::source::Stamp::read(&source)?;
        selected = selected.checked_add(stamp.size).ok_or_else(|| invalid("sync size overflow"))?;
        let previous = by_key.get(input.id.as_str()).and_then(|rows| rows.iter().copied().find(|(_, record)|
            record.source_stamp.as_ref() == Some(&stamp) && record.title == input.title && record.artist == input.artist && record.album == input.album));
        let mut digest = previous.and_then(|(_, record)| record.fingerprint.clone());
        // A size already on the storage is the one case where reading the source pays: the
        // content may be there, placed by another computer, and need no copy.
        if digest.is_none() && (sizes.contains(&stamp.size) || named_sizes.contains(&stamp.size)) {
            progress(ReviewProgress { stage:"matching", completed:index, total, current_path:shown, selected_bytes:selected });
            digest = Some(cache.fingerprint(&source, cancel, true)?);
        }
        stamp.check(&source)?;
        let path = match (previous, digest.as_ref()) {
            (Some((path, record)), _) if present.get(path) == Some(&record.size()) && !registry::non_keeper(&base, &keepers, path) => path.clone(),
            (_, Some(found)) if holders.contains_key(&found.sha256) => holders[&found.sha256].clone(),
            (_, Some(found)) if named.contains_key(&(found.sha256[..16].to_owned(), found.size)) => {
                let path = named[&(found.sha256[..16].to_owned(), found.size)].clone();
                claimed_by_name.insert(path.clone(), found.clone());
                path
            }
            _ => new_path(input, &stamp, digest.as_ref())?,
        };
        let record = Managed { fingerprint:digest, source_stamp:Some(stamp.clone()), kind:AssetKind::Media, key:input.id.clone(),
            title:input.title.clone(), artist:input.artist.clone(), album:input.album.clone() };
        match desired.get(&path) {
            // One file serves two library tracks with identical bytes.
            Some((other, _)) if other.fingerprint.is_some() && other.fingerprint == record.fingerprint => (),
            Some(_) => return Err(conflict("two selected tracks produce the same device path")),
            None => { desired.insert(path.clone(), (record, Source::CheckedFile { path:source, stamp })); }
        }
        tracks.insert(input.id.as_str(), path);
    }
    progress(ReviewProgress { stage:"sources", completed:total, total, current_path:String::new(), selected_bytes:selected });
    let mut lists = BTreeSet::new();
    for (index, playlist) in request.playlists.iter().enumerate() {
        progress(ReviewProgress { stage:"playlists", completed:index, total:request.playlists.len(), current_path:playlist.name.clone(), selected_bytes:selected });
        cancel.check()?;
        if playlist.id.is_empty() || playlist.id.len() > 4096 || !lists.insert(playlist.id.as_str()) {
            return Err(invalid("sync playlist identities must be unique and nonempty"));
        }
        let bytes = super::playlist_bytes(playlist, |id| tracks.get(id))?;
        metadata = metadata.saturating_add(bytes.len() * 2 + playlist.id.len() + playlist.name.len() + 512);
        if metadata > MAX_METADATA_BYTES { return Err(invalid("sync selection exceeds its metadata budget")); }
        let path = RelativePath::new(format!("Playlists/{}--{}.m3u8", component(&playlist.name), &hash_text(&playlist.id)[..16]))?;
        let digest = fingerprint(&mut bytes.as_slice(), cancel)?;
        desired.insert(path, (Managed { fingerprint:Some(digest), source_stamp:None, kind:AssetKind::Playlist, key:playlist.id.clone(),
            title:playlist.name.clone(), artist:String::new(), album:String::new() }, Source::Bytes(bytes)));
    }
    let kept_covers = 0;
    let now = registry::now();
    let mut next = base.clone();
    let mut draft = Draft { operations:Vec::new(), actions:Vec::new(), removals:Removals::default() };
    let (mut required, mut unchanged, mut adopted, mut released, kept_staged) = (0u64, 0usize, 0usize, 0usize, 0usize);
    let (mut guards, mut adopt, mut forget, mut copied) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut done = 0;
    for kind in [AssetKind::Media, AssetKind::Cover, AssetKind::Playlist] {
        for (path, (record, source)) in desired.iter().filter(|(_, (record, _))| record.kind == kind) {
            cancel.check()?;
            progress(ReviewProgress { stage:"destination", completed:done, total:desired.len(), current_path:path.to_string(), selected_bytes:selected });
            done += 1;
            let same = |stored: &Record| record.fingerprint.as_ref().is_some_and(|d| d.sha256 == stored.sha256 && d.size == stored.size);
            match (present.get(path).copied(), base.files.get(path), claimed_by_name.get(path)) {
                (Some(size), Some(stored), _) if size == stored.size && same(stored) => {
                    unchanged += 1;
                    guards.push(source.clone());
                    if next.files.get_mut(path).is_some_and(|entry| entry.claims.insert(me.to_owned())) { adopted += 1; }
                    if !known.contains_key(path) { adopt.push((path.clone(), record.clone())); }
                }
                (Some(size), None, Some(found)) if size == found.size => {
                    unchanged += 1;
                    adopted += 1;
                    guards.push(source.clone());
                    next.files.insert(path.clone(), Record { sha256:found.sha256.clone(), size:found.size, claims:BTreeSet::from([me.to_owned()]),
                        ..planned(record, String::new(), now) });
                    adopt.push((path.clone(), Managed { fingerprint:Some(found.clone()), ..record.clone() }));
                }
                // A playlist or cover only this computer wants, changed here: it is replaced.
                (Some(size), Some(stored), _) if size == stored.size && stored.claims.iter().all(|claim| claim == me) => {
                    draft.copy(&mut required, path, record, source, Some(Fingerprint { size:stored.size, sha256:stored.sha256.clone() }))?;
                    next.files.insert(path.clone(), Record { claims:BTreeSet::from([me.to_owned()]), ..planned(record, stored.origin.clone(), stored.added) });
                    copied.push(path.clone());
                }
                (Some(_), Some(_), _) => return Err(conflict(format!("another Chilpa keeps other content at {path}"))),
                (Some(_), None, _) => return Err(conflict(format!("unowned or externally changed file at {path}"))),
                (None, _, _) => {
                    draft.copy(&mut required, path, record, source, None)?;
                    next.files.insert(path.clone(), Record { claims:BTreeSet::from([me.to_owned()]), ..planned(record, me.to_owned(), now) });
                    copied.push(path.clone());
                }
            }
        }
    }
    // This computer gives up what it no longer selects; a file leaves only when nobody claims it.
    // Music kept by "remove unselected" being off keeps its folder's cover.
    let mut stays: BTreeSet<RelativePath> = desired.iter().filter(|(_, (r, _))| r.kind == AssetKind::Media).filter_map(|(p, _)| p.parent()).collect();
    let mut retiring = Vec::new();
    for (path, stored) in &base.files {
        if !stored.claims.contains(me) || desired.contains_key(path) { continue; }
        let duplicate = registry::non_keeper(&base, &keepers, path);
        if stored.kind == AssetKind::Media && !request.remove_unselected && !duplicate {
            if let Some(folder) = path.parent() { stays.insert(folder); }
            continue;
        }
        retiring.push((path, stored, duplicate));
    }
    // Playlists leave before the music they name, so an interruption never strands one.
    retiring.sort_by_key(|(path, stored, _)| (rank(stored.kind), (*path).clone()));
    for (path, stored, duplicate) in retiring {
        if stored.kind == AssetKind::Cover && path.parent().is_some_and(|folder| stays.contains(&folder)) { continue; }
        let entry = next.files.get_mut(path).ok_or_else(|| conflict(format!("{path} left the registry during review")))?;
        entry.claims.remove(me);
        if entry.claims.is_empty() {
            next.files.remove(path);
            draft.remove(path, Some(stored), stored.size, Fingerprint { size:stored.size, sha256:stored.sha256.clone() },
                Origin::This, if duplicate { Reason::Duplicate } else { Reason::Unselected }, Approval::Managed, false);
        } else {
            released += 1;
            if known.contains_key(path) { forget.push(path.clone()); }
        }
    }
    // Copies of content stored twice that nobody claims leave with the cleanup.
    for (path, stored) in &base.files {
        if !stored.claims.is_empty() || desired.contains_key(path) || !registry::non_keeper(&base, &keepers, path) { continue; }
        next.files.remove(path);
        let origin = if stored.origin == me { Origin::This } else { Origin::Other(stored.origin.clone()) };
        draft.remove(path, Some(stored), stored.size, Fingerprint { size:stored.size, sha256:stored.sha256.clone() },
            origin, Reason::Duplicate, Approval::Managed, false);
    }
    for path in known.keys() { if !base.files.contains_key(path) && !desired.contains_key(path) { forget.push(path.clone()); } }
    if draft.operations.len() > MAX_ASSETS { return Err(invalid("too many sync changes in one batch")); }
    registry::check_budget(&next)?;
    if draft.operations.iter().any(|op| op.desired.is_some()) { required = required.checked_add(SPACE_RESERVE).ok_or_else(|| invalid("sync size overflow"))?; }
    progress(ReviewProgress { stage:"space", completed:done, total:desired.len(), current_path:String::new(), selected_bytes:selected });
    cancel.check()?;
    let available = transport.available_bytes()?;
    cancel.check()?;
    if !draft.operations.is_empty() && available < required { return Err(crate::Error::Space { required, available }); }
    if cache.bytes_hashed > 0 { cache.save_merged(state)?; }
    let changed = !draft.operations.is_empty() || !adopt.is_empty() || !forget.is_empty() || next.files != base.files || next.instances != base.instances;
    Ok(Plan { id:crate::token(), target, revision:state.revision()?, operations:draft.operations, actions:draft.actions, required_bytes:required,
        unchanged, source_bytes_hashed:cache.bytes_hashed, metadata_review:true, source_guards:guards, removals:draft.removals,
        adopted, released, kept_staged, kept_covers, available, instances:base.instances.clone(),
        shared:Some(Shared { instance:request.instance.clone(), base_revision:base.revision, next, adopt, forget, copied, changed }) })
}

/// Records what a finished sync left: published digests, claims taken and given up, then the
/// registry, written over the revision its review read.
pub(crate) fn finish(state: &mut State, transport: &mut dyn Transport, shared: &Shared, cancel: &Cancellation) -> Result<()> {
    if !shared.changed { return Ok(()); }
    let published = state.files()?;
    let mut next = shared.next.clone();
    for path in &shared.copied {
        let digest = published.get(path).ok_or_else(|| conflict(format!("{path} has no published record")))?.digest()?.clone();
        let record = next.files.get_mut(path).ok_or_else(|| conflict(format!("{path} left the planned registry")))?;
        record.sha256 = digest.sha256;
        record.size = digest.size;
    }
    state.settle(&shared.adopt, &shared.forget)?;
    registry::commit(transport, shared.base_revision, next, &shared.instance, cancel)
}
