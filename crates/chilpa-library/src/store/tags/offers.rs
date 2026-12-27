//! What an offer of a tag is worked out from, and what is written when the
//! listener takes one, takes it back or turns it down. Which tracks are
//! offered is `chilpa-tag-ideas`'s.

use super::{marks, moment, tag_of_word, TagId, TAGGED};
use crate::store::recordings::isrc_of;
use crate::store::sonic::counts;
use crate::store::{now_unix, Library};
use rusqlite::{params, params_from_iter};
use std::collections::{HashMap, HashSet};

/// The tag an offer is of: one there was, or one of Chilpa's words that was no
/// tag, which is made unless one was since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered<'a> {
    Tag(TagId),
    Word { key: &'a str, name: &'a str, group: &'a str },
}

/// An offer that was taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accepted {
    pub tag: TagId,
    /// The name it was made with, when it was not there before.
    pub made: Option<String>,
    /// The tracks that did not have it.
    pub tracks: Vec<i64>,
    /// Which act put it on them (`moment`).
    at: i64,
}

/// An offer that was turned down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnedDown {
    key: String,
    tag: Option<TagId>,
    /// The tracks that were not turned down already.
    pub tracks: Vec<i64>,
}

/// A record heard, as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeardAlbum {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub cover: Option<String>,
    /// It or any of its tracks carries a tag.
    pub tagged: bool,
}

