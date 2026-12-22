//! Native classical field writers for Vorbis comments, ID3v2, and MP4 ilst.
//!
//! Lofty's generic `Tag` drops loose classical tags. Writing these fields
//! directly through each container's native tag layer keeps the standard
//! names intact.
//!
//! Fields are taken out with `retain` or `remove_vorbis`, never with lofty's
//! `remove`: that one swaps each match forward before draining it, which
//! reorders what stays, the pictures and the values of a list included.

use super::write::{Change, FileChanges};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, FileType};
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, KeyValueFrame, TextInformationFrame};
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::ogg::tag::VorbisComments;
use lofty::tag::{TagExt, TagType};
use lofty::TextEncoding;
use std::borrow::Cow;
use std::path::Path;

/// Classical fields supported natively across Vorbis, ID3v2, and MP4.
pub(super) const CLASSICAL_FIELDS: [&str; 17] = [
    "section",
    "movement",
    "movement_number",
    "movement_total",
    "work_type",
    "opus",
    "composer_sort",
    "musicbrainz_composer_ids",
    "musicbrainz_work_id",
    "musicbrainz_recording_work_id",
    "album_composers",
    "lyricists",
    "arrangers",
    "conductors",
    "orchestras",
    "ensembles",
    "choirs",
];

pub(super) fn supports_classical(kind: TagType) -> bool {
    matches!(kind, TagType::VorbisComments | TagType::Id3v2 | TagType::Mp4Ilst)
}

pub(super) fn has_changes(changes: &FileChanges) -> bool {
    !changes.section.is_keep()
        || !changes.movement.is_keep()
        || !changes.movement_number.is_keep()
        || !changes.movement_total.is_keep()
        || !changes.work_type.is_keep()
        || !changes.opus.is_keep()
        || !changes.composer_sort.is_keep()
        || !changes.musicbrainz_composer_ids.is_keep()
        || !changes.musicbrainz_work_id.is_keep()
        || !changes.musicbrainz_recording_work_id.is_keep()
        || !changes.album_composers.is_keep()
        || !changes.lyricists.is_keep()
        || !changes.arrangers.is_keep()
        || !changes.conductors.is_keep()
        || !changes.orchestras.is_keep()
        || !changes.ensembles.is_keep()
        || !changes.choirs.is_keep()
}

/// Removes every comment under `key` and keeps the others in their order.
/// Lofty's `VorbisComments::remove` swaps each match forward before draining
/// it, which reverses the values of a field such as ARTIST.
pub(super) fn remove_vorbis(comments: &mut VorbisComments, key: &str) {
    if !comments.items().any(|(name, _)| name.eq_ignore_ascii_case(key)) {
        return;
    }
    let kept: Vec<(String, String)> = comments.take_items().filter(|(name, _)| !name.eq_ignore_ascii_case(key)).collect();
    for (name, value) in kept {
        comments.push(name, value);
    }
}

fn set_vorbis_text(comments: &mut VorbisComments, key: &str, change: &Change<String>) {
    if change.is_keep() {
        return;
    }
    remove_vorbis(comments, key);
    if let Change::Set(value) = change {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            comments.insert(key.to_string(), trimmed.to_string());
        }
    }
}

fn set_vorbis_list(comments: &mut VorbisComments, key: &str, change: &Change<Vec<String>>) {
    if change.is_keep() {
        return;
    }
    remove_vorbis(comments, key);
    if let Change::Set(values) = change {
        for value in values {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                comments.push(key.to_string(), trimmed.to_string());
            }
        }
    }
}

fn set_vorbis_number(comments: &mut VorbisComments, key: &str, change: &Change<u32>) {
    if change.is_keep() {
        return;
    }
    remove_vorbis(comments, key);
    if let Change::Set(number) = change {
        comments.insert(key.to_string(), number.to_string());
    }
}

