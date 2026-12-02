//! I match known storage markers, never a USB port, name or first volume.
use super::{Destination, Root, UiError};
use crate::device_sync::{bytes, catalog::Catalog, failure};
use chilpa_sync::{Cancellation, RelativePath};

pub(super) fn folder(root: &Root, volume: Option<&chilpa_devices::volumes::Volume>) -> String {
    match root {
        Root::Mtp { folder } => folder.clone(),
        Root::Mounted { path } => volume.and_then(|v| path.strip_prefix(&v.path).ok())
            .filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| std::path::Path::new(path.file_name().unwrap_or_default()))
            .to_string_lossy().replace('\\', "/"),
    }
}
pub(crate) fn mounted() -> Destination {
    Destination { id:"mounted".into(), name:chilpa_i18n::t("Mounted storage"),
        storage:chilpa_i18n::t("A folder you choose, on this computer or on a drive"), available:String::new(), capacity:String::new(), writable:true, profiles:Vec::new() }
}
/// Model names read from players during this run, keyed by USB location and serial, so a player
/// another program holds later keeps its name. At most 16, in memory for the process lifetime,
/// never written to disk or to the log.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
static MODELS: std::sync::Mutex<Models> = std::sync::Mutex::new(Models(Vec::new()));
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
type ModelKey = (u64, Option<String>);
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct Models(Vec<(ModelKey, String)>);
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Models {
    fn remember(&mut self, key: ModelKey, model: &str) {
        let Some(model) = chilpa_devices::transport::mtp::label_for(Some(model), key.1.as_deref()) else { return };
        self.0.retain(|(known, _)| *known != key);
        if self.0.len() >= 16 { self.0.remove(0); }
        self.0.push((key, model));
    }
    fn name(&self, key: &ModelKey) -> Option<String> {
        self.0.iter().find(|(known, _)| known == key).map(|(_, model)| model.clone())
    }
}
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn player_name(device: &chilpa_devices::transport::mtp::Device) -> Option<String> {
    let key = (device.location, device.serial.clone());
    MODELS.lock().ok().and_then(|models| models.name(&key)).or_else(|| device.label.clone())
}

