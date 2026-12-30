//! Native tag fields that lofty's generic `Tag` drops or conflates.
//!
//! Reads Vorbis comments, ID3v2 frames (`TXXX`, `TSOC`, `TEXT`,
//! `MVNM`, `MVIN`, `TCOM`, `TPE3`, `TIT1`, `TIPL`/`TMCL`), and MP4 `ilst`
//! atoms (`----:com.apple.iTunes:*`, `©wrk`, `©mvn`, `©mvi`, `©mvc`, `©wrt`,
//! `©grp`, `soco`) without loading audio properties or cover art.

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, Id3v2Tag};
use lofty::iff::aiff::AiffFile;
use lofty::iff::wav::WavFile;
use lofty::mp4::{AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, SpeexFile, VorbisFile};
use lofty::prelude::ItemKey;
use lofty::probe::Probe;
use lofty::tag::Tag;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

/// Extra fields read directly from the container's native tag layer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Extras {
    pub overall_work: Option<String>,
    pub work: Option<String>,
    pub section: Option<String>,
    pub grouping: Option<String>,
    pub movement_name: Option<String>,
    pub movement_text: Option<String>,
    pub part: Option<String>,
    /// The number under a key that holds only one: MOVEMENTNUMBER, MVIN,
    /// the MP4 atom.
    pub movement_number: Option<u16>,
    /// A MOVEMENT that is a number, the standard Vorbis place for it.
    pub numeric_movement: Option<u16>,
    pub movement_total: Option<u16>,
    pub work_type: Option<String>,
    pub opus: Option<String>,
    pub musicbrainz_work_id: Option<String>,
    pub musicbrainz_recording_work_id: Option<String>,
    pub composer_sort: Vec<String>,
    pub musicbrainz_composer_ids: Vec<String>,
    pub album_composers: Vec<String>,
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
    pub conductors: Vec<String>,
    pub orchestras: Vec<String>,
    pub ensembles: Vec<String>,
    pub choirs: Vec<String>,
    pub performers: Vec<String>,
    pub explicit: Option<bool>,
}

impl Extras {
    /// The movement's number. In Vorbis comments a numeric MOVEMENT is the
    /// standard place, and it wins. MOVEMENTNUMBER wins only beside a
    /// MOVEMENT that is not a number: a writer that put the name under
    /// MOVEMENT put the number under MOVEMENTNUMBER, and a numeric MOVEMENT
    /// beside them is older.
    pub fn movement_index(&self) -> Option<u16> {
        if self.movement_text.is_some() {
            self.movement_number.or(self.numeric_movement)
        } else {
            self.numeric_movement.or(self.movement_number)
        }
    }
}

/// Resolved 3-level work hierarchy for a track.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkLevels {
    pub work: Option<String>,
    pub section: Option<String>,
    pub movement: Option<String>,
    pub movement_number: Option<u16>,
    pub movement_total: Option<u16>,
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_string());
    }
}

fn set_first(slot: &mut Option<String>, value: &str) {
    if slot.is_some() {
        return;
    }
    let trimmed = value.trim();
    if !trimmed.is_empty() {
        *slot = Some(trimmed.to_string());
    }
}

fn parse_pos_u16(text: &str) -> Option<u16> {
    let value: u16 = text.trim().parse().ok()?;
    (value > 0).then_some(value)
}

pub(crate) fn parse_index_pair(text: &str) -> (Option<u16>, Option<u16>) {
    let trimmed = text.trim();
    if let Some((num, total)) = trimmed.split_once('/') {
        (parse_pos_u16(num), parse_pos_u16(total))
    } else {
        (parse_pos_u16(trimmed), None)
    }
}

