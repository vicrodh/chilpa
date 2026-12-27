//! A plugin's manifest: who it is and what it asks for.
//!
//! It is validated whole before anything is loaded. The rules here are not
//! formalities: the `id` becomes a folder name and the domains become the
//! list of where it may go. A manifest that is not understood **does not
//! load**, instead of loading with the part that was.
//!
//! It fails closed on purpose. An unknown capability is not ignored: if this
//! Chilpa does not know what it means, it cannot know whether it is
//! dangerous.

use serde::{Deserialize, Serialize};

/// The plugin API version this Chilpa understands.
pub const API_VERSION: u32 = 1;

/// What a plugin is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// It brings catalogue: playlists, albums, artists, tracks.
    Source,
    /// It fills in metadata for what is already there.
    Metadata,
    /// It reports what was listened to, to a service.
    Scrobbler,
    /// It derives features from decoded local audio.
    Analyzer,
    /// It supplies bounded PCM processing presets, evaluated by the host.
    Dsp,
}

/// Where it runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    /// Inside, sandboxed. The usual (ADR-007).
    #[default]
    Wasm,
    /// A separate native process, for anything that needs native code.
    /// Only a host that can launch one in a sandbox loads it.
    Process,
    /// A host-owned compatibility worker with private storage and mediated
    /// network access. Only an explicitly selected adapter can load it.
    Bridge,
}

/// What a plugin asks to be able to do.
///
/// The user approves them on install. What is not here cannot be done: there
/// is no "everything else" capability.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Capability {
    /// Reach the network. A WASM plugin reaches only these domains, checked
    /// on each request; a process plugin gets the whole network when it
    /// names at least one and none when it names none.
    Network { domains: Vec<String> },
    /// Keep things in its own store.
    Storage,
    /// Read the library. Never write it.
    LibraryRead,
    /// Read catalogs exposed by other enabled plugins through the host.
    PluginsRead,
    /// Create and fill playlists in destinations explicitly selected for a job.
    PlaylistsWrite,
    /// Write files into one folder explicitly selected for this plugin.
    FolderWrite,
    /// Register a source with its catalogue.
    RegisterSource,
    /// Contribute a panel to the interface, as a descriptor.
    RegisterPanel,
    /// Load trusted QML in the host process, outside the process sandbox.
    /// This grants full application access, including the player and files.
    TrustedUi { entry: String },
    /// Run a packaged desktop helper outside the plugin sandbox.
    DesktopCompanion { entry: String },
    /// Register a command the user can trigger.
    RegisterCommand,
    /// Supply processing parameters for local PCM playback.
    ProcessAudio,
    /// The compatibility guest receives its own account credentials. They
    /// remain encrypted at rest and scoped to this installation.
    GuestCredentials,
    /// It handles its own account: it authenticates itself and keeps its
    /// credential wherever it likes. Chilpa does not see it, does not put
    /// it in its requests and cannot delete it.
    ///
    /// It exists because there are libraries that speak a service's own
    /// protocol and **authenticate themselves**: they need raw sockets and
    /// the credential in their hands. With those the normal invariant --
    /// the plugin uses the credential but never holds it -- cannot be
    /// upheld, and pretending it can would be worse than saying so.
    ///
    /// It only makes sense with [`Runtime::Process`]: a WASM plugin has
    /// neither sockets nor a disk of its own, so it could handle nothing.
    ///
    /// `keyring` says **where** it keeps it. If true, in the system keyring
    /// under its own name -- an entry of its own, separate from Chilpa's,
    /// never the same one. If false, wherever it decides, which may be a
    /// plaintext file.
    ///
    /// **It is a declaration, not a guarantee.** The other capabilities
    /// Chilpa enforces as far as the runtime lets it: a WASM plugin does not
    /// reach a domain off its list, full stop. This one it cannot check at
    /// all, because it is precisely about what happens beyond its reach.
    /// That is why the user is told what it is: what the plugin says about
    /// itself.
    OwnAccount {
        #[serde(default)]
        keyring: bool,
    },
}