/// The places, by position, of the comments the reader takes the movement
/// from. The reader is replayed over the comments, so what it takes is told
/// apart from what it skips.
#[derive(Default)]
struct MovementPlaces {
    /// MOVEMENTNAME, or MVNM.
    name: Option<usize>,
    /// The first MOVEMENT that is not a number.
    text: Option<usize>,
    /// PART, which the reader shows when there is no name.
    part: Option<usize>,
    /// The first MOVEMENTNUMBER, MOVEMENT_NUMBER or MVIN that gives a number.
    number: Option<usize>,
    /// The first MOVEMENT that is a number.
    numeric: Option<usize>,
}

impl MovementPlaces {
    /// The comment a new name takes the place of.
    fn name_at(&self) -> Option<usize> {
        self.name.or(self.text)
    }

    /// The comment the reader shows as the name: PART when there is no
    /// other (`native.rs` resolve_work).
    fn shown_name_at(&self) -> Option<usize> {
        self.name_at().or(self.part)
    }

    /// The comment the movement's number is read from, the same choice as
    /// `Extras::movement_index`. `None` only when no comment gives one.
    fn number_at(&self, said: &crate::native::Extras) -> Option<usize> {
        let number = said.movement_number.and(self.number);
        let numeric = said.numeric_movement.and(self.numeric);
        if said.movement_text.is_some() { number.or(numeric) } else { numeric.or(number) }
    }
}

/// What the reader says of these comments, and where it read the movement.
fn movement_places(comments: &VorbisComments) -> (crate::native::Extras, MovementPlaces) {
    let mut seen = crate::native::Extras::default();
    let mut places = MovementPlaces::default();
    for (at, (key, value)) in comments.items().enumerate() {
        let had = (seen.movement_name.is_some(), seen.movement_text.is_some(), seen.movement_number.is_some(), seen.numeric_movement.is_some(), seen.part.is_some());
        crate::native::apply_field(&mut seen, key, value);
        if !had.0 && seen.movement_name.is_some() {
            places.name = Some(at);
        }
        if !had.1 && seen.movement_text.is_some() {
            places.text = Some(at);
        }
        if !had.2 && seen.movement_number.is_some() {
            places.number = Some(at);
        }
        if !had.3 && seen.numeric_movement.is_some() {
            places.numeric = Some(at);
        }
        if !had.4 && seen.part.is_some() {
            places.part = Some(at);
        }
    }
    (seen, places)
}

/// Puts `with` in place of the comment at `at`, or drops it. The rest keep
/// their order: `take_items` and `push` keep it (lofty `ogg/tag.rs:176`
/// and `:281`).
fn replace_comment(comments: &mut VorbisComments, at: usize, mut with: Option<(String, String)>) {
    let items: Vec<(String, String)> = comments.take_items().collect();
    for (place, (key, value)) in items.into_iter().enumerate() {
        if place == at {
            if let Some((key, value)) = with.take() {
                comments.push(key, value);
            }
        } else {
            comments.push(key, value);
        }
    }
}

/// An MVIN's two sides as written, "number/total", split where the reader
/// splits them (`native.rs` parse_index_pair). Each side is rewritten
/// alone, so "II/4" keeps its "II" and "02/4" its "02" when the other
/// changes.
fn pair_sides(value: &str) -> (&str, Option<&str>) {
    match value.trim().split_once('/') {
        Some((number, total)) => (number, Some(total)),
        None => (value.trim(), None),
    }
}

/// Whether a number side says something. "0", or nothing, is how a total
/// without a number is written, as the ID3 writer puts it.
fn says_a_number(side: &str) -> bool {
    let side = side.trim();
    !side.is_empty() && side.parse::<u64>() != Ok(0)
}