pub(crate) fn apply_field(extras: &mut Extras, key: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    match key.to_ascii_uppercase().as_str() {
        "OVERALL_WORK" | "OVERALLWORK" => set_first(&mut extras.overall_work, trimmed),
        "WORK" => set_first(&mut extras.work, trimmed),
        "SECTION" => set_first(&mut extras.section, trimmed),
        "GROUPING" | "CONTENTGROUP" | "TIT1" => set_first(&mut extras.grouping, trimmed),
        "MOVEMENTNAME" | "MVNM" => set_first(&mut extras.movement_name, trimmed),
        // The standard says MOVEMENT is the number and MOVEMENTNAME the
        // name; a MOVEMENT that is not a number is taken as the name.
        "MOVEMENT" => {
            if let Some(n) = parse_pos_u16(trimmed) {
                if extras.numeric_movement.is_none() {
                    extras.numeric_movement = Some(n);
                }
            } else {
                set_first(&mut extras.movement_text, trimmed);
            }
        }
        "MOVEMENTNUMBER" | "MOVEMENT_NUMBER" => {
            if extras.movement_number.is_none() {
                extras.movement_number = parse_pos_u16(trimmed);
            }
        }
        "MOVEMENTTOTAL" | "MOVEMENT_TOTAL" => {
            if extras.movement_total.is_none() {
                extras.movement_total = parse_pos_u16(trimmed);
            }
        }
        "MVIN" => {
            let (num, total) = parse_index_pair(trimmed);
            if extras.movement_number.is_none() {
                extras.movement_number = num;
            }
            if extras.movement_total.is_none() {
                extras.movement_total = total;
            }
        }
        "PART" => set_first(&mut extras.part, trimmed),
        "WORK_TYPE" | "WORKTYPE" => set_first(&mut extras.work_type, trimmed),
        "OPUS" => set_first(&mut extras.opus, trimmed),
        "MUSICBRAINZ_WORKID" | "MUSICBRAINZ WORK ID" => {
            set_first(&mut extras.musicbrainz_work_id, trimmed)
        }
        "MUSICBRAINZ_RECORDING_WORK_ID" | "MUSICBRAINZ RECORDING WORK ID" => {
            set_first(&mut extras.musicbrainz_recording_work_id, trimmed)
        }
        "COMPOSERSORT" | "COMPOSER_SORT" | "TSOC" => push_unique(&mut extras.composer_sort, trimmed),
        "MUSICBRAINZ_COMPOSERID" | "MUSICBRAINZ COMPOSER ID" => {
            push_unique(&mut extras.musicbrainz_composer_ids, trimmed)
        }
        "ALBUM_COMPOSER" | "ALBUMCOMPOSER" | "ALBUM COMPOSER" => {
            push_unique(&mut extras.album_composers, trimmed)
        }
        "LYRICIST" | "TEXT" => push_unique(&mut extras.lyricists, trimmed),
        "ARRANGER" => push_unique(&mut extras.arrangers, trimmed),
        "CONDUCTOR" | "TPE3" => push_unique(&mut extras.conductors, trimmed),
        "ORCHESTRA" => push_unique(&mut extras.orchestras, trimmed),
        "ENSEMBLE" => push_unique(&mut extras.ensembles, trimmed),
        "CHOIR" | "CHORUS" => push_unique(&mut extras.choirs, trimmed),
        "PERFORMER" => push_unique(&mut extras.performers, trimmed),
        "ITUNESADVISORY" => {
            if extras.explicit.is_none() {
                extras.explicit = crate::advisory(trimmed);
            }
        }
        _ => {}
    }
}

pub(crate) fn from_vorbis(comments: &VorbisComments) -> Extras {
    let mut extras = Extras::default();
    for (key, value) in comments.items() {
        apply_field(&mut extras, key, value);
    }
    extras
}

/// Whether a role in ID3's involved people list names an arranger. TPE4 is
/// the remixer, never an arranger.
pub(crate) fn is_arranger_role(role: &str) -> bool {
    matches!(role.trim().to_ascii_lowercase().as_str(), "arranger" | "instrument arranger" | "vocal arranger" | "orchestrator")
}