impl Capability {
    /// What it asks for, said so someone can approve it or refuse it.
    ///
    /// It is in words and not JSON on purpose: a list of `{"type":
    /// "network"}` is not an informed decision, it is paperwork.
    pub fn describe(&self) -> String {
        match self {
            Capability::Network { domains } => {
                if domains.iter().any(|domain| domain == "*") {
                    chilpa_i18n::t("Network access, including authentication, artwork and audio servers discovered by the plugin")
                } else { chilpa_i18n::t_args("reach the internet, only {}", &[&domains.join(", ")]) }
            }
            Capability::Storage => chilpa_i18n::t("keep things of its own on disk"),
            Capability::LibraryRead => {
                chilpa_i18n::t("read your library, without being able to change it")
            }
            Capability::PluginsRead => chilpa_i18n::t("read catalogs from other enabled plugins, without accessing their credentials"),
            Capability::PlaylistsWrite => chilpa_i18n::t("create playlists in destinations you select for an import"),
            Capability::FolderWrite => chilpa_i18n::t("write downloaded files into the folder you select for this plugin"),
            Capability::RegisterSource => {
                chilpa_i18n::t("bring catalogue: search for and fetch music")
            }
            Capability::RegisterPanel => chilpa_i18n::t("put a panel of its own in the window"),
            Capability::DesktopCompanion { .. } => chilpa_i18n::t("run a desktop helper outside the plugin sandbox, with access to your files, browser and network"),
            Capability::TrustedUi { .. } => chilpa_i18n::t("run a trusted interface inside Chilpa, outside the plugin sandbox, with full access to the application, player, files and network"),
            Capability::RegisterCommand => chilpa_i18n::t("add a command you trigger"),
            Capability::ProcessAudio => chilpa_i18n::t("process PCM audio with equalization and stereo controls"),
            Capability::GuestCredentials => chilpa_i18n::t(
                "let this plugin handle its own sign-in secrets, encrypted on disk and separate from other plugins",
            ),
            // It is worded differently from the rest on purpose: it is
            // the only one that leaves Chilpa out, and approving it
            // should not feel like approving a panel. And it says "says
            // it", because that is the only honest wording: Chilpa
            // cannot check it.
            Capability::OwnAccount { keyring: true } => chilpa_i18n::t(
                "handle your account itself, outside Chilpa: it says it keeps your \
                 credential in the system keyring, under its own name. Chilpa does not \
                 see it, cannot delete it and cannot check any of this",
            ),
            Capability::OwnAccount { keyring: false } => chilpa_i18n::t(
                "handle your account itself, outside Chilpa: your credential ends up \
                 wherever it decides, which may be a plaintext file. Chilpa does not see \
                 it, cannot delete it and cannot check any of this",
            ),
        }
    }

    /// The same, for a plugin of that runtime. A process given the network
    /// reaches any address, so its domains are named but not promised.
    pub fn describe_for(&self, runtime: Runtime) -> String {
        match (self, runtime) {
            (Capability::Network { domains }, Runtime::Process) => chilpa_i18n::t_args(
                "reach any address on the internet: it names {}, but a process plugin is not held to that list",
                &[&domains.join(", ")],
            ),
            _ => self.describe(),
        }
    }
}