pub(crate) fn discover(catalog: &Catalog, cancel: &Cancellation) -> (Vec<Destination>, Option<UiError>) {
    let mut rows = Vec::new();
    let mut error = None;
    let isolated = std::env::var("CHILPA_DEVICE_TEST_MOUNTED_ONLY").as_deref() == Ok("1");
    // A sandbox that hides the mounts has none to list; a chosen folder still
    // reaches a card.
    let hidden = crate::sandbox::removable_media_hidden();
    if !isolated {
        let volumes = if hidden { Ok(Vec::new()) } else { chilpa_devices::volumes::mounted() };
        match volumes {
            Ok(volumes) => for volume in volumes {
                if cancel.check().is_err() { break; }
                let mut profiles = Vec::new();
                for profile in &catalog.profiles {
                    let relative = folder(&profile.root, Some(&volume));
                    let Ok(relative) = RelativePath::new(relative) else { continue };
                    match chilpa_devices::volumes::identity(&volume.path.join(relative.as_str())) {
                        Ok(Some(target)) if target.id == profile.target_id => profiles.push(profile.id.clone()),
                        Err(problem) if error.is_none() => error = Some(UiError::from(problem)),
                        _ => (),
                    }
                }
                rows.push(Destination { id:volume.id, name:volume.name, storage:chilpa_i18n::t("Memory card"), available:bytes(volume.available), capacity:bytes(volume.capacity), writable:volume.writable, profiles });
            },
            Err(problem) => error = Some(UiError::from(problem)),
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        match chilpa_devices::transport::mtp::devices() {
            Err(problem) => {
                eprintln!("devices: listing USB players failed: {problem}");
                if error.is_none() { error = Some(UiError::from(problem)); }
            }
            Ok(devices) => {
                eprintln!("devices: {} USB players listed", devices.len());
                let roots: Vec<_> = catalog.profiles.iter().map(|p| folder(&p.root, None))
                    .collect::<std::collections::BTreeSet<_>>().into_iter().filter_map(|s| RelativePath::new(s).ok()).collect();
                if devices.len() > 8 { error = Some(failure(chilpa_i18n::mark("Connect at most eight USB players at a time."), "")); }
                for device in devices.into_iter().take(8) {
                    if let Err(problem) = cancel.check() { error = Some(UiError::from(problem)); break; }
                    let started = std::time::Instant::now();
                    let shown = player_name(&device);
                    let shown = shown.as_deref().unwrap_or("unnamed player");
                    match chilpa_devices::transport::mtp::describe_identities(device.location, &roots, cancel) {
                        Ok((description, identities)) => {
                            if let Ok(mut models) = MODELS.lock() { models.remember((device.location, device.serial.clone()), &description.name); }
                            eprintln!("devices: {} at {:x} read in {} ms: {} volumes, {} known roots",
                                shown, device.location, started.elapsed().as_millis(), description.volumes.len(), identities.len());
                            for volume in description.volumes {
                                if rows.len() >= 128 { error = Some(failure(chilpa_i18n::mark("Too many device storage locations were reported."), "")); break; }
                                let profiles = catalog.profiles.iter().filter(|profile| identities.iter().any(|(id, root, target)| *id == volume.id && *root == folder(&profile.root, None) && *target == profile.target_id)).map(|p| p.id.clone()).collect();
                                rows.push(Destination { id:format!("{}/{}", device.location, volume.id), name:if description.name.trim().is_empty() { player_name(&device).unwrap_or_else(|| chilpa_i18n::t("Player")) } else { description.name.clone() }, storage:volume.name, available:bytes(volume.available), capacity:bytes(volume.capacity), writable:volume.writable, profiles });
                            }
                        }
                        Err(problem) => {
                            eprintln!("devices: {} at {:x} failed after {} ms: {problem}", shown, device.location, started.elapsed().as_millis());
                            if error.is_none() { error = Some(busy_or(problem, &device)); }
                        }
                    }
                }
            },
        }
    }
    rows.push(mounted_for(catalog));
    (rows, error)
}

/// A busy player names its holder when this user's process table shows one.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn busy_or(problem: chilpa_sync::Error, device: &chilpa_devices::transport::mtp::Device) -> UiError {
    use chilpa_sync::{Error, TransportProblem};
    if let (Error::Transport { problem: TransportProblem::Busy, .. }, Some(node)) = (&problem, &device.node) {
        let holders = chilpa_devices::holder::find(node);
        let name = player_name(device);
        eprintln!("devices: {} is held by {holders:?} through {}", name.as_deref().unwrap_or("unnamed player"), node.display());
        if let Some(holder) = crate::device_sync::discovery_holder(holders) {
            return crate::device_sync::held(chilpa_devices::holder::Held { holder, node: node.clone() }, name.as_deref());
        }
    }
    UiError::from(problem)
}

/// I validate fixed mounted roots without opening USB or acquiring a writable lease.
pub(crate) fn mounted_for(catalog: &Catalog) -> Destination {
    let mut manual = mounted();
    for profile in &catalog.profiles {
        if let Root::Mounted { path } = &profile.root {
            if chilpa_devices::volumes::identity(path).ok().flatten().is_some_and(|t| t.id == profile.target_id) {
                manual.profiles.push(profile.id.clone());
            }
        }
    }
    manual
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod tests {
    use super::Models;

    #[test]
    fn models_match_location_and_serial_and_keep_sixteen() {
        let mut models = Models(Vec::new());
        models.remember((1, Some("A".into())), "FiiO M21");
        assert_eq!(models.name(&(1, Some("A".into()))), Some("FiiO M21".to_owned()));
        assert_eq!(models.name(&(1, Some("B".into()))), None);
        assert_eq!(models.name(&(2, Some("A".into()))), None);
        models.remember((3, None), "BOARD-ID_CID:0000_SN:00000000");
        assert_eq!(models.name(&(3, None)), None);
        for location in 10..26 { models.remember((location, None), "Player X"); }
        assert_eq!(models.0.len(), 16);
        assert_eq!(models.name(&(1, Some("A".into()))), None);
    }
}
