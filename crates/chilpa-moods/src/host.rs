//! What turning Moods on needs from the plugin system. It is all about one
//! plugin, the analyzer: whoever implements this knows which.

use chilpa_plugin::catalog::CatalogEntry;
use chilpa_plugin::manifest::Asked;
use chilpa_plugin::Manifest;
use serde_json::Value;
use std::time::Duration;

/// Why the plugin system or the plugin did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The plugin is not running, or did not answer in time.
    Gone,
    /// The plugin installed is not the one that was named, or does not ask
    /// for what was named with it.
    Changed,
    /// The download was told to stop.
    Left,
    /// The reason, in the words of whoever gave it.
    Said(String),
}

/// The plugin as it is installed, from the catalog or from a ZIP.
#[derive(Clone, Debug)]
pub struct Installed {
    /// Read from the plugin's folder, never from what a catalog said of it.
    pub manifest: Manifest,
    /// Names exactly this manifest: the digest of its bytes.
    pub revision: String,
    /// Whether what the listener approved covers what it asks for.
    pub approved: bool,
}

/// The plugin system, as far as one plugin goes. Nothing here is called from
/// the window's thread.
///
/// The listener can turn Moods off during any call. The call is not cut
/// short for that, so each has an end of its own: what goes over the network
/// gives up when nothing comes, and a start gives up on a plugin that does
/// not greet.
pub trait Host: Send + Sync {
    /// Whether a process plugin can start on this system, or why not.
    fn runs_here(&self) -> Result<(), String>;

    /// Whether Chilpa is in offline mode.
    fn offline(&self) -> bool;

    /// The catalog's entry for this system, as last read. It asks nothing of
    /// the network. `None` when the catalog has no package for this system.
    fn offer(&self) -> Option<CatalogEntry>;

    /// Reads the catalog again from the network.
    fn refresh(&self) -> Result<(), Fault>;

    /// The plugin installed now, or `None` when it has no folder. A manifest
    /// that is there and cannot be read is a `Fault`, never `None`: what is
    /// not installed can be downloaded.
    fn installed(&self) -> Result<Option<Installed>, Fault>;

    /// Downloads the package, checks its digest and its manifest's identity,
    /// and puts it in place whole or not at all. It answers with the revision
    /// of the manifest it put there. It approves nothing and starts nothing,
    /// even where an approval was left from before. `told` is given the bytes
    /// that have come, where the host can tell, and answers whether to go on.
    fn install(&self, offer: &CatalogEntry, told: &mut dyn FnMut(Option<u64>) -> bool) -> Result<String, Fault>;

    /// Approves the installed plugin, under one lock from beginning to end:
    /// it reads the bytes of the manifest on disk once, checks that their
    /// digest is `revision` and that they ask for exactly `asks`, and
    /// approves the manifest read from those bytes, never the one the plugin
    /// system had loaded before. Otherwise it approves nothing and says
    /// `Changed`. It does not start the plugin.
    fn approve(&self, revision: &str, asks: &Asked) -> Result<(), Fault>;

    /// Starts the approved plugin when it is not running, and ends what
    /// `stop` holds. One that runs, or that is already on its way back, is
    /// left alone. One whose approval does not cover its manifest on disk is
    /// not started: `Changed`.
    fn start(&self) -> Result<(), Fault>;

    /// Ends the plugin's process, which is gone when this returns, and holds
    /// the plugin: loading the plugins again, approving this one or another
    /// or a change of network does not start it. Only `start` does. The
    /// approval stays.
    fn stop(&self);

    /// Asks the running plugin, for no longer than `timeout`. One that is not
    /// running is `Gone` at once.
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault>;

    /// Bytes the plugin keeps on this computer: its models, most of all.
    fn space(&self) -> u64;

    /// Lets time go by between two looks at the plugin. It may return early,
    /// as when Moods was turned off.
    fn wait(&self, time: Duration);

    /// A clock that never goes back, from any moment.
    fn now(&self) -> Duration;
}

/// Bytes of the files under `folder`, without following a link out of it.
pub fn bytes_under(folder: &std::path::Path) -> u64 {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| Some((entry.metadata().ok()?, entry.path())))
        .map(|(found, path)| if found.is_dir() { bytes_under(&path) } else { found.len() }).sum()
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_under_a_folder_counts_and_one_that_is_not_there_is_nothing() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("a/b")).unwrap();
        std::fs::write(folder.path().join("one"), [0; 10]).unwrap();
        std::fs::write(folder.path().join("a/b/two"), [0; 5]).unwrap();
        assert_eq!(super::bytes_under(folder.path()), 15);
        assert_eq!(super::bytes_under(&folder.path().join("none")), 0);
    }
}