/// The comment at `at` with its number changed, or taken out. An MVIN
/// keeps its total as written: without a number it becomes "0/total".
fn set_comment_number(comments: &mut VorbisComments, at: usize, number: Option<u32>) {
    let Some((key, value)) = comments.items().nth(at).map(|(key, value)| (key.to_string(), value.to_string())) else {
        return;
    };
    let with = if key.eq_ignore_ascii_case("MVIN") {
        let total = pair_sides(&value).1.filter(|total| !total.trim().is_empty());
        match (number, total) {
            (Some(number), Some(total)) => Some(format!("{number}/{total}")),
            (Some(number), None) => Some(number.to_string()),
            (None, Some(total)) => Some(format!("0/{total}")),
            (None, None) => None,
        }
        .map(|value| (key, value))
    } else {
        number.map(|number| (key, number.to_string()))
    };
    replace_comment(comments, at, with);
}

/// Every MVIN that gives a total takes the new one, and keeps its number
/// as written; without a total, only the number stays, and an MVIN left
/// with no number goes. Lofty does not map MVIN, so after any write it sits
/// before MOVEMENTTOTAL (lofty `ogg/tag.rs:544-585`, `:675`) and the reader
/// takes its total first.
fn set_pair_totals(comments: &mut VorbisComments, total: Option<u32>) {
    let items: Vec<(String, String)> = comments.take_items().collect();
    for (key, value) in items {
        if key.eq_ignore_ascii_case("MVIN") && crate::native::parse_index_pair(&value).1.is_some() {
            let (number, _) = pair_sides(&value);
            match total {
                Some(total) => comments.push(key, format!("{number}/{total}")),
                None if says_a_number(number) => comments.push(key, number.trim_end().to_string()),
                None => {},
            }
            continue;
        }
        comments.push(key, value);
    }
}

/// Writes the movement's name and number, touching only the comments the
/// reader takes them from.
///
/// A part left alone is not touched: a MOVEMENT that is not a number, such
/// as "II" or "1/4", stays as it is until the name itself changes. Only
/// then does it move to MOVEMENTNAME, the standard key. A name held only in
/// PART is rewritten there, so a reader of PART does not keep the old one.
/// Setting the number rewrites the comment the reader takes it from, under
/// the key it had, or adds a MOVEMENT; an MVIN keeps its total as written.
/// Clearing removes every comment the reader would take next, so a second
/// MOVEMENT, a PART or an MVIN does not come forward. A number left alone
/// that would read differently once the name moved is written back where
/// the reader now looks.
fn apply_vorbis_movement(comments: &mut VorbisComments, name: &Change<String>, number: &Change<u32>) {
    if name.is_keep() && number.is_keep() {
        return;
    }
    let kept_number = movement_places(comments).0.movement_index().map(u32::from);
    let name = match name {
        Change::Keep => None,
        Change::Set(value) => Some(Some(value.trim().to_string()).filter(|value| !value.is_empty())),
        Change::Clear => Some(None),
    };
    match name {
        None => {},
        Some(Some(value)) => {
            let places = movement_places(comments).1;
            match (places.name_at(), places.part) {
                (Some(at), _) => replace_comment(comments, at, Some(("MOVEMENTNAME".to_string(), value))),
                (None, Some(at)) => {
                    let key = comments.items().nth(at).map_or_else(|| "PART".to_string(), |(key, _)| key.to_string());
                    replace_comment(comments, at, Some((key, value)));
                },
                (None, None) => comments.push("MOVEMENTNAME".to_string(), value),
            }
        },
        Some(None) => {
            while let Some(at) = movement_places(comments).1.shown_name_at() {
                replace_comment(comments, at, None);
            }
        },
    }
    let wanted = match number {
        Change::Keep => kept_number,
        Change::Set(number) => Some(*number),
        Change::Clear => None,
    };
    let (said, places) = movement_places(comments);
    if said.movement_index().map(u32::from) == wanted {
        return;
    }
    match wanted {
        Some(number) => match places.number_at(&said) {
            Some(at) => set_comment_number(comments, at, Some(number)),
            None => comments.push("MOVEMENT".to_string(), number.to_string()),
        },
        // Each turn takes a number away from one comment, so it ends.
        None => loop {
            let (said, places) = movement_places(comments);
            match places.number_at(&said) {
                Some(at) => set_comment_number(comments, at, None),
                None => break,
            }
        },
    }
}

