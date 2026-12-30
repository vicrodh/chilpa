//! Plans a sync against the storage's registry: content already there is claimed instead of
//! copied, and nothing another Chilpa still wants is removed.
use super::{Action, ActionInfo, Approval, Origin, Plan, Reason, Removals};
use crate::registry::{self, Instance, Record, Registered, Registry};
use crate::{component, conflict, fold_case, invalid, model::{fingerprint, hash_text, Source}, state::{Managed, Operation},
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
    /// Keys of selected tracks whose file is not at hand this time: what this
    /// computer placed for them stays, even when unselected music leaves.
    pub kept: &'a [String],
    pub remove_unselected: bool,
    /// Makes the bytes of inputs that are not files of their own; None copies files only.
    pub render: Option<std::sync::Arc<dyn crate::Render>>,
}
/// A selected track larger than any file the storage's format can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooLarge { pub title: String, pub artist: String, pub size: u64 }
/// What a finished sync records after its last operation.
pub(crate) struct Shared {
    pub instance: Instance,
    pub base_revision: u64,
    pub next: Registry,
    pub adopt: Vec<(RelativePath, Managed)>,
    pub forget: Vec<RelativePath>,
    pub copied: Vec<RelativePath>,
    /// Files that leave because a copy of this plan takes their place elsewhere, each with it.
    pub follows: BTreeMap<RelativePath, RelativePath>,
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
    /// Free bytes this order of steps needs.
    fn needed(&self) -> u64 {
        crate::transfer::peak(self.operations.iter().map(|op| (op.desired.as_ref().map_or(0, Managed::size), op.previous.as_ref().map_or(0, |previous| previous.size))))
    }
    /// What nobody wants leaves before the copies. A file whose track is copied elsewhere leaves
    /// right after that copy, never before, and the covers of its folder at the end.
    fn removals_first(&mut self, follows: &BTreeMap<RelativePath, RelativePath>) {
        let folder = |path: &RelativePath| path.parent().map(|folder| fold_case(folder.as_str())).unwrap_or_default();
        let waiting: BTreeSet<String> = follows.keys().map(folder).collect();
        let (mut first, mut copies, mut last) = (Vec::new(), Vec::new(), Vec::new());
        let mut after = BTreeMap::<&RelativePath, Vec<_>>::new();
        for step in std::mem::take(&mut self.operations).into_iter().zip(std::mem::take(&mut self.actions)) {
            let (operation, action) = &step;
            if operation.desired.is_some() { copies.push(step); continue; }
            if let Some(newer) = follows.get(&operation.path).filter(|_| !operation.storage) { after.entry(newer).or_default().push(step); continue; }
            let cover = matches!(action, Action::Remove { info, .. } if info.kind == AssetKind::Cover);
            if cover && !operation.storage && waiting.contains(&folder(&operation.path)) { last.push(step); } else { first.push(step); }
        }
        let copies = copies.into_iter().flat_map(|step| { let older = after.remove(&step.0.path).unwrap_or_default(); std::iter::once(step).chain(older) }).collect::<Vec<_>>();
        (self.operations, self.actions) = first.into_iter().chain(copies).chain(last).unzip();
    }
    fn copy(&mut self, path: &RelativePath, record: &Managed, source: &Source, previous: Option<Fingerprint>) {
        self.actions.push(Action::Copy { path:path.clone(), bytes:record.size(), replaces:previous.is_some(), info:ActionInfo::of(record, path) });
        self.operations.push(Operation { path:path.clone(), previous, desired:Some(record.clone()), source:Some(source.clone()), storage:false });
    }
}

/// The registry row a copy will have; its digest is written once the transfer computed it.
fn planned(record: &Managed, origin: String, added: u64) -> Record {
    Record { kind:record.kind, sha256:record.fingerprint.as_ref().map_or_else(String::new, |d| d.sha256.clone()), size:record.size(),
        title:registry::clip(&record.title), artist:registry::clip(&record.artist), album:registry::clip(&record.album), origin, claims:BTreeSet::new(), added }
}

/// `Music/{artist}/{album}/{NN} - {title}--{content}.{ext}`, `{NN}` being the sleeve's place ("A1")
/// of a track numbered by side: no library id, so the name does not
/// depend on the computer. Without the content yet, the metadata version stands in (`--m…`).
fn new_path(input: &Input, extension: Option<&str>, stamp: &crate::source::Stamp, digest: Option<&Fingerprint>) -> Result<RelativePath> {
    let extension = match extension {
        Some(extension) if !extension.is_empty() && extension.len() <= 16 && extension.bytes().all(|b| b.is_ascii_alphanumeric()) => extension.to_ascii_lowercase(),
        Some(_) => return Err(invalid("rendered media needs a portable file extension")),
        None => super::extension(input)?,
    };
    let suffix = match digest { Some(digest) => digest.sha256[..16].to_owned(), None => format!("m{}", &stamp.version()[..15]) };
    RelativePath::new(format!("Music/{}/{}/{} - {}--{suffix}.{extension}", component(&input.artist), component(&input.album),
        input.place(), component(&input.title)))
}

