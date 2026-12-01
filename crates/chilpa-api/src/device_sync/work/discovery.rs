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
        storage:chilpa_i18n::t("Choose a folder on a memory card or USB drive"), available:String::new(), capacity:String::new(), writable:true, profiles:Vec::new() }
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
            Err(problem) if error.is_none() => error = Some(UiError::from(problem)),
            Ok(devices) => {
                eprintln!("devices: {} USB players listed", devices.len());
                let roots: Vec<_> = catalog.profiles.iter().map(|p| folder(&p.root, None))
                    .collect::<std::collections::BTreeSet<_>>().into_iter().filter_map(|s| RelativePath::new(s).ok()).collect();
                if devices.len() > 8 { error = Some(failure(chilpa_i18n::mark("Connect at most eight USB players at a time."), "")); }
                for device in devices.into_iter().take(8) {
                    if let Err(problem) = cancel.check() { error = Some(UiError::from(problem)); break; }
                    let started = std::time::Instant::now();
                    match chilpa_devices::transport::mtp::describe_identities(device.location, &roots, cancel) {
                        Ok((description, identities)) => {
                            eprintln!("devices: {} at {:x} read in {} ms: {} volumes, {} known roots",
                                device.label, device.location, started.elapsed().as_millis(), description.volumes.len(), identities.len());
                            for volume in description.volumes {
                                if rows.len() >= 128 { error = Some(failure(chilpa_i18n::mark("Too many device storage locations were reported."), "")); break; }
                                let profiles = catalog.profiles.iter().filter(|profile| identities.iter().any(|(id, root, target)| *id == volume.id && *root == folder(&profile.root, None) && *target == profile.target_id)).map(|p| p.id.clone()).collect();
                                rows.push(Destination { id:format!("{}/{}", device.location, volume.id), name:if description.name.trim().is_empty() {device.name.clone()} else {description.name.clone()}, storage:volume.name, available:bytes(volume.available), capacity:bytes(volume.capacity), writable:volume.writable, profiles });
                            }
                        }
                        Err(problem) => {
                            eprintln!("devices: {} at {:x} failed after {} ms: {problem}", device.label, device.location, started.elapsed().as_millis());
                            if error.is_none() { error = Some(busy_or(problem, &device)); }
                        }
                    }
                }
            },
            _ => (),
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
        eprintln!("devices: {} is held by {holders:?} through {}", device.label, node.display());
        if let Some(holder) = crate::device_sync::discovery_holder(holders) {
            return crate::device_sync::held(chilpa_devices::holder::Held { holder, node: node.clone() }, &device.label);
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