/// Applies classical fields to Vorbis comments before saving.
///
/// The movement goes under the standard keys: MOVEMENTNAME holds its name,
/// MOVEMENT its number and MOVEMENTTOTAL the count; see
/// `apply_vorbis_movement` for what an edit touches.
pub(super) fn apply_vorbis(comments: &mut VorbisComments, changes: &FileChanges) {
    set_vorbis_text(comments, "SECTION", &changes.section);
    apply_vorbis_movement(comments, &changes.movement, &changes.movement_number);
    if !changes.movement_total.is_keep() {
        remove_vorbis(comments, "MOVEMENT_TOTAL");
        let total = match changes.movement_total {
            Change::Set(total) => Some(total),
            _ => None,
        };
        set_pair_totals(comments, total);
    }
    set_vorbis_number(comments, "MOVEMENTTOTAL", &changes.movement_total);
    set_vorbis_text(comments, "WORK_TYPE", &changes.work_type);
    set_vorbis_text(comments, "OPUS", &changes.opus);
    set_vorbis_text(comments, "MUSICBRAINZ_WORKID", &changes.musicbrainz_work_id);
    set_vorbis_text(comments, "MUSICBRAINZ_RECORDING_WORK_ID", &changes.musicbrainz_recording_work_id);
    set_vorbis_list(comments, "COMPOSERSORT", &changes.composer_sort);
    set_vorbis_list(comments, "MUSICBRAINZ_COMPOSERID", &changes.musicbrainz_composer_ids);
    set_vorbis_list(comments, "ALBUM_COMPOSER", &changes.album_composers);
    set_vorbis_list(comments, "LYRICIST", &changes.lyricists);
    set_vorbis_list(comments, "ARRANGER", &changes.arrangers);
    set_vorbis_list(comments, "CONDUCTOR", &changes.conductors);
    set_vorbis_list(comments, "ORCHESTRA", &changes.orchestras);
    set_vorbis_list(comments, "ENSEMBLE", &changes.ensembles);
    set_vorbis_list(comments, "CHOIR", &changes.choirs);
}

fn remove_id3_user_text(id3: &mut Id3v2Tag, description: &str) {
    id3.retain(|frame| match frame {
        Frame::UserText(user_text) => !user_text.description.eq_ignore_ascii_case(description),
        _ => true,
    });
}

fn set_id3_user_text(id3: &mut Id3v2Tag, description: &str, change: &Change<String>) {
    if change.is_keep() {
        return;
    }
    remove_id3_user_text(id3, description);
    if let Change::Set(value) = change {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            id3.insert_user_text(description.to_string(), trimmed.to_string());
        }
    }
}

fn set_id3_user_list(id3: &mut Id3v2Tag, description: &str, change: &Change<Vec<String>>) {
    if change.is_keep() {
        return;
    }
    remove_id3_user_text(id3, description);
    if let Change::Set(values) = change {
        let joined: Vec<&str> = values.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect();
        if !joined.is_empty() {
            id3.insert_user_text(description.to_string(), joined.join("\0"));
        }
    }
}

fn set_id3_text_list(id3: &mut Id3v2Tag, frame_id: &'static str, change: &Change<Vec<String>>) {
    if change.is_keep() {
        return;
    }
    let id = FrameId::Valid(frame_id.into());
    id3.retain(|frame| frame.id() != &id);
    if let Change::Set(values) = change {
        let joined: Vec<&str> = values.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect();
        if !joined.is_empty() {
            let content = joined.join("\0");
            id3.insert(Frame::Text(TextInformationFrame::new(id, TextEncoding::UTF8, content)));
        }
    }
}

fn set_id3_text(id3: &mut Id3v2Tag, frame_id: &'static str, change: &Change<String>) {
    if change.is_keep() {
        return;
    }
    let id = FrameId::Valid(frame_id.into());
    id3.retain(|frame| frame.id() != &id);
    if let Change::Set(value) = change {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            id3.insert(Frame::Text(TextInformationFrame::new(id, TextEncoding::UTF8, trimmed.to_string())));
        }
    }
}