fn rank(kind: AssetKind) -> u8 { match kind { AssetKind::Playlist => 0, AssetKind::Cover => 1, AssetKind::Media => 2 } }

fn plan(state: &State, transport: &mut dyn Transport, request: &Request, registered: Registered,
    cancel: &Cancellation, progress: &mut (dyn FnMut(ReviewProgress) + Send)) -> Result<Plan> {
    let me = request.instance.id.as_str();
    let target = state.target()?.ok_or_else(|| invalid("pair a storage before planning"))?;
    if request.inputs.len() + request.playlists.len() + request.covers.len() + request.removals.len() + request.kept.len() > MAX_ASSETS {
        return Err(invalid("too many selected sync assets"));
    }
    let Registered { registry: base, walk, .. } = registered;
    let crate::Walk { files: present, folders, .. } = walk;
    // Planned paths take the storage's spelling: a card that compares names without case files
    // them in the folders it already has, and the next walk lists them there.
    let mut spelling = crate::spelling::Spelling::new(present.keys(), folders.iter());
    let known = state.files()?;
    let mut by_key: BTreeMap<&str, Vec<(&RelativePath, &Managed)>> = BTreeMap::new();
    for (path, record) in &known { if record.kind == AssetKind::Media { by_key.entry(record.key.as_str()).or_default().push((path, record)); } }
    // Folded: the walk may list a kept track's folder in another case or form than the history
    // holds it (macOS lists FAT and exFAT names decomposed), and the registry takes the walk's.
    let mut kept: BTreeSet<String> = request.kept.iter().filter_map(|key| by_key.get(key.as_str())).flatten().map(|(path, _)| fold_case(path.as_str())).collect();
    let keepers = registry::keepers(&base);
    let holders = registry::holders(&base, &keepers);
    let sizes: BTreeSet<u64> = base.files.values().filter(|r| r.kind == AssetKind::Media).map(|r| r.size).collect();
    let named: BTreeMap<(String, u64), RelativePath> = present.iter()
        .filter(|(path, _)| path.under("Music") && !base.files.contains_key(*path))
        .filter_map(|(path, size)| registry::named_digest(path.filename()).map(|digest| ((digest, *size), path.clone()))).collect();
    let named_sizes: BTreeSet<u64> = named.keys().map(|(_, size)| *size).collect();
    let mut cache = super::source_cache::Cache::load(state)?;
    let mut desired = BTreeMap::<RelativePath, (Managed, Source)>::new();
    let mut claimed_by_name = BTreeMap::<RelativePath, Fingerprint>::new();
    let mut tracks = BTreeMap::<&str, RelativePath>::new();
    let limit = transport.max_file_bytes()?;
    let mut too_large = Vec::new();
    // The older copies such tracks keep: a playlist goes on naming them.
    let mut older_large = BTreeMap::<&str, RelativePath>::new();
    let (mut metadata, mut selected) = (0usize, 0u64);
    let total = request.inputs.len();
    for (index, input) in request.inputs.iter().enumerate() {
        let shown = input.source.display().to_string();
        progress(ReviewProgress { stage:"sources", completed:index, total, current_path:shown.clone(), selected_bytes:selected });
        cancel.check()?;
        if input.id.is_empty() || input.id.len() > 4096 || tracks.contains_key(input.id.as_str()) {
            return Err(invalid("sync track identities must be unique and nonempty"));
        }
        let rendition = request.render.as_ref().and_then(|render| render.describe(input)).transpose()?;
        metadata = metadata.saturating_add(input.id.len() + input.source.as_os_str().len() + input.artist.len() + input.album.len() + input.title.len()
            + rendition.as_ref().map_or(0, |r| r.recipe.len() + r.file.as_os_str().len()) + 512);
        if metadata > MAX_METADATA_BYTES { return Err(invalid("sync selection exceeds its metadata budget")); }
        let remote = rendition.as_ref().and_then(|r| r.version.as_deref().map(|version| crate::source::Stamp::remote(version, r.length)));
        let file = if remote.is_some() { None } else {
            let source = rendition.as_ref().map_or(input.source.as_path(), |r| r.file.as_path()).canonicalize()?;
            if !source.is_file() { return Err(invalid("selected sync source is not a regular file")); }
            let stamp = crate::source::Stamp::read(&source)?;
            Some((source, stamp))
        };
        // A rendition is known by the file it comes from and its own length, a remote source by its version.
        let mut stamp = match (&remote, &file) {
            (Some(stamp), _) => stamp.clone(),
            (None, Some((_, stamp))) => rendition.as_ref().map_or_else(|| stamp.clone(), |r| stamp.sized(r.length)),
            (None, None) => return Err(invalid("a sync source has no file")),
        };
        if limit.is_some_and(|limit| stamp.size > limit) {
            too_large.push((input.id.as_str(), TooLarge { title:input.title.clone(), artist:input.artist.clone(), size:stamp.size }));
            kept.extend(by_key.get(input.id.as_str()).into_iter().flatten().map(|(path, _)| fold_case(path.as_str())));
            let older = by_key.get(input.id.as_str()).into_iter().flatten().map(|(path, record)| (spelling.spell(path), record))
                .find(|(path, record)| present.get(path) == Some(&record.size()) && !registry::non_keeper(&base, &keepers, path));
            if let Some((path, _)) = older { older_large.insert(input.id.as_str(), path); }
            continue;
        }
        selected = selected.checked_add(stamp.size).ok_or_else(|| invalid("sync size overflow"))?;
        let previous = by_key.get(input.id.as_str()).and_then(|rows| rows.iter().copied().find(|(_, record)|
            record.source_stamp.as_ref().is_some_and(|known| *known == stamp || (remote.is_some() && known.same_version(&stamp))) && record.title == input.title && record.artist == input.artist && record.album == input.album));
        let mut digest = previous.and_then(|(_, record)| record.fingerprint.clone());
        // A size already on the storage is the one case where reading the source pays: the
        // content may be there, placed by another computer, and need no copy.
        // Hashing a rendition would mean making all of it; it is compared by its stamp alone.
        if let (None, None, Some((source, _)), true) = (&digest, &rendition, &file, sizes.contains(&stamp.size) || named_sizes.contains(&stamp.size)) {
            progress(ReviewProgress { stage:"matching", completed:index, total, current_path:shown, selected_bytes:selected });
            digest = match cache.fingerprint(source, cancel, true) {
                // The copy meets the same failure, and there it costs this track alone.
                Err(crate::Error::Io(_)) if cancel.check().is_ok() => None,
                found => Some(found?),
            };
        }
        if let Some((source, stamp)) = &file { stamp.check(source)?; }
        // History keeps the spelling this computer planned; the storage may list the file in its own.
        let kept = previous.map(|(path, record)| (spelling.spell(path), record))
            .filter(|(path, record)| present.get(path) == Some(&record.size()) && !registry::non_keeper(&base, &keepers, path));
        if remote.is_some() {
            // Its content can be on the storage under another track's name, where the cleanup of
            // repeated copies left it. Gone from there, what its owner sends now is what it gets.
            match &digest { Some(found) => cache.remember(input, &stamp, found), None => digest = cache.recall(input, &stamp) }
            digest = digest.filter(|found| kept.is_some() || holders.contains_key(&found.sha256) || named.contains_key(&(found.sha256[..16].to_owned(), found.size)));
            if let Some(found) = &digest { stamp = stamp.sized(found.size); }
        }
        let path = match (kept, digest.as_ref()) {
            (Some((path, _)), _) => path,
            (_, Some(found)) if holders.contains_key(&found.sha256) => holders[&found.sha256].clone(),
            (_, Some(found)) if named.contains_key(&(found.sha256[..16].to_owned(), found.size)) => {
                let path = named[&(found.sha256[..16].to_owned(), found.size)].clone();
                claimed_by_name.insert(path.clone(), found.clone());
                path
            }
            _ => new_path(input, rendition.as_ref().map(|r| r.extension.as_str()), &stamp, digest.as_ref())?,
        };
        let path = spelling.plan(&path);
        let record = Managed { fingerprint:digest, source_stamp:Some(stamp.clone()), kind:AssetKind::Media, key:input.id.clone(),
            title:input.title.clone(), artist:input.artist.clone(), album:input.album.clone() };
        match desired.get(&path) {
            // One file serves two library tracks with identical bytes.
            Some((other, _)) if other.fingerprint.is_some() && other.fingerprint == record.fingerprint => (),
            Some(_) => return Err(conflict("two selected tracks produce the same device path")),
            None => {
                let source = match (rendition, file) {
                    (Some(rendition), Some((file, stamp))) => Source::Rendered { file, stamp, recipe:rendition.recipe },
                    (Some(rendition), None) => Source::Remote { recipe:rendition.recipe },
                    (None, Some((path, stamp))) => Source::CheckedFile { path, stamp },
                    (None, None) => return Err(invalid("a sync source has no file")),
                };
                desired.insert(path.clone(), (record, source));
            }
        }
        tracks.insert(input.id.as_str(), path);
    }
    progress(ReviewProgress { stage:"sources", completed:total, total, current_path:String::new(), selected_bytes:selected });
    let oversized: BTreeSet<&str> = too_large.iter().map(|(id, _)| *id).filter(|id| !older_large.contains_key(id)).collect();
    let mut lists = BTreeMap::<&str, RelativePath>::new();
    for (index, playlist) in request.playlists.iter().enumerate() {
        progress(ReviewProgress { stage:"playlists", completed:index, total:request.playlists.len(), current_path:playlist.name.clone(), selected_bytes:selected });
        cancel.check()?;
        if playlist.id.is_empty() || playlist.id.len() > 4096 || lists.contains_key(playlist.id.as_str()) {
            return Err(invalid("sync playlist identities must be unique and nonempty"));
        }
        let fits = playlist.tracks.iter().any(|id| oversized.contains(id.as_str())).then(|| Playlist {
            tracks:playlist.tracks.iter().filter(|id| !oversized.contains(id.as_str())).cloned().collect(), ..playlist.clone() });
        let bytes = super::playlist_bytes(fits.as_ref().unwrap_or(playlist), |id| tracks.get(id).or_else(|| older_large.get(id)))?;
        metadata = metadata.saturating_add(bytes.len() * 2 + playlist.id.len() + playlist.name.len() + 512);
        if metadata > MAX_METADATA_BYTES { return Err(invalid("sync selection exceeds its metadata budget")); }
        let path = spelling.plan(&RelativePath::new(format!("Playlists/{}--{}.m3u8", component(&playlist.name), &hash_text(&playlist.id)[..16]))?);
        let digest = fingerprint(&mut bytes.as_slice(), cancel)?;
        lists.insert(playlist.id.as_str(), path.clone());
        desired.insert(path, (Managed { fingerprint:Some(digest), source_stamp:None, kind:AssetKind::Playlist, key:playlist.id.clone(),
            title:playlist.name.clone(), artist:String::new(), album:String::new() }, Source::Bytes(bytes)));
    }
    let (mut kept_covers, mut covered) = (0, BTreeSet::new());
    // Folders that hold a cover or folder picture, whoever placed it. Folder names compare
    // without case, since the storage may be case-insensitive.
    let pictured: BTreeSet<String> = if request.covers.is_empty() { BTreeSet::new() } else {
        present.keys().filter(|other| registry::folder_picture(other.filename())).filter_map(RelativePath::parent)
            .map(|folder| fold_case(folder.as_str())).collect() };
    for (index, cover) in request.covers.iter().enumerate() {
        progress(ReviewProgress { stage:"covers", completed:index, total:request.covers.len(), current_path:cover.album.clone(), selected_bytes:selected });
        cancel.check()?;
        let folders: BTreeSet<RelativePath> = request.inputs.iter().filter(|input| input.artist == cover.artist && input.album == cover.album)
            .filter_map(|input| tracks.get(input.id.as_str()).and_then(RelativePath::parent)).collect();
        for folder in folders {
            // Album folders that differ only in case are one folder on such a card: one cover.
            let path = spelling.plan(&RelativePath::new(format!("{folder}/cover.jpg"))?);
            if !covered.insert(fold_case(path.as_str())) || desired.contains_key(&path) { continue; }
            let stored = base.files.get(&path);
            // A picture Chilpa did not place stays as it is, and so does the folder around it.
            if stored.is_none() && pictured.contains(&fold_case(folder.as_str())) { kept_covers += 1; continue; }
            let source = cover.source.canonicalize()?;
            let stamp = crate::source::Stamp::read(&source)?;
            metadata = metadata.saturating_add(path.as_str().len() + cover.artist.len() + cover.album.len() + 512);
            if metadata > MAX_METADATA_BYTES { return Err(invalid("sync selection exceeds its metadata budget")); }
            // Another computer's cover, or one of the same size, stays as it is: this one only claims it.
            let fingerprint = stored.filter(|record| record.claims.iter().any(|claim| claim != me) || record.size == stamp.size)
                .map(|record| Fingerprint { size:record.size, sha256:record.sha256.clone() });
            desired.insert(path, (Managed { fingerprint, source_stamp:Some(stamp.clone()), kind:AssetKind::Cover, key:format!("cover:{folder}"),
                title:cover.album.clone(), artist:cover.artist.clone(), album:cover.album.clone() }, Source::CheckedFile { path:source, stamp }));
        }
    }
    let now = registry::now();
    let mut next = base.clone();
    let mut draft = Draft { operations:Vec::new(), actions:Vec::new(), removals:Removals::default() };
    let (mut unchanged, mut adopted, mut released, mut kept_staged) = (0usize, 0usize, 0usize, 0usize);
    let mut already_removed = Vec::new();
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
                    draft.copy(path, record, source, Some(Fingerprint { size:stored.size, sha256:stored.sha256.clone() }));
                    next.files.insert(path.clone(), Record { claims:BTreeSet::from([me.to_owned()]), ..planned(record, stored.origin.clone(), stored.added) });
                    copied.push(path.clone());
                }
                (Some(_), Some(_), _) => return Err(conflict(format!("another Chilpa keeps other content at {path}"))),
                (Some(_), None, _) => return Err(conflict(format!("unowned or externally changed file at {path}"))),
                (None, _, _) => {
                    draft.copy(path, record, source, None);
                    next.files.insert(path.clone(), Record { claims:BTreeSet::from([me.to_owned()]), ..planned(record, me.to_owned(), now) });
                    copied.push(path.clone());
                }
            }
        }
    }
    // A track or playlist whose copy goes elsewhere this time, by the path it leaves. Without case:
    // the history can hold a path in another spelling than the registry.
    let placed: BTreeSet<&RelativePath> = copied.iter().collect();
    let moved: BTreeMap<String, &RelativePath> = known.iter().filter_map(|(path, record)| {
        let newer = match record.kind { AssetKind::Media => tracks.get(record.key.as_str()), AssetKind::Playlist => lists.get(record.key.as_str()), AssetKind::Cover => None }?;
        (newer != path && placed.contains(newer)).then(|| (fold_case(path.as_str()), newer))
    }).collect();
    let mut follows = BTreeMap::new();
    let mut leaving = (0usize, base.files.values().filter(|record| record.kind == AssetKind::Media && record.claims.contains(me)).count());
    // This computer gives up what it no longer selects; a file leaves only when nobody claims it.
    // Music kept by "remove unselected" being off keeps its folder's cover.
    let mut stays: BTreeSet<String> = desired.iter().filter(|(_, (r, _))| r.kind == AssetKind::Media).filter_map(|(p, _)| p.parent())
        .map(|folder| fold_case(folder.as_str())).collect();
    let mut retiring = Vec::new();
    for (path, stored) in &base.files {
        if !stored.claims.contains(me) || desired.contains_key(path) { continue; }
        let duplicate = registry::non_keeper(&base, &keepers, path);
        if stored.kind == AssetKind::Media && (!request.remove_unselected || kept.contains(&fold_case(path.as_str()))) && !duplicate {
            if let Some(folder) = path.parent() { stays.insert(fold_case(folder.as_str())); }
            // Should its newer copy be skipped, a playlist names this one.
            if let Some(newer) = moved.get(&fold_case(path.as_str())) { follows.insert(path.clone(), (*newer).clone()); }
            continue;
        }
        retiring.push((path, stored, duplicate));
    }
    // Playlists leave before the music they name, so an interruption never strands one.
    retiring.sort_by_key(|(path, stored, _)| (rank(stored.kind), (*path).clone()));
    for (path, stored, duplicate) in retiring {
        if stored.kind == AssetKind::Cover && path.parent().is_some_and(|folder| stays.contains(&fold_case(folder.as_str()))) { continue; }
        let entry = next.files.get_mut(path).ok_or_else(|| conflict(format!("{path} left the registry during review")))?;
        entry.claims.remove(me);
        match moved.get(&fold_case(path.as_str())) {
            Some(newer) => { follows.insert(path.clone(), (*newer).clone()); }
            None if stored.kind == AssetKind::Media && !duplicate => leaving.0 += 1,
            None => (),
        }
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
    // Files the person chose in Device. Each path is used exactly as it was listed, files only. A
    // file that is gone was removed by an earlier sync; one that is there but differs changed.
    let mut root = None;
    if request.removals.iter().any(|removal| removal.storage) {
        transport.with_storage(&mut |_, prefix| { root = Some(fold_case(prefix.as_str())); Ok(()) })?;
    }
    let mut planned: BTreeSet<(bool, RelativePath)> = draft.operations.iter().map(|op| (op.storage, op.path.clone())).collect();
    for removal in request.removals {
        cancel.check()?;
        if removal.path.as_str().split('/').any(|part| part.eq_ignore_ascii_case(".chilpa-sync"))
            || crate::walk::is_staging(&removal.path.filename().to_ascii_lowercase()) {
            return Err(invalid("sync metadata cannot be removed"));
        }
        if removal.storage {
            // A file in this sync folder is chosen by its path there, where its claims are read.
            let lower = fold_case(removal.path.as_str());
            if root.as_ref().is_some_and(|root| lower == *root || lower.starts_with(&format!("{root}/"))) {
                return Err(invalid("a file in the sync folder is chosen by its path inside it"));
            }
            if !planned.insert((true, removal.path.clone())) { continue; }
            match crate::engine::scoped(transport, true, |storage| storage.stat(&removal.path))? {
                None => { already_removed.push((true, removal.path.clone())); continue; }
                Some(entry) if !entry.directory && entry.size == removal.size => (),
                Some(_) => return Err(conflict(format!("{} changed after it was listed", removal.path))),
            }
            let (origin, approval) = if removal.from_chilpa { (Origin::Other(String::new()), Approval::Other) } else { (Origin::Foreign, Approval::Foreign) };
            draft.remove(&removal.path, None, removal.size, Fingerprint::size_only(removal.size), origin, Reason::Staged, approval, true);
            continue;
        }
        let stored = base.files.get(&removal.path);
        // This computer's own music leaves by deselecting it in Sync.
        if desired.contains_key(&removal.path) || stored.is_some_and(|record| record.claims.contains(me)) { kept_staged += 1; continue; }
        if !planned.insert((false, removal.path.clone())) { continue; }
        match present.get(&removal.path) {
            Some(size) if *size == removal.size => (),
            // The walk lists files only and within its budgets, so only the storage says it is gone.
            None if transport.stat(&removal.path)?.is_none() => { already_removed.push((false, removal.path.clone())); continue; }
            _ => return Err(conflict(format!("{} changed after it was listed", removal.path))),
        }
        match stored {
            Some(stored) => {
                next.files.remove(&removal.path);
                let owner = stored.claims.iter().next().cloned().unwrap_or_else(|| stored.origin.clone());
                draft.remove(&removal.path, Some(stored), stored.size, Fingerprint { size:stored.size, sha256:stored.sha256.clone() },
                    Origin::Other(owner), Reason::Staged, Approval::Other, false);
            }
            None => {
                let area = removal.path.under("Music") || removal.path.under("Playlists");
                let (origin, approval) = if area && registry::chilpa_named(removal.path.filename()) { (Origin::Other(String::new()), Approval::Other) } else { (Origin::Foreign, Approval::Foreign) };
                draft.remove(&removal.path, None, removal.size, Fingerprint::size_only(removal.size), origin, Reason::Staged, approval, false);
            }
        }
    }
    // History spelled unlike the storage: a claim merge kept through such a row moves to the
    // storage's spelling, or the next review would find no row for it and drop the claim.
    for (listed, row) in crate::spelling::place_with(&spelling, known.iter(), &present, |_, _| true) {
        if known.contains_key(listed) || desired.contains_key(listed) { continue; }
        if next.files.get(listed).is_some_and(|record| record.claims.contains(me)) { adopt.push((listed.clone(), row.clone())); }
    }
    for path in known.keys() { if !base.files.contains_key(path) && !desired.contains_key(path) { forget.push(path.clone()); } }
    if draft.operations.len() > MAX_ASSETS { return Err(invalid("too many sync changes in one batch")); }
    registry::check_budget(&next)?;
    let reserve = if draft.operations.iter().any(|op| op.desired.is_some()) { SPACE_RESERVE } else { 0 };
    progress(ReviewProgress { stage:"space", completed:done, total:desired.len(), current_path:String::new(), selected_bytes:selected });
    cancel.check()?;
    let available = transport.available_bytes()?;
    cancel.check()?;
    // Music comes in before other music goes, so a cut leaves more, not less. When that does not
    // fit, what leaves goes first.
    let mut required = draft.needed().saturating_add(reserve);
    if available < required {
        draft.removals_first(&follows);
        required = draft.needed().saturating_add(reserve);
    }
    if !draft.operations.is_empty() && available < required { return Err(crate::Error::Space { required, available }); }
    if cache.bytes_hashed > 0 || cache.learned { cache.save_merged(state)?; }
    let changed = !draft.operations.is_empty() || !adopt.is_empty() || !forget.is_empty() || next.files != base.files || next.instances != base.instances;
    Ok(Plan { id:crate::token(), target, revision:state.revision()?, operations:draft.operations, actions:draft.actions, required_bytes:required,
        unchanged, source_bytes_hashed:cache.bytes_hashed, metadata_review:true, source_guards:guards, render:request.render.clone(), removals:draft.removals,
        adopted, released, kept_staged, already_removed, kept_covers, available, too_large:too_large.into_iter().map(|(_, track)| track).collect(), leaving, instances:base.instances.clone(),
        shared:Some(Shared { instance:request.instance.clone(), base_revision:base.revision, next, adopt, forget, copied, follows, changed }) })
}