/// What a plugin says about itself.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Manifest {
    /// Identity, as a reversed domain: `com.example.my-plugin`.
    pub id: String,
    /// What it is called for the user.
    pub name: String,
    /// Its version, which is its own and matters to us only to show it.
    pub version: String,
    /// Display attribution supplied by the package.
    #[serde(default)]
    pub author: String,
    /// Which version of Chilpa's API it works with.
    pub api_version: u32,
    pub kind: Kind,
    #[serde(default)]
    pub runtime: Runtime,
    /// How an account is connected on that source, if it needs one.
    ///
    /// The plugin declares the endpoints, but Chilpa runs the flow: the
    /// token never passes through its hands (ADR-008).
    #[serde(default)]
    pub auth: Option<chilpa_auth::Auth>,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// True if this source can deliver audio for Chilpa to play.
    ///
    /// There are large services whose API lets you search and browse but
    /// **never** hands audio bytes to a third party: they only control
    /// their own player. Such a source is declared here, and its results
    /// come out marked unplayable from the start instead of every click
    /// failing. It is not a limitation of ours and it is not hidden.
    #[serde(default = "yes")]
    pub delivers_audio: bool,
    /// What it is, in a sentence, for the list of installed plugins: where
    /// its catalogue comes from, what it needs.
    #[serde(default)]
    pub description: String,
    /// The name of the icon its entry in the window is drawn with, when it
    /// has one. It is a hint: a name the window does not know gets the
    /// generic icon.
    #[serde(default)]
    pub icon: String,
    /// Optional artwork for source-owned playlist folders.
    #[serde(default)]
    pub folder_icon: String,
}

fn yes() -> bool {
    true
}

/// Why a manifest was not accepted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ManifestError {
    /// It is not JSON, or it is missing something with no default.
    Unreadable(String),
    /// The `id` works neither as an identity nor as a folder name.
    BadId(String),
    /// A required field came in empty.
    Empty(&'static str),
    /// It asks for an API version this Chilpa does not understand.
    ApiIncompatible { wants: u32, have: u32 },
    /// It asks for a runtime that does not exist yet.
    RuntimeNotImplemented(Runtime),
    /// A domain on the network list is not a domain.
    BadDomain(String),
    /// How it says the account connects does not work.
    BadAuth(String),
    /// A trusted interface must name one portable QML file in its package.
    BadDisplay,
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::BadDisplay => write!(f, "{}", chilpa_i18n::t("a trusted interface requires one relative QML entry, a process runtime and a panel registration")),
            ManifestError::BadAuth(e) => {
                write!(f, "{}", chilpa_i18n::t_args("how the account connects does not work: {}", &[&e.to_string()]))
            }
            ManifestError::Unreadable(e) => {
                write!(f, "{}", chilpa_i18n::t_args("the manifest is not understood: {}", &[e]))
            }
            ManifestError::BadId(id) => write!(
                f,
                "{}",
                chilpa_i18n::t_args(
                    "\"{}\" does not work as an id: it is used as a folder name, so it goes \
                     in lowercase, with dots, dashes or digits, and no slashes and no \
                     double dots",
                    &[id],
                )
            ),
            ManifestError::Empty(field) => {
                // The field is marked where the error is made.
                write!(f, "{}", chilpa_i18n::t_args("{} is missing", &[&chilpa_i18n::t(field)]))
            }
            ManifestError::ApiIncompatible { wants, have } => write!(
                f,
                "{}",
                chilpa_i18n::t_args(
                    "it asks for API version {} and this Chilpa understands {}; it does \
                     not load",
                    &[&wants.to_string(), &have.to_string()],
                )
            ),
            ManifestError::RuntimeNotImplemented(r) => {
                let runtime = format!("{r:?}");
                write!(
                    f,
                    "{}",
                    chilpa_i18n::t_args(
                        "it asks for the {} runtime, which does not exist yet",
                        &[&runtime],
                    )
                )
            }
            ManifestError::BadDomain(d) => {
                write!(
                    f,
                    "{}",
                    chilpa_i18n::t_args(
                        "\"{}\" is not a domain permission can be given to",
                        &[d],
                    )
                )
            }
        }
    }
}

impl Manifest {
    /// Reads a manifest and validates it whole.
    pub fn parse(json: &str) -> Result<Self, ManifestError> {
        Self::parse_for_runtime(json, Runtime::Wasm)
    }

