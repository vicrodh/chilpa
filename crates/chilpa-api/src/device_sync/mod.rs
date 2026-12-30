//! I expose device profiles, Library selections and bounded background jobs to every frontend.
mod catalog;
mod drafts;
mod episodes;
mod instance;
mod inventory;
pub use episodes::Episode;
mod selection;
mod servers;
mod service;
mod work;
mod view;
mod library;
mod picture;
mod browser;
pub use catalog::{Catalog, Pick, Profile, Root, Store};
pub use selection::OptionRow;
use serde::Serialize;
pub use servers::Access;
pub use service::{Service, SkippedRow, Status};
pub use work::{ChangeRow, Destination};

#[derive(Clone, Debug, Serialize)]
pub struct UiError {
    pub message: String,
    pub detail: String,
    pub recovery: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<chilpa_devices::holder::Held>,
}
pub(crate) fn failure(message: &str, detail: impl std::fmt::Display) -> UiError {
    UiError {
        message: chilpa_i18n::t(message),
        detail: detail.to_string(),
        recovery: false,
        release: None,
    }
}
/// The first holder worth naming: a program whose name is gone (it exited between scans) is skipped.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(crate) fn discovery_holder(holders: Vec<chilpa_devices::holder::Holder>) -> Option<chilpa_devices::holder::Holder> {
    use chilpa_devices::holder::Holder;
    holders.into_iter().find(|holder| !matches!(holder, Holder::Program { name } if name.is_empty()))
}
/// A busy player whose holder is known: a desktop MTP service can be released, any other program is named.
/// Without a safe player name the messages say "the player".
#[cfg_attr(not(any(target_os = "linux", target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(crate) fn held(held: chilpa_devices::holder::Held, player: Option<&str>) -> UiError {
    use chilpa_devices::holder::Holder;
    let (message, detail) = match (&held.holder, player) {
        (Holder::Kde, player) => (
            match player {
                Some(player) => chilpa_i18n::t_args("KDE's MTP service (used by Dolphin) is holding {}.", &[player]),
                None => chilpa_i18n::t("KDE's MTP service (used by Dolphin) is holding the player."),
            },
            chilpa_i18n::t("Releasing it closes kiod6. KDE starts it again when Dolphin needs it and asks again for any password it remembered this session."),
        ),
        (Holder::Gnome, player) => (
            match player {
                Some(player) => chilpa_i18n::t_args("GNOME's MTP service (used by Files) is holding {}.", &[player]),
                None => chilpa_i18n::t("GNOME's MTP service (used by Files) is holding the player."),
            },
            chilpa_i18n::t("Releasing it unmounts the player in Files."),
        ),
        (Holder::Program { name }, Some(player)) => (chilpa_i18n::t_args("{} is using {}. Close it and refresh.", &[name, player]), String::new()),
        (Holder::Program { name }, None) => (chilpa_i18n::t_args("{} is using the player. Close it and refresh.", &[name]), String::new()),
    };
    let release = matches!(held.holder, Holder::Kde | Holder::Gnome).then_some(held);
    UiError { message, detail, recovery: false, release }
}
impl From<chilpa_sync::Error> for UiError {
    fn from(error: chilpa_sync::Error) -> Self {
        use chilpa_sync::{Error, TransportProblem as Problem};
        let message = match &error {
            Error::Cancelled => {
                chilpa_i18n::mark("Device sync was cancelled. Its progress is saved for recovery.")
            }
            Error::Space { required, available } => return UiError {
                message: chilpa_i18n::t_args("There is not enough space: {} more needed for this selection and its temporary files.",
                    &[&bytes(required.saturating_sub(*available))]),
                ..failure("", &error)
            },
            Error::Transport {
                problem: Problem::Disconnected | Problem::Timeout,
                ..
            } => chilpa_i18n::mark("The player is not responding. Reconnect it and try again."),
            Error::Transport {
                problem: Problem::Busy,
                ..
            } => chilpa_i18n::mark(
                "The player is busy. Close the other file transfer application and try again.",
            ),
            Error::Transport {
                problem: Problem::Permission,
                ..
            } => chilpa_i18n::mark("I do not have permission to access this USB device."),
            Error::Conflict(_) => {
                chilpa_i18n::mark("The device review needs attention before continuing.")
            }
            _ => chilpa_i18n::mark(
                "I could not finish this device operation. I kept its recovery information.",
            ),
        };
        failure(message, error)
    }
}
pub(crate) fn bytes(value: u64) -> String {
    for (size, unit) in [
        (1u64 << 40, "TiB"),
        (1 << 30, "GiB"),
        (1 << 20, "MiB"),
        (1 << 10, "KiB"),
    ] {
        if value >= size {
            return format!("{:.1} {unit}", value as f64 / size as f64);
        }
    }
    format!("{value} B")
}
/// The words a person reads for where a file came from.
pub(crate) fn origin_label(origin: &str, name: &str) -> String {
    match origin {
        "this" => chilpa_i18n::t("This Chilpa"),
        "other" if !name.is_empty() => chilpa_i18n::t_args("Other Chilpa · {}", &[name]),
        "other" => chilpa_i18n::t("Other Chilpa"),
        "mixed" => chilpa_i18n::t("Mixed"),
        _ => chilpa_i18n::t("Not from Chilpa"),
    }
}
/// The tag a tile wears: none for this computer's music.
pub(crate) fn origin_tag(origin: &str) -> String {
    match origin {
        "other" => chilpa_i18n::t("From other Chilpa instance"),
        "foreign" => chilpa_i18n::t("Not from Chilpa"),
        _ => String::new(),
    }
}