/// Records what a finished sync left: published digests, claims taken and given up, then the
/// registry, written over the revision its review read. What a skipped copy left `untouched`
/// keeps the row it had, or none.
pub(crate) fn finish(state: &mut State, transport: &mut dyn Transport, shared: &Shared, skipped: &BTreeSet<RelativePath>,
    untouched: &BTreeSet<RelativePath>, cancel: &Cancellation) -> Result<()> {
    if !shared.changed { return Ok(()); }
    let published = state.files()?;
    let mut next = shared.next.clone();
    let mut forget = shared.forget.clone();
    if !skipped.is_empty() {
        let base = registry::read(transport, cancel)?.unwrap_or_default();
        // An older copy another computer also wants was not a removal, only a claim given up.
        let older: BTreeSet<&RelativePath> = shared.follows.iter().filter(|(_, newer)| skipped.contains(*newer)).map(|(older, _)| older).collect();
        for path in untouched.iter().chain(older.iter().copied()) {
            match base.files.get(path) { Some(record) => { next.files.insert(path.clone(), record.clone()); } None => { next.files.remove(path); } }
        }
        forget.retain(|path| !older.contains(path));
    }
    for path in shared.copied.iter().filter(|path| !skipped.contains(*path)) {
        let digest = published.get(path).ok_or_else(|| conflict(format!("{path} has no published record")))?.digest()?.clone();
        let record = next.files.get_mut(path).ok_or_else(|| conflict(format!("{path} left the planned registry")))?;
        record.sha256 = digest.sha256;
        record.size = digest.size;
    }
    state.settle(&shared.adopt, &forget)?;
    registry::commit(transport, shared.base_revision, next, &shared.instance, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::memory::Memory;

    #[test]
    fn a_removal_outside_the_root_survives_a_cut_between_its_two_steps() {
        let directory = tempfile::tempdir().unwrap();
        let mut card = Memory::new("Chilpa");
        let mut state = State::open(&directory.path().join("sync.db")).unwrap();
        crate::pair(&mut state, &mut card, "Card", &Cancellation::default()).unwrap();
        card.put("Podcasts/old.mp3", b"outside");
        card.put("top.mp3", b"top");
        let removals = [
            Removal { path: RelativePath::new("Podcasts/old.mp3").unwrap(), storage: true, size: 7, from_chilpa: false },
            Removal { path: RelativePath::new("top.mp3").unwrap(), storage: true, size: 3, from_chilpa: true },
        ];
        let instance = Instance::new(&"a".repeat(32), "desk").unwrap();
        let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let plan = review(&state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
        assert_eq!(plan.removals(), Removals { managed: 0, other: 1, foreign: 1 });
        let only_foreign = crate::Approvals { foreign: true, ..crate::Approvals::default() };
        assert!(crate::synchronize_with_approvals(&mut state, &mut card, &plan, plan.id(), only_foreign, false, &Cancellation::default(), &mut |_| ()).is_err());
        assert!(!state.interrupted().unwrap());
        card.fail_removal = 1;
        let all = crate::Approvals { managed: true, other: true, foreign: true };
        assert!(crate::synchronize_with_approvals(&mut state, &mut card, &plan, plan.id(), all, false, &Cancellation::default(), &mut |_| ()).is_err());
        assert!(state.interrupted().unwrap());
        assert!(!card.files.contains_key("Podcasts/old.mp3"), "the first step moved it aside");
        crate::recover(&mut state, &mut card, &Cancellation::default()).unwrap();
        assert!(!state.interrupted().unwrap());
        assert!(card.files.keys().all(|path| !path.contains(".chilpa-sync-")), "{:?}", card.files.keys());
        assert!(!card.files.contains_key("Podcasts/old.mp3"));
        assert!(card.files.contains_key("top.mp3"), "an operation that never started waits for the next review");
    }

    #[test]
    fn a_removal_is_a_listed_file_outside_sync_metadata_reached_in_its_own_scope() {
        let directory = tempfile::tempdir().unwrap();
        let mut card = Memory::new("Chilpa");
        let mut state = State::open(&directory.path().join("sync.db")).unwrap();
        crate::pair(&mut state, &mut card, "Card", &Cancellation::default()).unwrap();
        card.put("Podcasts/Show/ep.mp3", b"episode");
        card.put("Podcasts/.chilpa-sync-run-0.backup", b"journal");
        card.put("Chilpa/Music/A/B/song.mp3", b"song");
        let identity = card.files["Chilpa/.chilpa-sync/identity.json"].len() as u64;
        let instance = Instance::new(&"a".repeat(32), "desk").unwrap();
        let mut outcome = |path: &str, storage: bool, size: u64| {
            let removals = [Removal { path: RelativePath::new(path).unwrap(), storage, size, from_chilpa: false }];
            let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
            match review(&state, &mut card, &request, &Cancellation::default(), &mut |_| ()) { Ok(plan) => format!("{:?}", plan.removals()), Err(error) => error.to_string() }
        };
        let metadata = "sync metadata cannot be removed";
        assert_eq!(outcome("Chilpa/.chilpa-sync/identity.json", true, identity), metadata);
        assert_eq!(outcome("Chilpa/.CHILPA-SYNC/identity.json", true, identity), metadata, "a case-blind card reaches the same folder");
        assert_eq!(outcome(".chilpa-sync/identity.json", false, identity), metadata);
        assert_eq!(outcome("Podcasts/.chilpa-sync-run-0.backup", true, 7), metadata, "another session's journal sibling");
        assert_eq!(outcome("Chilpa/Music/A/B/song.mp3", true, 4), "a file in the sync folder is chosen by its path inside it");
        assert_eq!(outcome("Podcasts/Show", true, 0), "Podcasts/Show changed after it was listed", "a folder is never removed");
        assert_eq!(outcome("Music/A/B", false, 0), "Music/A/B changed after it was listed", "a folder is never removed");
        assert_eq!(outcome("Podcasts/Show/ep.mp3", true, 8), "Podcasts/Show/ep.mp3 changed after it was listed");
        assert_eq!(outcome("Podcasts/Show/ep.mp3", true, 7), format!("{:?}", Removals { managed: 0, other: 0, foreign: 1 }));
        // A folder chosen by hand cannot reach past itself.
        let mut alone = Memory::new("");
        let mut by_hand = State::open(&directory.path().join("by-hand.db")).unwrap();
        crate::pair(&mut by_hand, &mut alone, "Folder", &Cancellation::default()).unwrap();
        alone.put("Podcasts/ep.mp3", b"episode");
        let removals = [Removal { path: RelativePath::new("Podcasts/ep.mp3").unwrap(), storage: true, size: 7, from_chilpa: false }];
        let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let refused = review(&by_hand, &mut alone, &request, &Cancellation::default(), &mut |_| ());
        assert!(matches!(refused, Err(crate::Error::Conflict(text)) if text.contains("cannot be reached outside")));
    }

    #[test]
    fn a_staged_file_that_a_cut_sync_already_removed_is_done() {
        let directory = tempfile::tempdir().unwrap();
        let mut card = Memory::new("Chilpa");
        let mut state = State::open(&directory.path().join("sync.db")).unwrap();
        crate::pair(&mut state, &mut card, "Card", &Cancellation::default()).unwrap();
        card.put("Podcasts/old.mp3", b"outside");
        card.put("Chilpa/Old/a.mp3", b"inside");
        card.put("Chilpa/Old/b.mp3", b"bee");
        card.put("Podcasts/next.mp3", b"next");
        let removal = |path: &str, storage: bool, size: u64| Removal { path: RelativePath::new(path).unwrap(), storage, size, from_chilpa: false };
        let removals = [removal("Podcasts/old.mp3", true, 7), removal("Old/a.mp3", false, 6), removal("Podcasts/next.mp3", true, 4)];
        let instance = Instance::new(&"a".repeat(32), "desk").unwrap();
        let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let plan = review(&state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
        let (stop, all) = (Cancellation::default(), crate::Approvals { managed: true, other: true, foreign: true });
        let cut = crate::synchronize_with_approvals(&mut state, &mut card, &plan, plan.id(), all, false, &stop,
            &mut |progress| if progress.completed_files == 2 { stop.cancel() });
        assert!(cut.is_err() && state.interrupted().unwrap());
        crate::recover(&mut state, &mut card, &Cancellation::default()).unwrap();
        assert_eq!(["Podcasts/old.mp3", "Chilpa/Old/a.mp3", "Podcasts/next.mp3"].map(|path| card.files.contains_key(path)), [false, false, true]);
        let plan = review(&state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
        let listed: Vec<String> = plan.actions().iter().map(|action| match action { Action::Copy { path, .. } | Action::Remove { path, .. } => path.to_string() }).collect();
        assert_eq!(listed, ["Podcasts/next.mp3"], "a file the cut sync removed is not listed again");
        assert_eq!(plan.removals(), Removals { managed: 0, other: 0, foreign: 1 });
        assert_eq!(plan.already_removed(), [(true, RelativePath::new("Podcasts/old.mp3").unwrap()), (false, RelativePath::new("Old/a.mp3").unwrap())]);
        // A file that is still there with another size changed after it was listed, in either scope.
        for (path, storage) in [("Old/b.mp3", false), ("Podcasts/next.mp3", true)] {
            let changed = [removal(path, storage, 9)];
            let request = Request { removals: &changed, render: None, ..request };
            let refused = review(&state, &mut card, &request, &Cancellation::default(), &mut |_| ());
            assert!(matches!(refused, Err(crate::Error::Conflict(text)) if text == format!("{path} changed after it was listed")), "{path}");
        }
    }
}
