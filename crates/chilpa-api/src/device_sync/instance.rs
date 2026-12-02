//! I give this computer one device sync identity, kept beside its device profiles. The id is
//! random and never replaced; the name is the computer's, read each time.
use super::{failure, UiError};
use serde::{Deserialize, Serialize};
use std::{io::{Read, Write}, path::Path};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored { version: u32, id: String }

pub(crate) fn load(directory: &Path) -> Result<chilpa_sync::Instance, UiError> {
    let path = directory.join("instance.json");
    let id = match std::fs::File::open(&path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(257).read_to_end(&mut bytes).map_err(|e| failure(chilpa_i18n::mark("I could not read this computer's device sync identity."), e))?;
            serde_json::from_slice::<Stored>(&bytes).ok().filter(|stored| stored.version == 1 && bytes.len() <= 256).ok_or_else(damaged)?.id
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => create(directory, &path)?,
        Err(error) => return Err(failure(chilpa_i18n::mark("I could not read this computer's device sync identity."), error)),
    };
    let name = chilpa_dirs::host_name().unwrap_or_else(|| format!("Chilpa {}", id.get(..6).unwrap_or_default()));
    chilpa_sync::Instance::new(&id, &name).map_err(|_| damaged())
}

fn damaged() -> UiError {
    failure(chilpa_i18n::mark("This computer's device sync identity is damaged. I kept its original data."), "")
}

fn create(directory: &Path, path: &Path) -> Result<String, UiError> {
    let unsaved = |error: std::io::Error| failure(chilpa_i18n::mark("I could not save this computer's device sync identity."), error);
    std::fs::create_dir_all(directory).map_err(unsaved)?;
    let id = format!("{:032x}", rand::random::<u128>());
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(unsaved)?;
    temporary.write_all(&serde_json::to_vec(&Stored { version: 1, id: id.clone() }).expect("serializable identity"))
        .and_then(|_| temporary.as_file().sync_all()).map_err(unsaved)?;
    // Another process that wrote first keeps its id; this one reads it back.
    match temporary.persist_noclobber(path) {
        Ok(_) => Ok(id),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => load(directory).map(|instance| instance.id),
        Err(error) => Err(unsaved(error.error)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_computer_keeps_one_identity_and_a_damaged_one_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let first = super::load(directory.path()).unwrap();
        assert_eq!(super::load(directory.path()).unwrap(), first);
        assert!(!first.name.is_empty());
        let other = tempfile::tempdir().unwrap();
        assert_ne!(super::load(other.path()).unwrap().id, first.id);
        std::fs::write(directory.path().join("instance.json"), b"{broken").unwrap();
        assert!(super::load(directory.path()).is_err());
        assert_eq!(std::fs::read(directory.path().join("instance.json")).unwrap(), b"{broken");
    }
}