impl crate::Chilpa {
    /// I initialize the main connection before device workers open read-only snapshots.
    /// What they need to read from my servers comes back.
    pub fn open_device_library(&mut self) -> Result<Access, UiError> {
        let access = Access(self.servers.keys.clone());
        self.library().map(|_| access).ok_or_else(|| {
            failure(
                chilpa_i18n::mark("Open the Library before choosing music for a device."),
                "",
            )
        })
    }
}

/// I leave external albums out before reading local tracks or staging device work.
pub fn device_albums_available(ids: &[i64]) -> bool { ids.iter().any(|id| *id > 0) }
impl crate::Chilpa {
    pub fn device_album_tracks(&mut self, albums: &[i64]) -> Vec<i64> {
        let mut ids = Vec::new();
        for album in albums.iter().copied().filter(|id| *id > 0) {
            ids.extend(self.album_track_rows(album).into_iter().map(|track| track.id));
            if ids.len() > chilpa_sync::MAX_ASSETS { break; }
        }
        if albums.iter().any(|id| *id < 0) {
            self.now.error = chilpa_i18n::t("Albums from streaming services will not be synced.");
        }
        ids
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_kde_holder_names_kde_and_can_be_released() {
        let held = chilpa_devices::holder::Held { holder: chilpa_devices::holder::Holder::Kde, node: "/dev/bus/usb/003/025".into() };
        let error = super::held(held.clone(), Some("FiiO M21"));
        assert!(error.message.contains("FiiO M21"));
        assert_eq!(error.release, Some(held));
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["release"]["holder"]["kind"], "kde");
    }
    #[test]
    fn a_program_holder_is_named_but_not_released() {
        let held = chilpa_devices::holder::Held { holder: chilpa_devices::holder::Holder::Program { name: "openmtp".into() }, node: "/dev/bus/usb/003/025".into() };
        let error = super::held(held, Some("FiiO M21"));
        assert!(error.message.contains("openmtp"));
        assert!(error.release.is_none());
        assert!(serde_json::to_value(&error).unwrap().get("release").is_none());
    }
    #[test]
    fn a_player_without_a_safe_name_is_called_the_player() {
        use chilpa_devices::holder::{Held, Holder};
        let node: std::path::PathBuf = "/dev/bus/usb/003/025".into();
        let kde = super::held(Held { holder: Holder::Kde, node: node.clone() }, None);
        assert!(kde.message.contains("is holding the player."));
        assert!(!kde.message.contains("{}"));
        assert!(kde.release.is_some());
        let program = super::held(Held { holder: Holder::Program { name: "openmtp".into() }, node }, None);
        assert!(program.message.starts_with("openmtp is using the player"));
        assert!(program.release.is_none());
    }
    #[test]
    fn a_file_reads_as_this_chilpa_another_one_or_none() {
        assert_eq!(super::origin_label("this", ""), "This Chilpa");
        assert_eq!(super::origin_label("other", "desk"), "Other Chilpa · desk");
        assert_eq!(super::origin_label("other", ""), "Other Chilpa");
        assert_eq!(super::origin_label("foreign", ""), "Not from Chilpa");
        assert!(super::origin_tag("this").is_empty());
        assert_eq!(super::origin_tag("other"), "From other Chilpa instance");
    }
    #[test]
    fn a_holder_without_a_name_is_skipped() {
        use chilpa_devices::holder::Holder;
        assert_eq!(super::discovery_holder(vec![Holder::Program { name: String::new() }]), None);
        assert_eq!(super::discovery_holder(vec![Holder::Program { name: String::new() }, Holder::Kde]), Some(Holder::Kde));
    }
    #[test]
    fn mixed_albums_export_only_local_tracks_and_report_omissions() {
        let directory = tempfile::tempdir().unwrap();
        let library = chilpa_library::Library::open(&directory.path().join("library.sqlite3")).unwrap();
        let source = library.source_id("local", "default").unwrap();
        library.connection().execute_batch("INSERT INTO albums(id,title) VALUES (7,'First'),(9,'Second')").unwrap();
        library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,disc_number,track_number,added_at) VALUES (81,?1,'one.flac','One',7,1,1,1),(91,?1,'two.flac','Two',9,1,1,1)", [source]).unwrap();
        let mut app = crate::Chilpa::new();
        app.library = Some(library);
        assert!(super::device_albums_available(&[7,-9]));
        assert!(!super::device_albums_available(&[-7,-9]));
        assert_eq!(app.device_album_tracks(&[7, -7, 9]), [81,91]);
        assert!(!app.now.error.is_empty());
        assert_eq!(crate::album_action_targets(0, &[7,9]), [7,9]);
        assert_eq!(crate::album_action_targets(7, &[7,9]), [7,9]);
        assert_eq!(crate::album_action_targets(8, &[7,9]), [8]);
    }
}