    /// The host selects the available adapter before reading repository
    /// metadata. A manifest cannot choose an executable or enable a runtime.
    pub fn parse_for_runtime(json: &str, available: Runtime) -> Result<Self, ManifestError> {
        let m: Manifest =
            serde_json::from_str(json).map_err(|e| ManifestError::Unreadable(e.to_string()))?;
        m.validate(available)?;
        Ok(m)
    }

    fn validate(&self, available: Runtime) -> Result<(), ManifestError> {
        if self.name.trim().is_empty() {
            return Err(ManifestError::Empty(chilpa_i18n::mark("the name")));
        }
        if self.version.trim().is_empty() {
            return Err(ManifestError::Empty(chilpa_i18n::mark("the version")));
        }
        if !valid_id(&self.id) {
            return Err(ManifestError::BadId(self.id.clone()));
        }
        if self.api_version != API_VERSION {
            return Err(ManifestError::ApiIncompatible {
                wants: self.api_version,
                have: API_VERSION,
            });
        }
        if self.runtime != available {
            return Err(ManifestError::RuntimeNotImplemented(self.runtime));
        }
        if self.has(&Capability::GuestCredentials) && (self.runtime != Runtime::Bridge || !self.can_store()) {
            return Err(ManifestError::BadAuth("guest credentials require an isolated bridge and private storage".into()));
        }
        for c in &self.capabilities {
            if let Capability::DesktopCompanion { entry } = c {
                if self.runtime != Runtime::Process || !valid_package_entry(entry)
                    || self.capabilities.iter().filter(|c| matches!(c, Capability::DesktopCompanion { .. })).count() != 1 {
                    return Err(ManifestError::BadDisplay);
                }
            }
            if let Capability::TrustedUi { entry } = c {
                if self.runtime != Runtime::Process || !self.has(&Capability::RegisterPanel)
                    || !valid_display_entry(entry)
                    || self.capabilities.iter().filter(|c| matches!(c, Capability::TrustedUi { .. })).count() != 1
                {
                    return Err(ManifestError::BadDisplay);
                }
            }
            if let Capability::Network { domains } = c {
                for d in domains {
                    if !valid_domain(d) && !(self.runtime == Runtime::Bridge && d == "*") {
                        return Err(ManifestError::BadDomain(d.clone()));
                    }
                }
            }
        }
        // It is checked here and not at connect time: a plugin that would
        // send the user to type their password over http is not installed,
        // it does not fail halfway through the flow with the browser
        // already open.
        if let Some(a) = &self.auth {
            if let Some(e) = a.problem() {
                return Err(ManifestError::BadAuth(e));
            }
        }
        // A WASM plugin has neither sockets nor a disk of its own: it could
        // not handle an account even if it said it could. It is refused at
        // install, not ignored in silence.
        if self.runtime != Runtime::Process
            && self.capabilities.iter().any(|c| matches!(c, Capability::OwnAccount { .. }))
        {
            return Err(ManifestError::BadAuth(
                chilpa_i18n::mark(
                    "it says it handles its own account, but only a separate process \
                     plugin can do that: in WASM there are no sockets and no disk of its \
                     own",
                )
                    .into(),
            ));
        }
        Ok(())
    }