pub(crate) fn from_id3v2(tag: &Id3v2Tag) -> Extras {
    let mut extras = Extras::default();
    for frame in tag {
        match frame {
            Frame::UserText(user_text) => {
                for part in user_text.content.split('\0') {
                    apply_field(&mut extras, &user_text.description, part);
                }
            }
            Frame::Text(text) => {
                let id = text.id().as_str();
                for part in text.value.split('\0') {
                    match id {
                        "TIT1" => set_first(&mut extras.grouping, part),
                        "TSOC" => push_unique(&mut extras.composer_sort, part),
                        "TEXT" => push_unique(&mut extras.lyricists, part),
                        "TPE3" => push_unique(&mut extras.conductors, part),
                        "MVNM" => set_first(&mut extras.movement_name, part),
                        "MVIN" => apply_field(&mut extras, "MVIN", part),
                        _ => {}
                    }
                }
            }
            Frame::KeyValue(pairs) => {
                let id = pairs.id().as_str();
                if matches!(id, "TIPL" | "TMCL" | "IPLS") {
                    for (role, person) in pairs.key_value_pairs.iter() {
                        let person = person.trim();
                        if person.is_empty() {
                            continue;
                        }
                        match role.trim().to_ascii_lowercase().as_str() {
                            role if is_arranger_role(role) => push_unique(&mut extras.arrangers, person),
                            "lyricist" => push_unique(&mut extras.lyricists, person),
                            other => {
                                if let Some(kind) = crate::role_of(other) {
                                    match kind {
                                        "conductor" => push_unique(&mut extras.conductors, person),
                                        "orchestra" => push_unique(&mut extras.orchestras, person),
                                        "ensemble" => push_unique(&mut extras.ensembles, person),
                                        "choir" => push_unique(&mut extras.choirs, person),
                                        _ => push_unique(&mut extras.performers, &format!("{person} ({})", role.trim())),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    extras
}

pub(crate) fn from_mp4(ilst: &Ilst) -> Extras {
    let mut extras = Extras::default();
    for atom in ilst {
        let ident = atom.ident();
        for data in atom.data() {
            match (ident, data) {
                (AtomIdent::Fourcc(fourcc), AtomData::UTF8(s) | AtomData::UTF16(s)) => {
                    match fourcc {
                        b"\xa9wrk" => set_first(&mut extras.work, s),
                        b"\xa9mvn" => set_first(&mut extras.movement_name, s),
                        b"\xa9grp" => set_first(&mut extras.grouping, s),
                        b"soco" => push_unique(&mut extras.composer_sort, s),
                        _ => {}
                    }
                }
                (AtomIdent::Fourcc([0xa9, b'm', b'v', b'i']), AtomData::SignedInteger(n)) if *n > 0 => {
                    if let Ok(v) = u16::try_from(*n) {
                        if extras.movement_number.is_none() {
                            extras.movement_number = Some(v);
                        }
                    }
                }
                (AtomIdent::Fourcc([0xa9, b'm', b'v', b'c']), AtomData::SignedInteger(n)) if *n > 0 => {
                    if let Ok(v) = u16::try_from(*n) {
                        if extras.movement_total.is_none() {
                            extras.movement_total = Some(v);
                        }
                    }
                }
                (AtomIdent::Freeform { mean, name }, AtomData::UTF8(s) | AtomData::UTF16(s))
                    if mean.eq_ignore_ascii_case("com.apple.iTunes") =>
                {
                    apply_field(&mut extras, name, s);
                }
                _ => {}
            }
        }
    }
    extras
}

/// Tag, native extras, and audio properties extracted in a single file pass.
pub(crate) struct OpenedOnce {
    pub tag: Option<Tag>,
    pub extras: Extras,
    pub duration: Duration,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub bitrate_kbps: Option<u32>,
}

fn finish_tagged(mut file: TaggedFile, extras: Extras) -> OpenedOnce {
    let properties = file.properties();
    let (duration, sample_rate_hz, bit_depth, channels, bitrate_kbps) = (
        properties.duration(),
        properties.sample_rate(),
        properties.bit_depth(),
        properties.channels(),
        properties.audio_bitrate(),
    );
    let primary = file.primary_tag_type();
    let tag = file.remove(primary).or_else(|| {
        let first = file.first_tag()?.tag_type();
        file.remove(first)
    });
    OpenedOnce { tag, extras, duration, sample_rate_hz, bit_depth, channels, bitrate_kbps }
}

fn read_concrete<R: std::io::Read + std::io::Seek>(
    mut reader: R,
    kind: FileType,
    options: ParseOptions,
) -> Result<(TaggedFile, Extras), crate::TagError> {
    match kind {
        FileType::Flac => {
            let file = FlacFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = file
                .vorbis_comments()
                .map(from_vorbis)
                .or_else(|| file.id3v2().map(from_id3v2))
                .unwrap_or_default();
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Vorbis => {
            let file = VorbisFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = from_vorbis(file.vorbis_comments());
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Opus => {
            let file = OpusFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = from_vorbis(file.vorbis_comments());
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Speex => {
            let file = SpeexFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = from_vorbis(file.vorbis_comments());
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Mpeg => {
            let file = MpegFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = file.id3v2().map(from_id3v2).unwrap_or_default();
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Aiff => {
            let file = AiffFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = file.id3v2().map(from_id3v2).unwrap_or_default();
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Wav => {
            let file = WavFile::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = file.id3v2().map(from_id3v2).unwrap_or_default();
            Ok((TaggedFile::from(file), extras))
        }
        FileType::Mp4 => {
            let file = Mp4File::read_from(&mut reader, options).map_err(|e| failed(&e))?;
            let extras = file.ilst().map(from_mp4).unwrap_or_default();
            Ok((TaggedFile::from(file), extras))
        }
        other => {
            let tagged = Probe::new(reader)
                .set_file_type(other)
                .options(options)
                .read()
                .map_err(|e| failed(&e))?;
            Ok((tagged, Extras::default()))
        }
    }
}

/// The error of a read that failed. An `io::Error` among its sources keeps
/// its kind (`TagError::Open`) unless it is a format error
/// (`TagError::is_io`): a disk, a share or a permission that said no is not
/// a file that is not audio. lofty keeps the `io::Error` a read gave as the
/// `source()` of its `FileParseError` (lofty 0.25.4, `src/error.rs:78-91`),
/// and `Probe::guess_file_type` returns it as it is (`src/probe.rs:306`).
fn failed(error: &(dyn std::error::Error + 'static)) -> crate::TagError {
    let mut cause = Some(error);
    while let Some(error_here) = cause {
        if let Some(io) = error_here.downcast_ref::<std::io::Error>() {
            let open = crate::TagError::Open(std::io::Error::new(io.kind(), io.to_string()));
            if open.is_io() {
                return open;
            }
            break;
        }
        cause = error_here.source();
    }
    crate::TagError::Unreadable(error.to_string())
}

/// Opens and parses a file once, returning both the generic `Tag` and native
/// classical extras from the same concrete lofty object.
pub(crate) fn open_once(
    path: &Path,
    read_properties: bool,
    read_cover_art: bool,
) -> Result<(TaggedFile, Extras), crate::TagError> {
    let parse = |mode: ParsingMode| -> Result<(TaggedFile, Extras), crate::TagError> {
        let probe = Probe::open(path).map_err(|e| failed(&e))?.guess_file_type().map_err(|e| failed(&e))?;
        let options = ParseOptions::new()
            .read_properties(read_properties)
            .read_cover_art(read_cover_art)
            .parsing_mode(mode);
        let Some(kind) = probe.file_type() else {
            let tagged = probe.options(options).read().map_err(|e| failed(&e))?;
            return Ok((tagged, Extras::default()));
        };
        read_concrete(probe.into_inner(), kind, options)
    };
    match parse(ParsingMode::BestAttempt) {
        // Read again only what was read and not understood: on a share that
        // does not answer, every try waits as long as the mount allows.
        Err(error) if error.is_io() => Err(error),
        Err(_) => parse(ParsingMode::Relaxed),
        read => read,
    }
}

/// Opens a file once and takes its primary (or first) tag and properties.
pub(crate) fn read_once(
    path: &Path,
    read_properties: bool,
    read_cover_art: bool,
) -> Result<OpenedOnce, crate::TagError> {
    let (tagged, extras) = open_once(path, read_properties, read_cover_art)?;
    Ok(finish_tagged(tagged, extras))
}

/// Parses standalone ID3v2 tag bytes once, returning both the generic `Tag`
/// and native classical extras.
pub(crate) fn open_id3_once(bytes: &[u8]) -> Option<(Tag, Extras)> {
    let parse = |mode: ParsingMode| {
        let options = ParseOptions::new().read_properties(false).parsing_mode(mode);
        let file = MpegFile::read_from(&mut Cursor::new(bytes), options).ok()?;
        let extras = file.id3v2().map(from_id3v2).unwrap_or_default();
        let mut tagged = TaggedFile::from(file);
        let primary = tagged.primary_tag_type();
        let tag = tagged.remove(primary).or_else(|| {
            let first = tagged.first_tag()?.tag_type();
            tagged.remove(first)
        })?;
        Some((tag, extras))
    };
    parse(ParsingMode::BestAttempt).or_else(|| parse(ParsingMode::Relaxed))
}

/// Resolves the 3-level work hierarchy (`Work -> Section -> Movement`)
/// across SongKong/MinimServer, Roon, Lyrion/iTunes, and #95 conventions.
pub(crate) fn resolve_work(tag: &Tag, extras: &Extras) -> WorkLevels {
    let non_empty = |value: Option<&str>| {
        value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    };
    let distinct = |a: &str, b: &str| !a.eq_ignore_ascii_case(b);

    let overall_work = extras.overall_work.clone();
    let raw_work = extras.work.clone().or_else(|| non_empty(tag.get_string(ItemKey::Work)));
    let raw_section = extras.section.clone();
    let grouping = extras.grouping.clone().or_else(|| non_empty(tag.get_string(ItemKey::ContentGroup)));

    // Vorbis maps MOVEMENT -> MovementNumber in lofty, so only trust the
    // generic Movement key when native extras did not classify it as numeric.
    let generic_movement = non_empty(tag.get_string(ItemKey::Movement));
    let movement = extras
        .movement_name
        .clone()
        .or_else(|| extras.movement_text.clone())
        .or(generic_movement)
        .or_else(|| extras.part.clone());

    let movement_number = extras
        .movement_index()
        .or_else(|| tag.get_string(ItemKey::MovementNumber).and_then(parse_pos_u16));
    let movement_total = extras
        .movement_total
        .or_else(|| tag.get_string(ItemKey::MovementTotal).and_then(parse_pos_u16));
    let has_movement = movement.is_some() || movement_number.is_some();

    let (work, section) = match (overall_work, raw_work, raw_section) {
        // SongKong / MinimServer: OVERALL_WORK + distinct WORK -> Work / Section.
        (Some(overall), Some(inner), _) if distinct(&overall, &inner) => (Some(overall), Some(inner)),
        // OVERALL_WORK alone (or identical to WORK).
        (Some(overall), _, section) => (Some(overall), section),
        // Roon / standard: WORK + SECTION.
        (None, Some(work), Some(section)) if distinct(&work, &section) => (Some(work), Some(section)),
        // Lyrion / iTunes: WORK + distinct GROUPING/TIT1 with movement/part present.
        (None, Some(work), None) => {
            let section = grouping
                .filter(|g| has_movement && distinct(&work, g));
            (Some(work), section)
        }
        // Duplicate SECTION equal to WORK collapses to 2 levels.
        (None, Some(work), Some(_)) => (Some(work), None),
        // Existing #95 fallback: ContentGroup fills work when movement is present.
        (None, None, section) => {
            let work = has_movement.then_some(grouping).flatten();
            (work, section)
        }
    };

    WorkLevels { work, section, movement, movement_number, movement_total }
}

/// Merges generic tag strings with native extras, preserving order and deduplicating.
pub(crate) fn merge_strings(tag: &Tag, key: ItemKey, extra: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for value in tag.get_strings(key) {
        push_unique(&mut out, value);
    }
    for value in extra {
        push_unique(&mut out, value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::tag::TagType;

    #[test]
    fn polyglot_work_hierarchies_resolve_to_three_levels() {
        // OVERALL_WORK + WORK + PART.
        let mut overall = VorbisComments::default();
        overall.push("OVERALL_WORK".into(), "The Marriage of Figaro, K. 492".into());
        overall.push("WORK".into(), "Act I".into());
        overall.push("PART".into(), "No. 1 Duettino: Cinque, dieci".into());
        let overall_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&overall));
        assert_eq!(overall_levels.work.as_deref(), Some("The Marriage of Figaro, K. 492"));
        assert_eq!(overall_levels.section.as_deref(), Some("Act I"));
        assert_eq!(overall_levels.movement.as_deref(), Some("No. 1 Duettino: Cinque, dieci"));

        // WORK + SECTION + MOVEMENTNAME + numeric MOVEMENT + MOVEMENTTOTAL.
        let mut sectioned = VorbisComments::default();
        sectioned.push("WORK".into(), "Don Giovanni, K. 527".into());
        sectioned.push("SECTION".into(), "Act II".into());
        sectioned.push("MOVEMENTNAME".into(), "Finale".into());
        sectioned.push("MOVEMENT".into(), "14".into());
        sectioned.push("MOVEMENTTOTAL".into(), "24".into());
        let section_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&sectioned));
        assert_eq!(section_levels.work.as_deref(), Some("Don Giovanni, K. 527"));
        assert_eq!(section_levels.section.as_deref(), Some("Act II"));
        assert_eq!(section_levels.movement.as_deref(), Some("Finale"));
        assert_eq!(section_levels.movement_number, Some(14));
        assert_eq!(section_levels.movement_total, Some(24));

        // The keys swapped: the name under MOVEMENT, the number under
        // MOVEMENTNUMBER, which wins over a numeric MOVEMENT before it.
        let mut swapped = VorbisComments::default();
        swapped.push("MOVEMENT".into(), "1".into());
        swapped.push("MOVEMENT".into(), "Finale".into());
        swapped.push("MOVEMENTNUMBER".into(), "14".into());
        let swapped_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&swapped));
        assert_eq!(swapped_levels.movement.as_deref(), Some("Finale"));
        assert_eq!(swapped_levels.movement_number, Some(14));

        // Both numbers and no name under MOVEMENT: the standard key wins.
        let mut both = VorbisComments::default();
        both.push("MOVEMENTNAME".into(), "Finale".into());
        both.push("MOVEMENTNUMBER".into(), "5".into());
        both.push("MOVEMENT".into(), "2".into());
        let both_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&both));
        assert_eq!(both_levels.movement.as_deref(), Some("Finale"));
        assert_eq!(both_levels.movement_number, Some(2), "a numeric MOVEMENT wins without a name under MOVEMENT");

        // WORK + distinct GROUPING + MOVEMENTNAME + numeric MOVEMENT.
        let mut grouped = VorbisComments::default();
        grouped.push("WORK".into(), "Messiah, HWV 56".into());
        grouped.push("GROUPING".into(), "Part I".into());
        grouped.push("MOVEMENTNAME".into(), "Ev'ry valley".into());
        grouped.push("MOVEMENT".into(), "3".into());
        let grouped_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&grouped));
        assert_eq!(grouped_levels.work.as_deref(), Some("Messiah, HWV 56"));
        assert_eq!(grouped_levels.section.as_deref(), Some("Part I"));
        assert_eq!(grouped_levels.movement.as_deref(), Some("Ev'ry valley"));
        assert_eq!(grouped_levels.movement_number, Some(3));

        // Two-level WORK + MOVEMENT without SECTION.
        let mut single = VorbisComments::default();
        single.push("WORK".into(), "Symphony No. 5, Op. 67".into());
        single.push("MOVEMENTNAME".into(), "Allegro con brio".into());
        let single_levels = resolve_work(&Tag::new(TagType::VorbisComments), &from_vorbis(&single));
        assert_eq!(single_levels.work.as_deref(), Some("Symphony No. 5, Op. 67"));
        assert_eq!(single_levels.section, None);
        assert_eq!(single_levels.movement.as_deref(), Some("Allegro con brio"));
    }

    #[test]
    fn vorbis_id3_and_mp4_native_extras_capture_loose_classical_fields() {
        let mut comments = VorbisComments::default();
        comments.push("ORCHESTRA".into(), "Berliner Philharmoniker".into());
        comments.push("ENSEMBLE".into(), "Emerson String Quartet".into());
        comments.push("CHOIR".into(), "Monteverdi Choir".into());
        comments.push("WORK_TYPE".into(), "Symphony".into());
        comments.push("OPUS".into(), "Op. 67".into());
        comments.push("MUSICBRAINZ_WORKID".into(), "11111111-1111-1111-1111-111111111111".into());
        comments.push("MUSICBRAINZ_RECORDING_WORK_ID".into(), "22222222-2222-2222-2222-222222222222".into());
        comments.push("COMPOSERSORT".into(), "Beethoven, Ludwig van".into());
        comments.push("MUSICBRAINZ_COMPOSERID".into(), "33333333-3333-3333-3333-333333333333".into());
        comments.push("ALBUM_COMPOSER".into(), "Ludwig van Beethoven".into());
        comments.push("LYRICIST".into(), "Friedrich Schiller".into());
        comments.push("ARRANGER".into(), "Franz Liszt".into());
        let parsed = from_vorbis(&comments);
        assert_eq!(parsed.orchestras, ["Berliner Philharmoniker"]);
        assert_eq!(parsed.ensembles, ["Emerson String Quartet"]);
        assert_eq!(parsed.choirs, ["Monteverdi Choir"]);
        assert_eq!(parsed.work_type.as_deref(), Some("Symphony"));
        assert_eq!(parsed.opus.as_deref(), Some("Op. 67"));
        assert_eq!(parsed.musicbrainz_work_id.as_deref(), Some("11111111-1111-1111-1111-111111111111"));
        assert_eq!(parsed.musicbrainz_recording_work_id.as_deref(), Some("22222222-2222-2222-2222-222222222222"));
        assert_eq!(parsed.composer_sort, ["Beethoven, Ludwig van"]);
        assert_eq!(parsed.musicbrainz_composer_ids, ["33333333-3333-3333-3333-333333333333"]);
        assert_eq!(parsed.album_composers, ["Ludwig van Beethoven"]);
        assert_eq!(parsed.lyricists, ["Friedrich Schiller"]);
        assert_eq!(parsed.arrangers, ["Franz Liszt"]);

        use lofty::id3::v2::{FrameId, KeyValueFrame, TextInformationFrame};
        use lofty::TextEncoding;
        use std::borrow::Cow;
        let mut id3 = Id3v2Tag::new();
        id3.insert_user_text("OVERALL_WORK".into(), "The Ring".into());
        id3.insert_user_text("WORK".into(), "Das Rheingold".into());
        id3.insert_user_text("ORCHESTRA".into(), "Bayreuther Festspielorchester\0Wiener Philharmoniker".into());
        id3.insert_user_text("CHOIR".into(), "Bayreuther Festspielchor".into());
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("MVNM".into()), TextEncoding::UTF8, "Entry of the Gods")));
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("MVIN".into()), TextEncoding::UTF8, "4/4")));
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TSOC".into()), TextEncoding::UTF8, "Wagner, Richard")));
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TPE3".into()), TextEncoding::UTF8, "Georg Solti")));
        id3.insert(Frame::KeyValue(KeyValueFrame::new(
            FrameId::Valid("TIPL".into()),
            TextEncoding::UTF8,
            vec![(Cow::Borrowed("arranger"), Cow::Borrowed("Felix Mottl"))],
        )));
        let id3_extras = from_id3v2(&id3);
        let levels = resolve_work(&Tag::new(TagType::Id3v2), &id3_extras);
        assert_eq!(levels.work.as_deref(), Some("The Ring"));
        assert_eq!(levels.section.as_deref(), Some("Das Rheingold"));
        assert_eq!(levels.movement.as_deref(), Some("Entry of the Gods"));
        assert_eq!((levels.movement_number, levels.movement_total), (Some(4), Some(4)));
        assert_eq!(id3_extras.orchestras, ["Bayreuther Festspielorchester", "Wiener Philharmoniker"]);
        assert_eq!(id3_extras.choirs, ["Bayreuther Festspielchor"]);
        assert_eq!(id3_extras.composer_sort, ["Wagner, Richard"]);
        assert_eq!(id3_extras.conductors, ["Georg Solti"]);
        assert_eq!(id3_extras.arrangers, ["Felix Mottl"]);

        use lofty::mp4::Atom;
        let mut ilst = Ilst::new();
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"\xa9wrk"), AtomData::UTF8("Messiah".into())));
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"\xa9mvn"), AtomData::UTF8("Hallelujah".into())));
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"\xa9mvi"), AtomData::SignedInteger(44)));
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"\xa9mvc"), AtomData::SignedInteger(53)));
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"\xa9grp"), AtomData::UTF8("Part II".into())));
        ilst.insert(Atom::new(AtomIdent::Freeform { mean: "com.apple.iTunes".into(), name: "ENSEMBLE".into() }, AtomData::UTF8("The English Concert".into())));
        let mp4_extras = from_mp4(&ilst);
        let mp4_levels = resolve_work(&Tag::new(TagType::Mp4Ilst), &mp4_extras);
        assert_eq!(mp4_levels.work.as_deref(), Some("Messiah"));
        assert_eq!(mp4_levels.section.as_deref(), Some("Part II"));
        assert_eq!(mp4_levels.movement.as_deref(), Some("Hallelujah"));
        assert_eq!((mp4_levels.movement_number, mp4_levels.movement_total), (Some(44), Some(53)));
        assert_eq!(mp4_extras.ensembles, ["The English Concert"]);
    }
}
