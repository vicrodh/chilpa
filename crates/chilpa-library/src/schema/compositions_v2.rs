//! From 65 to 66: additive 3-level work hierarchy, composer identities, and
//! structured classical credits.
//!
//! No existing tables or columns are dropped or renamed, and `track_search`
//! is left untouched so an older binary can still open a V66 database.
//! Existing local classical tracks are flagged with `release_evidence_read = 0`
//! so the next scan populates the new structures without rewriting rows.

pub(super) const MIGRATION_V66: &str = r#"
ALTER TABLE composers ADD COLUMN mbid TEXT;
ALTER TABLE composers ADD COLUMN sort_name TEXT;
CREATE UNIQUE INDEX composers_mbid ON composers(mbid) WHERE mbid IS NOT NULL;

CREATE TABLE composer_aliases (
    alias_folded TEXT PRIMARY KEY,
    composer_id  INTEGER NOT NULL REFERENCES composers(id) ON DELETE CASCADE
);

CREATE TABLE works (
    id               INTEGER PRIMARY KEY,
    mbid             TEXT,
    parent_work_id   INTEGER REFERENCES works(id),
    depth            INTEGER NOT NULL DEFAULT 0,
    title            TEXT NOT NULL,
    sort_title       TEXT NOT NULL,
    work_type        TEXT,
    catalogue_number TEXT,
    opus             TEXT,
    composed_year    INTEGER,
    instrumentation  TEXT,
    work_key         TEXT NOT NULL UNIQUE
);

CREATE UNIQUE INDEX works_mbid ON works(mbid) WHERE mbid IS NOT NULL;
CREATE INDEX works_parent ON works(parent_work_id);
CREATE INDEX works_depth_sort ON works(depth, sort_title, work_key);

CREATE TABLE work_credits (
    work_id    INTEGER NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    person_key TEXT NOT NULL,
    mbid       TEXT,
    name       TEXT NOT NULL,
    sort_name  TEXT,
    role       TEXT NOT NULL,
    attributes TEXT NOT NULL DEFAULT '',
    ordering   INTEGER NOT NULL DEFAULT 0,
    source     TEXT NOT NULL DEFAULT 'tag',
    PRIMARY KEY (work_id, role, person_key)
);

CREATE INDEX work_credits_role_person ON work_credits(role, person_key);

CREATE TABLE track_works (
    track_id        INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    root_work_id    INTEGER NOT NULL REFERENCES works(id),
    section_work_id INTEGER REFERENCES works(id),
    part_work_id    INTEGER REFERENCES works(id),
    part_title      TEXT,
    movement_number INTEGER,
    movement_total  INTEGER,
    section_ordinal INTEGER,
    source          TEXT NOT NULL,
    ordinal         INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (track_id, root_work_id, ordinal)
);

CREATE INDEX track_works_root ON track_works(root_work_id, track_id);
CREATE INDEX track_works_section ON track_works(section_work_id);

CREATE TABLE track_credits (
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    entity_key  TEXT NOT NULL,
    mbid        TEXT,
    name        TEXT NOT NULL,
    sort_name   TEXT,
    role        TEXT NOT NULL,
    role_detail TEXT NOT NULL DEFAULT '',
    attributes  TEXT NOT NULL DEFAULT '',
    ordering    INTEGER NOT NULL DEFAULT 0,
    source      TEXT NOT NULL DEFAULT 'tag',
    PRIMARY KEY (track_id, role, entity_key, role_detail)
);

CREATE INDEX track_credits_role_entity ON track_credits(role, entity_key);
CREATE INDEX track_credits_mbid ON track_credits(mbid) WHERE mbid IS NOT NULL;

CREATE TABLE album_composers (
    album_id    INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    composer_id INTEGER NOT NULL REFERENCES composers(id),
    ordering    INTEGER NOT NULL DEFAULT 0,
    source      TEXT NOT NULL DEFAULT 'rollup',
    PRIMARY KEY (album_id, composer_id)
);

ALTER TABLE tracks ADD COLUMN section TEXT;
ALTER TABLE tracks ADD COLUMN movement TEXT;
ALTER TABLE tracks ADD COLUMN movement_number INTEGER;
ALTER TABLE tracks ADD COLUMN movement_total INTEGER;
ALTER TABLE tracks ADD COLUMN work_type TEXT;
ALTER TABLE tracks ADD COLUMN opus TEXT;
ALTER TABLE tracks ADD COLUMN work_mbid TEXT;
ALTER TABLE tracks ADD COLUMN recording_work_mbid TEXT;

UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL)
   AND (trim(coalesce(work, '')) <> ''
        OR id IN (SELECT track_id FROM track_composers)
        OR credit_roles <> '');
"#;