    /// The domains it may reach. Empty means none.
    pub fn allowed_domains(&self) -> Vec<&str> {
        self.capabilities
            .iter()
            .filter_map(|c| match c {
                Capability::Network { domains } => Some(domains.iter().map(String::as_str)),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// True if it asked for that capability.
    pub fn has(&self, which: &Capability) -> bool {
        self.capabilities.contains(which)
    }

    /// True if it can keep things.
    pub fn can_store(&self) -> bool {
        self.capabilities.iter().any(|c| matches!(c, Capability::Storage))
    }

    /// True if it can reach the network.
    pub fn can_go_out(&self) -> bool {
        !self.allowed_domains().is_empty()
    }

    /// What it asks for, in words, as its runtime holds it to them.
    pub fn permissions(&self) -> Vec<String> {
        self.capabilities.iter().map(|capability| capability.describe_for(self.runtime)).collect()
    }

    /// What the user approved when they said yes (ADR-008).
    ///
    /// It is the plugin's kind and what it asks for, not the whole manifest:
    /// bumping a version without asking for anything new has no reason to ask
    /// again, but adding a domain does. It is compared as is, so a change can
    /// be shown by saying what is new.
    pub fn asks_for(&self) -> Asked {
        let mut capabilities = self.capabilities.clone();
        capabilities.sort_by_key(|c| c.describe());
        Asked { kind: self.kind, runtime: self.runtime, capabilities, auth: self.auth.clone() }
    }

    /// True if an account has to be connected before it is good for anything.
    pub fn needs_account(&self) -> bool {
        self.auth.is_some()
    }
}

fn valid_display_entry(entry: &str) -> bool {
    entry.ends_with(".qml") && valid_package_entry(entry)
}

fn valid_package_entry(entry: &str) -> bool {
    !entry.is_empty() && entry.len() <= 256
        && entry.split('/').all(|part| !part.is_empty() && part != "." && part != ".."
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
}

/// What is approved of a plugin, and what is kept to know whether it still
/// holds.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Asked {
    pub kind: Kind,
    /// Old approvals describe the native runtime. Moving to a compatibility
    /// worker changes the trust boundary even with identical capabilities.
    #[serde(default)]
    pub runtime: Runtime,
    pub capabilities: Vec<Capability>,
    /// How the account connects. It is part of what was approved because
    /// changing where the user is sent to type their password is the last
    /// thing that should happen without them seeing it again.
    #[serde(default)]
    pub auth: Option<chilpa_auth::Auth>,
}

/// Names exactly the manifest of these bytes.
pub fn revision(manifest: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(manifest))
}

/// The manifest in a plugin's folder and its revision, of the same bytes.
/// `None` when there is none: one that is there and cannot be read is not
/// that.
pub fn installed(folder: &std::path::Path, runtime: Runtime) -> Result<Option<(Manifest, String)>, String> {
    let bytes = match std::fs::read(folder.join("manifest.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let text = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
    let manifest = Manifest::parse_for_runtime(text, runtime).map_err(|error| error.to_string())?;
    Ok(Some((manifest, revision(&bytes))))
}

impl Asked {
    /// Whether two ask for the same, neither more nor less. The order they
    /// say it in, of the capabilities or of the domains of one, is no
    /// difference.
    pub fn same_as(&self, other: &Asked) -> bool {
        let sorted = |asked: &Asked| {
            let mut asked = asked.clone();
            for capability in &mut asked.capabilities {
                if let Capability::Network { domains } = capability {
                    domains.sort();
                    domains.dedup();
                }
            }
            asked
        };
        let (one, other) = (sorted(self), sorted(other));
        one.beyond(&other).is_empty() && other.beyond(&one).is_empty()
    }

    /// What it asks for now that was not approved. Empty means the earlier
    /// approval is enough.
    pub fn beyond(&self, approved: &Asked) -> Vec<String> {
        if self.kind != approved.kind {
            return vec![chilpa_i18n::t_args("be a plugin of another kind: {}", &[&format!("{:?}", self.kind)])];
        }
        let mut out: Vec<String> = self
            .capabilities
            .iter()
            .filter(|c| !approved.capabilities.contains(c))
            .map(|c| c.describe_for(self.runtime))
            .collect();
        if self.runtime != approved.runtime {
            out.push(chilpa_i18n::t("run through a different plugin runtime"));
        }
        if self.auth != approved.auth {
            out.push(match &self.auth {
                Some(a) if a.host().is_empty() => chilpa_i18n::t("keep a credential of yours"),
                Some(a) => {
                    chilpa_i18n::t_args("send you to grant permission at {}", &[&a.host()])
                }
                None => chilpa_i18n::t("stop using the account it had"),
            });
        }
        out
    }
}

/// An id works if it can be used as a folder name without thinking.
///
/// No slashes, no `..`, no uppercase -- two ids differing only in case
/// would be the same folder on a system that does not distinguish -- and
/// nothing empty between dots.
fn valid_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 128 {
        return false;
    }
    if !id.contains('.') {
        return false;
    }
    if id.starts_with('.') || id.ends_with('.') || id.contains("..") {
        return false;
    }
    id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// A domain works if it is a host name, not a wildcard and not a URL.
fn valid_domain(d: &str) -> bool {
    if d.is_empty() || d.len() > 253 || d.contains('/') || d.contains(':') {
        return false;
    }
    // No wildcards: "*" or "*.something" is asking permission for
    // everything or for a whole tree, and that cannot be reviewed at a
    // glance.
    if d.contains('*') {
        return false;
    }
    if !d.contains('.') || d.starts_with('.') || d.ends_with('.') || d.contains("..") {
        return false;
    }
    d.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> String {
        r#"{
            "id": "com.example.test",
            "name": "Test",
            "version": "0.1.0",
            "api_version": 1,
            "kind": "source",
            "capabilities": [
                {"type": "network", "domains": ["api.example.com"]},
                {"type": "storage"}
            ]
        }"#
        .to_string()
    }

    #[test]
    fn lyrics_are_not_a_kind_of_plugin() {
        // Lyrics are Chilpa's own. A manifest that asks to be a lyrics
        // plugin is not understood, so it does not load.
        assert!(Manifest::parse(&base().replace(r#""kind": "source""#, r#""kind": "lyrics""#)).is_err());
    }

    #[test]
    fn a_good_manifest_is_read_in_full() {
        let m = Manifest::parse(&base()).expect("it is valid");
        assert_eq!(m.id, "com.example.test");
        assert_eq!(m.kind, Kind::Source);
        assert_eq!(m.runtime, Runtime::Wasm, "the default runtime is wasm");
        assert_eq!(m.allowed_domains(), vec!["api.example.com"]);
        assert!(m.can_store() && m.can_go_out());
    }

    #[test]
    fn with_no_capabilities_it_can_do_nothing() {
        let json = base().replace(
            r#""capabilities": [
                {"type": "network", "domains": ["api.example.com"]},
                {"type": "storage"}
            ]"#,
            r#""capabilities": []"#,
        );
        let m = Manifest::parse(&json).unwrap();
        assert!(!m.can_go_out(), "with no network declared there is no network");
        assert!(!m.can_store());
    }

    #[test]
    fn an_unknown_capability_is_not_ignored() {
        // Fail closed: if what it asks for is unknown, whether it is
        // dangerous cannot be known.
        let json = base().replace(r#"{"type": "storage"}"#, r#"{"type": "read_the_whole_disk"}"#);
        let e = Manifest::parse(&json).expect_err("it is not accepted");
        assert!(matches!(e, ManifestError::Unreadable(_)), "{e}");
    }

    #[test]
    fn a_different_api_version_does_not_load() {
        let json = base().replace(r#""api_version": 1"#, r#""api_version": 99"#);
        let e = Manifest::parse(&json).expect_err("it is not accepted");
        assert_eq!(e, ManifestError::ApiIncompatible { wants: 99, have: 1 });
        assert!(e.to_string().contains("it does not load"), "{e}");
    }

    #[test]
    fn an_id_that_cannot_be_a_folder_does_not_pass() {
        for bad in [
            "no-dot",
            "../escape",
            "with/slash",
            "With.Uppercase",
            ".starts.with.a.dot",
            "ends.with.a.dot.",
            "double..dot",
            "",
        ] {
            let json = base().replace("com.example.test", bad);
            assert!(
                matches!(Manifest::parse(&json), Err(ManifestError::BadId(_))),
                "\"{bad}\" should not pass"
            );
        }
        // And one that does.
        let json = base().replace("com.example.test", "org.my-service.plugin2");
        assert!(Manifest::parse(&json).is_ok());
    }

    #[test]
    fn a_wildcard_in_the_domains_does_not_pass() {
        for bad in ["*", "*.example.com", "https://api.example.com", "api.example.com/v1", "localhost"] {
            let json = base().replace("api.example.com", bad);
            assert!(
                matches!(Manifest::parse(&json), Err(ManifestError::BadDomain(_))),
                "\"{bad}\" should not pass"
            );
        }
    }

    #[test]
    fn only_the_compatibility_runtime_accepts_an_explicit_full_network_grant() {
        let mut value: serde_json::Value = serde_json::from_str(&base()).unwrap();
        value["runtime"] = serde_json::json!("bridge");
        value["capabilities"] = serde_json::json!([{"type":"network","domains":["*"]}]);
        assert!(Manifest::parse_for_runtime(&value.to_string(), Runtime::Bridge).is_ok());
        assert!(Manifest::parse(&value.to_string()).is_err());
    }

    #[test]
    fn a_wasm_plugin_cannot_claim_it_manages_its_own_account() {
        // It has neither sockets nor a disk of its own: saying so would be
        // a lie, and it is refused at install instead of ignored.
        let e = Manifest::parse(
            r#"{"id":"com.a.b","name":"One","version":"1","api_version":1,"kind":"source",
                "capabilities":[{"type":"own_account"}]}"#,
        )
        .unwrap_err();
        assert!(e.to_string().contains("separate process"), "{e}");
    }

    #[test]
    fn managing_its_own_account_is_said_plainly_and_not_like_the_others() {
        // It is the only capability that leaves Chilpa out. Approving it
        // should not feel like approving a panel.
        // Keeping it in the system keyring is better news than keeping
        // it just anywhere, and it is worded differently.
        let in_keyring = Capability::OwnAccount { keyring: true }.describe();
        assert!(in_keyring.contains("system keyring"), "{in_keyring}");
        assert!(in_keyring.contains("its own name"), "separate from Chilpa's: {in_keyring}");

        let anywhere = Capability::OwnAccount { keyring: false }.describe();
        assert!(anywhere.contains("plaintext file"), "{anywhere}");

        // Both say the same thing underneath, including that it is not checked.
        for said in [in_keyring, anywhere] {
            assert!(said.contains("outside Chilpa"), "{said}");
            assert!(said.contains("does not see it"), "{said}");
            assert!(said.contains("delete"), "{said}");
            assert!(said.contains("check"), "it is a declaration, not a guarantee: {said}");
        }
    }

    #[test]
    fn the_process_runtime_is_refused_and_says_why() {
        let json = base().replace(r#""kind": "source""#, r#""kind": "source", "runtime": "process""#);
        let e = Manifest::parse(&json).expect_err("does not exist yet");
        assert!(e.to_string().contains("does not exist yet"), "{e}");
    }

    #[test]
    fn a_process_plugin_is_not_promised_the_per_domain_limit() {
        let wasm = Manifest::parse(&base()).unwrap();
        assert!(wasm.permissions().contains(&"reach the internet, only api.example.com".to_string()), "{:?}", wasm.permissions());
        let json = base().replace(r#""kind": "source""#, r#""kind": "source", "runtime": "process""#);
        let process = Manifest::parse_for_runtime(&json, Runtime::Process).unwrap();
        let said = process.permissions();
        assert!(said.iter().any(|p| p.contains("any address") && p.contains("api.example.com")), "{said:?}");
        assert!(!said.iter().any(|p| p.contains("only api.example.com")), "{said:?}");
        let nothing = Asked { kind: process.kind, runtime: Runtime::Process, capabilities: Vec::new(), auth: None };
        let asked = process.asks_for().beyond(&nothing);
        assert!(asked.iter().any(|p| p.contains("any address")), "the approval says the same: {asked:?}");
    }

    #[test]
    fn a_manifest_that_is_not_json_is_refused_with_its_reason() {
        let e = Manifest::parse("this is not json").expect_err("it is not json");
        assert!(matches!(e, ManifestError::Unreadable(_)));
        let e = Manifest::parse(r#"{"id": "com.a.b"}"#).expect_err("it is missing fields");
        assert!(matches!(e, ManifestError::Unreadable(_)), "{e}");
    }

    #[test]
    fn a_manifest_that_is_there_and_cannot_be_read_is_not_one_that_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(installed(folder.path(), Runtime::Wasm), Ok(None));
        std::fs::create_dir(folder.path().join("manifest.json")).unwrap();
        assert!(installed(folder.path(), Runtime::Wasm).is_err(), "one that cannot be opened");
        std::fs::remove_dir(folder.path().join("manifest.json")).unwrap();
        std::fs::write(folder.path().join("manifest.json"), b"\xff").unwrap();
        assert!(installed(folder.path(), Runtime::Wasm).is_err());
        std::fs::write(folder.path().join("manifest.json"), base()).unwrap();
        let (manifest, named) = installed(folder.path(), Runtime::Wasm).unwrap().unwrap();
        assert_eq!((manifest, named.len()), (Manifest::parse(&base()).unwrap(), 64));
        assert_ne!(named, revision(b"{}"));
    }

    #[test]
    fn two_that_ask_for_the_same_in_another_order_ask_for_the_same() {
        let asks = |capabilities: &[Capability]| Asked { kind: Kind::Source, runtime: Runtime::Process, capabilities: capabilities.to_vec(), auth: None };
        let network = |domains: &[&str]| Capability::Network { domains: domains.iter().map(|domain| domain.to_string()).collect() };
        let one = asks(&[Capability::Storage, network(&["a.example", "b.example"])]);
        assert!(one.same_as(&asks(&[network(&["b.example", "a.example", "a.example"]), Capability::Storage])));
        for other in [asks(&[Capability::Storage, network(&["a.example"])]), asks(&[network(&["a.example", "b.example"])]),
            asks(&[Capability::Storage, network(&["a.example", "b.example"]), Capability::LibraryRead])] {
            assert!(!one.same_as(&other) && !other.same_as(&one), "neither more nor less: {other:?}");
        }
    }

    #[test]
    fn an_empty_name_or_version_does_not_pass() {
        let json = base().replace(r#""name": "Test""#, r#""name": "   ""#);
        assert_eq!(Manifest::parse(&json), Err(ManifestError::Empty(chilpa_i18n::mark("the name"))));
        let json = base().replace(r#""version": "0.1.0""#, r#""version": """#);
        assert_eq!(Manifest::parse(&json), Err(ManifestError::Empty(chilpa_i18n::mark("the version"))));
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::*;
    use serde_json::json;
    fn manifest(entry: &str, runtime: &str) -> String {
        json!({"id":"app.example.browser","name":"Browser source","version":"1","api_version":1,
            "kind":"source","runtime":runtime,"capabilities":[{"type":"desktop_companion","entry":entry}]}).to_string()
    }
    #[test]
    fn desktop_execution_requires_a_process_and_a_relative_package_entry() {
        assert!(Manifest::parse_for_runtime(&manifest("browser/helper", "process"), Runtime::Process).is_ok());
        for entry in ["", "/bin/sh", "../helper", "browser/../../helper", "a\\b", "./helper"] {
            assert!(Manifest::parse_for_runtime(&manifest(entry, "process"), Runtime::Process).is_err());
        }
        assert!(Manifest::parse_for_runtime(&manifest("helper", "wasm"), Runtime::Wasm).is_err());
    }
    #[test]
    fn adding_desktop_execution_invalidates_an_old_approval() {
        let mut new = Manifest::parse_for_runtime(&manifest("browser/helper", "process"), Runtime::Process).unwrap();
        let approved = new.asks_for();
        new.capabilities.clear();
        assert_ne!(approved, new.asks_for());
    }
}