/// TIPL and TMCL, the lists of people and their roles.
fn people_list(list: &KeyValueFrame<'_>) -> bool {
    matches!(list.id().as_str(), "TIPL" | "TMCL")
}

/// The arrangers to write with their roles, in the order given. One who was
/// in the file keeps every arranger role it had there, "orchestrator" or
/// "vocal arranger". A name the file has only in another case is the same
/// person, as it is in the editor, and is written as given. One who is new is
/// an "arranger".
fn id3_arranger_pairs(id3: &Id3v2Tag, change: &Change<Vec<String>>) -> Vec<(String, String)> {
    let Change::Set(values) = change else { return Vec::new() };
    let mut before: Vec<(&str, &str)> = Vec::new();
    for frame in id3 {
        let Frame::KeyValue(list) = frame else { continue };
        if !people_list(list) {
            continue;
        }
        for (role, person) in list.key_value_pairs.iter() {
            let pair = (role.as_ref(), person.trim());
            if crate::native::is_arranger_role(role) && !before.contains(&pair) {
                before.push(pair);
            }
        }
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for name in values.iter().map(|value| value.trim()).filter(|value| !value.is_empty()) {
        if pairs.iter().any(|(_, written)| written == name) {
            continue;
        }
        let mut roles: Vec<&str> = before.iter().filter(|(_, person)| *person == name).map(|(role, _)| *role).collect();
        if roles.is_empty() {
            let lower = name.to_lowercase();
            for (role, person) in &before {
                if person.to_lowercase() == lower && !roles.contains(role) {
                    roles.push(role);
                }
            }
        }
        if roles.is_empty() {
            roles.push("arranger");
        }
        pairs.extend(roles.into_iter().map(|role| (role.to_string(), name.to_string())));
    }
    pairs
}

/// Arrangers go in the involved people list, TIPL: TPE4 is the remixer and
/// is left alone. The list's other roles stay, and the arrangers the reader
/// takes are replaced by the ones given, each with the role it had. A list
/// that changes is written in UTF-8: one read from Latin-1 keeps that
/// encoding, and a name outside Latin-1 fails the save (lofty's
/// key_value_frame.rs:142-153 with lossy encoding off).
fn set_id3_arrangers(id3: &mut Id3v2Tag, change: &Change<Vec<String>>) {
    if change.is_keep() {
        return;
    }
    let mut added: Vec<(Cow<'static, str>, Cow<'static, str>)> =
        id3_arranger_pairs(id3, change).into_iter().map(|(role, person)| (Cow::Owned(role), Cow::Owned(person))).collect();
    id3.retain_mut(|frame| {
        let Frame::KeyValue(list) = frame else { return true };
        if !people_list(list) {
            return true;
        }
        let involved = list.id().as_str() == "TIPL";
        let pairs = list.key_value_pairs.to_mut();
        let before = pairs.len();
        pairs.retain(|(role, _)| !crate::native::is_arranger_role(role));
        let mut changed = pairs.len() != before;
        if involved && !added.is_empty() {
            pairs.append(&mut added);
            changed = true;
        }
        let kept = !pairs.is_empty();
        if changed {
            list.encoding = TextEncoding::UTF8;
        }
        kept
    });
    if !added.is_empty() {
        id3.insert(Frame::KeyValue(KeyValueFrame::new(FrameId::Valid("TIPL".into()), TextEncoding::UTF8, added)));
    }
}

/// Applies classical fields to an ID3v2 tag before saving.
/// `previous_movement_index` preserves the untouched half of `MVIN` when only one of
/// `movement_number` or `movement_total` changes.
pub(super) fn apply_id3(id3: &mut Id3v2Tag, changes: &FileChanges, previous_movement_index: Option<&str>) {
    set_id3_user_text(id3, "SECTION", &changes.section);
    set_id3_text(id3, "MVNM", &changes.movement);
    if !changes.movement_number.is_keep() || !changes.movement_total.is_keep() {
        let movement_index_id = FrameId::Valid("MVIN".into());
        let existing = previous_movement_index.map(str::to_string).or_else(|| id3.get_text(&movement_index_id).map(str::to_string));
        let (old_num, old_total) = match existing.as_deref() {
            Some(text) => match text.trim().split_once('/') {
                Some((n, t)) => (n.trim().parse::<u32>().ok().filter(|v| *v > 0), t.trim().parse::<u32>().ok().filter(|v| *v > 0)),
                None => (text.trim().parse::<u32>().ok().filter(|v| *v > 0), None),
            },
            None => (None, None),
        };
        let num = match changes.movement_number {
            Change::Keep => old_num,
            Change::Set(n) => Some(n),
            Change::Clear => None,
        };
        let total = match changes.movement_total {
            Change::Keep => old_total,
            Change::Set(t) => Some(t),
            Change::Clear => None,
        };
        id3.retain(|frame| frame.id() != &movement_index_id);
        let formatted = match (num, total) {
            (Some(n), Some(t)) => Some(format!("{n}/{t}")),
            (Some(n), None) => Some(n.to_string()),
            (None, Some(t)) => Some(format!("0/{t}")),
            (None, None) => None,
        };
        if let Some(value) = formatted {
            id3.insert(Frame::Text(TextInformationFrame::new(movement_index_id, TextEncoding::UTF8, value)));
        }
    }
    set_id3_user_text(id3, "WORK_TYPE", &changes.work_type);
    set_id3_user_text(id3, "OPUS", &changes.opus);
    set_id3_user_text(id3, "MusicBrainz Work Id", &changes.musicbrainz_work_id);
    set_id3_user_text(id3, "MusicBrainz Recording Work Id", &changes.musicbrainz_recording_work_id);
    set_id3_text_list(id3, "TSOC", &changes.composer_sort);
    set_id3_user_list(id3, "MusicBrainz Composer Id", &changes.musicbrainz_composer_ids);
    set_id3_user_list(id3, "ALBUM_COMPOSER", &changes.album_composers);
    set_id3_text_list(id3, "TEXT", &changes.lyricists);
    set_id3_arrangers(id3, &changes.arrangers);
    set_id3_text_list(id3, "TPE3", &changes.conductors);
    set_id3_user_list(id3, "ORCHESTRA", &changes.orchestras);
    set_id3_user_list(id3, "ENSEMBLE", &changes.ensembles);
    set_id3_user_list(id3, "CHOIR", &changes.choirs);
}

fn freeform_ident(name: &'static str) -> AtomIdent<'static> {
    AtomIdent::Freeform { mean: "com.apple.iTunes".into(), name: name.into() }
}

/// Whether an atom in the list is the one `ident` names. A freeform name
/// matches in any case: another tagger writes "Arranger" where Chilpa
/// writes "ARRANGER", and the reader takes both.
fn same_atom(found: &AtomIdent<'_>, ident: &AtomIdent<'_>) -> bool {
    match (found, ident) {
        (AtomIdent::Freeform { mean, name }, AtomIdent::Freeform { mean: wanted_mean, name: wanted_name }) => {
            mean.eq_ignore_ascii_case(wanted_mean) && name.eq_ignore_ascii_case(wanted_name)
        }
        _ => found == ident,
    }
}

/// Takes every atom `ident` names out of the list, and returns the
/// identity the new value goes under: the one the file had, so a freeform
/// name keeps its case and is not written twice.
fn take_atoms(ilst: &mut Ilst, ident: AtomIdent<'static>) -> AtomIdent<'static> {
    let had = (&*ilst).into_iter().map(|atom| atom.ident()).find(|found| same_atom(found, &ident)).map(|found| found.clone().into_owned());
    ilst.retain(|atom| !same_atom(atom.ident(), &ident));
    had.unwrap_or(ident)
}

fn set_mp4_text(ilst: &mut Ilst, ident: AtomIdent<'static>, change: &Change<String>) {
    if change.is_keep() {
        return;
    }
    let ident = take_atoms(ilst, ident);
    if let Change::Set(value) = change {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            ilst.insert(Atom::new(ident, AtomData::UTF8(trimmed.to_string())));
        }
    }
}

fn set_mp4_list(ilst: &mut Ilst, ident: AtomIdent<'static>, change: &Change<Vec<String>>) {
    if change.is_keep() {
        return;
    }
    let ident = take_atoms(ilst, ident);
    if let Change::Set(values) = change {
        let data: Vec<AtomData> = values
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(|v| AtomData::UTF8(v.to_string()))
            .collect();
        if let Some(atom) = Atom::from_collection(ident, data) {
            ilst.insert(atom);
        }
    }
}

fn set_mp4_number(ilst: &mut Ilst, ident: AtomIdent<'static>, change: &Change<u32>) {
    if change.is_keep() {
        return;
    }
    let ident = take_atoms(ilst, ident);
    if let Change::Set(number) = change {
        if let Ok(value) = i32::try_from(*number) {
            ilst.insert(Atom::new(ident, AtomData::SignedInteger(value)));
        }
    }
}

/// Applies and writes classical fields for an MP4 file.
pub(super) fn write_mp4(copy: &Path, changes: &FileChanges, write: WriteOptions) -> Result<(), String> {
    let mut reader = std::fs::File::open(copy).map_err(|e| e.to_string())?;
    let kind = lofty::probe::Probe::open(copy)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .file_type();
    if kind != Some(FileType::Mp4) {
        return Ok(());
    }
    // The ilst is saved whole, so it is read whole: without its cover art,
    // the save would write it back without the `covr` atom.
    let mut ilst = Mp4File::read_from(&mut reader, lofty::config::ParseOptions::new().read_properties(false).read_cover_art(true))
        .map_err(|e| e.to_string())?
        .remove_ilst()
        .unwrap_or_default();
    drop(reader);

    set_mp4_text(&mut ilst, freeform_ident("SECTION"), &changes.section);
    set_mp4_text(&mut ilst, AtomIdent::Fourcc(*b"\xa9mvn"), &changes.movement);
    set_mp4_number(&mut ilst, AtomIdent::Fourcc(*b"\xa9mvi"), &changes.movement_number);
    set_mp4_number(&mut ilst, AtomIdent::Fourcc(*b"\xa9mvc"), &changes.movement_total);
    set_mp4_text(&mut ilst, freeform_ident("WORK_TYPE"), &changes.work_type);
    set_mp4_text(&mut ilst, freeform_ident("OPUS"), &changes.opus);
    set_mp4_text(&mut ilst, freeform_ident("MusicBrainz Work Id"), &changes.musicbrainz_work_id);
    set_mp4_text(&mut ilst, freeform_ident("MusicBrainz Recording Work Id"), &changes.musicbrainz_recording_work_id);
    set_mp4_list(&mut ilst, AtomIdent::Fourcc(*b"soco"), &changes.composer_sort);
    set_mp4_list(&mut ilst, freeform_ident("MusicBrainz Composer Id"), &changes.musicbrainz_composer_ids);
    set_mp4_list(&mut ilst, freeform_ident("ALBUM_COMPOSER"), &changes.album_composers);
    set_mp4_list(&mut ilst, freeform_ident("LYRICIST"), &changes.lyricists);
    set_mp4_list(&mut ilst, freeform_ident("ARRANGER"), &changes.arrangers);
    set_mp4_list(&mut ilst, freeform_ident("CONDUCTOR"), &changes.conductors);
    set_mp4_list(&mut ilst, freeform_ident("ORCHESTRA"), &changes.orchestras);
    set_mp4_list(&mut ilst, freeform_ident("ENSEMBLE"), &changes.ensembles);
    set_mp4_list(&mut ilst, freeform_ident("CHOIR"), &changes.choirs);

    ilst.save_to_path(copy, write).map_err(|e| e.to_string())
}
