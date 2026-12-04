//! From 59 to 60: what a server says about a track's loudness.
//!
//! ReplayGain 2.0's way, as the server gives it: the gain in dB to -18
//! LUFS, and the peak as a fraction of full scale, for the track and for its
//! album. A track on this machine keeps its figures in its own tags and is
//! read when it plays; these columns are only a server's.
//!
//! `loudness_read` says the server was asked since the columns exist. A
//! sync treats a track it has never read that way as changed, so the first
//! sync after this step describes every track again once: one whose
//! revision has not moved would otherwise never carry its loudness.
pub(super) const MIGRATION_V60: &str = r#"
ALTER TABLE tracks ADD COLUMN replaygain_track REAL;
ALTER TABLE tracks ADD COLUMN replaygain_track_peak REAL;
ALTER TABLE tracks ADD COLUMN replaygain_album REAL;
ALTER TABLE tracks ADD COLUMN replaygain_album_peak REAL;
ALTER TABLE tracks ADD COLUMN loudness_read INTEGER NOT NULL DEFAULT 0;
"#;