impl Library {
    /// Whether there is any tag, used or not.
    pub fn has_tags(&self) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS (SELECT 1 FROM tags)", [], |r| r.get(0))
    }

    /// Every track that carries a tag, its own or through its record, by tag.
    pub fn tagged_tracks(&self) -> rusqlite::Result<HashMap<i64, HashSet<i64>>> {
        // The sets keep one of each, so nothing has to be sorted for it.
        let mut stmt = self.db.prepare(&format!("SELECT tag_id, track_id FROM ({})", TAGGED.replace("UNION", "UNION ALL")))?;
        let mut rows = stmt.query([])?;
        let mut out: HashMap<i64, HashSet<i64>> = HashMap::new();
        while let Some(row) = rows.next()? {
            out.entry(row.get(0)?).or_default().insert(row.get(1)?);
        }
        Ok(out)
    }

    /// The codes of the source items that carry each tag, written plainly.
    pub fn tagged_codes(&self) -> rusqlite::Result<HashSet<(i64, String)>> {
        let mut stmt = self.db.prepare("SELECT DISTINCT tag_id, isrc FROM source_tags WHERE isrc IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        rows.filter_map(|row| row.map(|(tag, isrc)| Some((tag, isrc_of(&isrc)?))).transpose()).collect()
    }

    /// The tracks with this code, written plainly as `tagged_codes` gives it,
    /// on this computer or of a source that is on.
    pub fn tracks_with_code(&self, isrc: &str) -> rusqlite::Result<Vec<i64>> {
        let mut stmt = self.db.prepare_cached(concat!(
            "SELECT t.id FROM tracks t WHERE t.isrc IS NOT NULL AND upper(replace(replace(t.isrc, '-', ''), ' ', '')) = ?1 AND ", counts!("t")))?;
        let rows = stmt.query_map([isrc], |r| r.get(0))?;
        rows.collect()
    }

    /// Of these tracks, the ones that can be heard now and the blacklist does
    /// not hide, in shelf order: by artist, record, disc and number, "B2"
    /// before "B10".
    pub fn tracks_to_offer(&self, tracks: &[i64]) -> rusqlite::Result<Vec<i64>> {
        let hidden = self.blacklist_track_clause("t")?;
        let mut found = Vec::with_capacity(tracks.len());
        for chunk in tracks.chunks(500) {
            let mut stmt = self.db.prepare_cached(&format!(
                "SELECT t.id, COALESCE(t.artist_key, ''), COALESCE(a.title_key, ''), COALESCE(t.album_id, 0), COALESCE(t.disc_number, 0),
                        COALESCE(t.track_number, 0), COALESCE(t.title_key, '')
                 FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
                 WHERE t.id IN ({}) AND t.present = 1 AND t.reachable = 1 AND {}{hidden}", marks(chunk.len()), counts!("t")))?;
            let mut rows = stmt.query(params_from_iter(chunk))?;
            while let Some(row) = rows.next()? {
                let place: (String, String, i64, i64, i64, String) = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?);
                found.push((place, row.get::<_, i64>(0)?));
            }
        }
        found.sort_unstable();
        Ok(found.into_iter().map(|(_, track)| track).collect())
    }

    /// `limit` records with something to hear in them, the one heard last
    /// first, after the first `skip`.
    pub fn albums_heard(&self, skip: usize, limit: usize) -> rusqlite::Result<Vec<HeardAlbum>> {
        let hidden = self.blacklist_shown()?;
        let mut stmt = self.db.prepare_cached(&format!(
            concat!("SELECT a.id, a.title, a.album_artist, ", album_art!("a"), ",
                    EXISTS (SELECT 1 FROM album_tags g WHERE g.album_id = a.id)
                        OR EXISTS (SELECT 1 FROM tracks t JOIN track_tags g ON g.track_id = t.id WHERE t.album_id = a.id)
             FROM album_rollup r CROSS JOIN albums a ON a.id = r.album_id
             WHERE r.last_played IS NOT NULL {}
                AND EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = a.id AND t.present = 1 AND t.reachable = 1 AND ", counts!("t"), " {})
             ORDER BY r.last_played DESC, a.title COLLATE NATURAL_ORDER, a.id LIMIT ?1 OFFSET ?2"),
            hidden.album("a"), hidden.track("t")))?;
        let rows = stmt.query_map(params![limit as i64, skip as i64], |r| {
            Ok(HeardAlbum { id: r.get(0)?, title: r.get(1)?, artist: r.get::<_, Option<String>>(2)?.unwrap_or_default(), cover: r.get(3)?, tagged: r.get(4)? })
        })?;
        rows.collect()
    }

    /// The tracks turned down, by the key they were offered under.
    pub fn dismissed_tracks(&self) -> rusqlite::Result<HashMap<String, HashSet<i64>>> {
        let mut stmt = self.db.prepare("SELECT tag_key, target FROM tag_dismissed")?;
        let mut rows = stmt.query([])?;
        let mut out: HashMap<String, HashSet<i64>> = HashMap::new();
        while let Some(row) = rows.next()? {
            if let Some(track) = row.get_ref(1)?.as_str()?.strip_prefix("track:").and_then(|id| id.parse().ok()) {
                out.entry(row.get(0)?).or_default().insert(track);
            }
        }
        Ok(out)
    }

    /// Whether it is there, and not another with its number.
    fn has_tag(&self, tag: TagId) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS (SELECT 1 FROM tags WHERE id = ?1 AND created_at = ?2)", params![tag.number, tag.made], |r| r.get(0))
    }

    /// Turns all of these down at once, for a tag or, without one, for a word
    /// that is no tag. `None` when the tag is gone, and nothing is written.
    pub fn turn_down_offer(&self, tag: Option<TagId>, key: &str, tracks: &[i64]) -> rusqlite::Result<Option<TurnedDown>> {
        let tx = self.own_transaction()?;
        if let Some(tag) = tag {
            if !self.has_tag(tag)? {
                return Ok(None);
            }
        }
        let mut done = TurnedDown { key: key.into(), tag, tracks: Vec::with_capacity(tracks.len()) };
        {
            let mut put = tx.prepare_cached("INSERT OR IGNORE INTO tag_dismissed (tag_key, target, dismissed_at) VALUES (?1, 'track:' || ?2, ?3)")?;
            let now = now_unix();
            for track in tracks {
                if put.execute(params![key, track, now])? > 0 {
                    done.tracks.push(*track);
                }
            }
        }
        tx.finish()?;
        Ok(Some(done))
    }

    /// Takes that back, and they are offered again. `false` when the tag is
    /// gone, and nothing is written.
    pub fn take_back_refusal(&self, refused: &TurnedDown) -> rusqlite::Result<bool> {
        let tx = self.own_transaction()?;
        if let Some(tag) = refused.tag {
            if !self.has_tag(tag)? {
                return Ok(false);
            }
        }
        {
            let mut drop = tx.prepare_cached("DELETE FROM tag_dismissed WHERE tag_key = ?1 AND target = 'track:' || ?2")?;
            for track in &refused.tracks {
                drop.execute(params![refused.key, track])?;
            }
        }
        tx.finish()?;
        Ok(true)
    }

    /// Puts the tag on these tracks, all or none, and writes again the
    /// occasion lists that read it. `None` when the tag is gone, and nothing
    /// is written.
    pub fn accept_offer(&self, offered: Offered<'_>, tracks: &[i64]) -> rusqlite::Result<Option<Accepted>> {
        let tx = self.own_transaction()?;
        let (tag, made) = match offered {
            Offered::Tag(tag) if self.has_tag(tag)? => (tag, None),
            Offered::Tag(_) => return Ok(None),
            Offered::Word { key, name, group } => {
                let there = tag_of_word(&self.tag_words()?, key, name).is_some();
                let number = self.word_tag(key, name, group)?;
                let (named, at) = tx.query_row("SELECT name, created_at FROM tags WHERE id = ?1", [number], |r| Ok((r.get(0)?, r.get(1)?)))?;
                (TagId { number, made: at }, (!there).then_some(named))
            }
        };
        let mut done = Accepted { tag, made, tracks: Vec::with_capacity(tracks.len()), at: moment() };
        {
            let mut put = tx.prepare_cached(
                "INSERT OR IGNORE INTO track_tags (tag_id, track_id, origin, added_at) SELECT ?1, id, 'accepted', ?3 FROM tracks WHERE id = ?2")?;
            for track in tracks {
                if put.execute(params![tag.number, track, done.at])? > 0 {
                    done.tracks.push(*track);
                }
            }
        }
        self.rebuild_tag_lists(Some(&[tag.number]))?;
        tx.finish()?;
        Ok(Some(done))
    }

    /// Takes that back: the tag off the tracks that have it since then, and
    /// the tag itself when it was made for them, nothing else has it or reads
    /// it and it still has the name it got. `false` when the tag is gone, and
    /// nothing is written.
    pub fn take_back_offer(&self, accepted: &Accepted) -> rusqlite::Result<bool> {
        let tx = self.own_transaction()?;
        if !self.has_tag(accepted.tag)? {
            return Ok(false);
        }
        let tag = accepted.tag.number;
        {
            let mut drop = tx.prepare_cached("DELETE FROM track_tags WHERE tag_id = ?1 AND track_id = ?2 AND origin = 'accepted' AND added_at = ?3")?;
            for track in &accepted.tracks {
                drop.execute(params![tag, track, accepted.at])?;
            }
        }
        let theirs = tx.query_row(
            "SELECT name IS NOT ?2 OR EXISTS (SELECT 1 FROM track_tags WHERE tag_id = ?1) OR EXISTS (SELECT 1 FROM album_tags WHERE tag_id = ?1)
                OR EXISTS (SELECT 1 FROM source_tags WHERE tag_id = ?1) FROM tags WHERE id = ?1", params![tag, accepted.made], |r| r.get::<_, bool>(0))?
            || self.tag_lists()?.iter().any(|list| list.rule.names(tag));
        if !theirs {
            self.drop_tag(tag)?;
        }
        self.rebuild_tag_lists(Some(&[tag]))?;
        tx.finish()?;
        Ok(true)
    }
}
