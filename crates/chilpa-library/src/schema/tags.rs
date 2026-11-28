//! From 58 to 59: the listener's tags.
//!
//! A tag is a word the listener puts on a track, a record or an item a
//! source lists, and it is kept here, never in a file, so it works on
//! anything the library shows. A record's tag is stored once and counts for
//! each of its tracks when it is read. An item a source lists has no row in
//! `tracks`, so it is named the way `external_ratings` names it.
//!
//! `word_key` marks Chilpa's own words, like the ones the analyzer
//! suggests: they are stored by key and shown in the listener's language. A
//! word the listener wrote is unique by name, ignoring case.
//!
//! `tag_dismissed` keeps only the suggestions the listener turned down;
//! the others are worked out when they are asked for, so none goes stale.
//! `tag_lists` holds the rule behind each occasion list, a playlist the
//! library rewrites when the tags it names change.
pub(super) const MIGRATION_V59: &str = r#"
CREATE TABLE tags (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    grp        TEXT NOT NULL DEFAULT 'mine'
               CHECK (grp IN ('mine', 'mood', 'style', 'occasion')),
    word_key  TEXT UNIQUE,
    created_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX tags_name ON tags(name COLLATE NOCASE) WHERE word_key IS NULL;

CREATE TABLE track_tags (
    tag_id   INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    origin   TEXT NOT NULL DEFAULT 'hand' CHECK (origin IN ('hand', 'accepted')),
    added_at INTEGER NOT NULL,
    PRIMARY KEY (tag_id, track_id)
) WITHOUT ROWID;
CREATE INDEX track_tags_track ON track_tags(track_id, tag_id);

CREATE TABLE album_tags (
    tag_id   INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    origin   TEXT NOT NULL DEFAULT 'hand' CHECK (origin IN ('hand', 'accepted')),
    added_at INTEGER NOT NULL,
    PRIMARY KEY (tag_id, album_id)
) WITHOUT ROWID;
CREATE INDEX album_tags_album ON album_tags(album_id, tag_id);

CREATE TABLE source_tags (
    tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    source      TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('track', 'album')),
    external_id TEXT NOT NULL,
    isrc        TEXT,
    origin      TEXT NOT NULL DEFAULT 'hand' CHECK (origin IN ('hand', 'accepted')),
    added_at    INTEGER NOT NULL,
    PRIMARY KEY (tag_id, source, kind, external_id)
) WITHOUT ROWID;
CREATE INDEX source_tags_item ON source_tags(source, kind, external_id);

CREATE TABLE tag_dismissed (
    tag_key      TEXT NOT NULL,
    target       TEXT NOT NULL,
    dismissed_at INTEGER NOT NULL,
    PRIMARY KEY (tag_key, target)
) WITHOUT ROWID;

CREATE TABLE tag_lists (
    playlist_id INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    all_of      TEXT NOT NULL DEFAULT '[]',
    any_of      TEXT NOT NULL DEFAULT '[]',
    none_of     TEXT NOT NULL DEFAULT '[]',
    minutes     INTEGER,
    per_artist  INTEGER
);
"#;
