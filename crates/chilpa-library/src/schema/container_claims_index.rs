//! From 66 to 67: the index of `container_claims` by file, where it is
//! missing.
//!
//! A build made while version 62 was being written created the table
//! without `container_claims_file`, and version 62 was then given the index
//! in place, so a library that ran that build reached every later version
//! without it. A scan asks for the containers of every file a sheet takes,
//! and without the index each of those questions reads the whole table.
//! Every other library already has it, and `IF NOT EXISTS` leaves it as it
//! is.
pub(super) const MIGRATION_V67: &str = r#"
CREATE INDEX IF NOT EXISTS container_claims_file ON container_claims(file);
"#;
