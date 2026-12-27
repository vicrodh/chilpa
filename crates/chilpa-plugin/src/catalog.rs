//! Data-only catalog readers. Reading a catalog never executes a package.

use crate::manifest::{Asked, Capability, Kind, Runtime};
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};

pub const MAX_CATALOG_BYTES: usize = 1024 * 1024;
pub const MAX_CATALOG_ENTRIES: usize = 5000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Digest {
    pub algorithm: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub author: String,
    pub repository: String,
    pub package: String,
    pub digest: Digest,
    pub adapter: String,
    /// Catalog problems prevent installation but remain visible in the list.
    pub problem: String,
    /// The catalog offered a build for this operating system and
    /// architecture. Catalogs name no runtime, and only a process plugin
    /// ships per platform; a portable package, and a cache written before
    /// this field, read false.
    #[serde(default)]
    pub platform_build: bool,
    /// What the plugin is for. Here and below, `None` is a catalog that does
    /// not say, or says it in a way this version does not understand.
    #[serde(default, deserialize_with = "understood")]
    pub kind: Option<Kind>,
    /// What the package's manifest will ask for. `None` is not "nothing": a
    /// plugin that asks for nothing has an empty list.
    #[serde(default, deserialize_with = "understood")]
    pub permissions: Option<Vec<Capability>>,
    /// The size of the package this entry names.
    #[serde(default, deserialize_with = "understood")]
    pub package_bytes: Option<u64>,
    /// What the plugin downloads by itself once it is on, such as models.
    /// Zero is a plugin that downloads nothing more.
    #[serde(default, deserialize_with = "understood")]
    pub extra_bytes: Option<u64>,
}

/// A value read whole or not at all. One capability this version does not
/// know makes the list unknown, never a shorter one, and costs the catalog
/// nothing else.
fn understood<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(from)?).ok())
}

impl CatalogEntry {
    /// What the package will ask for, to show before it is downloaded and to
    /// set beside its manifest after. `None` when the catalog leaves out the
    /// kind or the permissions. Only a process plugin ships per platform. An
    /// account the manifest connects is not in a catalog, so there it differs.
    pub fn asks_for(&self) -> Option<Asked> {
        let runtime = if self.platform_build { Runtime::Process } else { Runtime::Wasm };
        Some(Asked { kind: self.kind?, runtime, capabilities: self.permissions.clone()?, auth: None })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogError { TooLarge, Invalid, Unsupported }

pub fn repository_url(input: &str) -> Result<String, CatalogError> {
    if input.len() > 4096 { return Err(CatalogError::TooLarge); }
    let mut url = url::Url::parse(input.trim()).map_err(|_| CatalogError::Invalid)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
        || !url.username().is_empty() || url.password().is_some() {
        return Err(CatalogError::Invalid);
    }
    url.set_fragment(None);
    Ok(url.to_string())
}

pub fn redirect_url(base: &str, location: &str) -> Result<String, CatalogError> {
    let base = url::Url::parse(base).map_err(|_| CatalogError::Invalid)?;
    let joined = base.join(location).map_err(|_| CatalogError::Invalid)?;
    repository_url(joined.as_str())
}

pub fn read_catalog(bytes: &[u8], language: &str) -> Result<Vec<CatalogEntry>, CatalogError> {
    if bytes.len() > MAX_CATALOG_BYTES { return Err(CatalogError::TooLarge); }
    let text = std::str::from_utf8(bytes).map_err(|_| CatalogError::Invalid)?;
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let entries = if text.starts_with('<') {
        read_extensions(text, language)?
    } else {
        read_native(text)?
    };
    if entries.len() > MAX_CATALOG_ENTRIES { return Err(CatalogError::TooLarge); }
    Ok(entries.into_iter().map(validate_entry).collect())
}

fn validate_entry(mut entry: CatalogEntry) -> CatalogEntry {
    let digest_length = match entry.digest.algorithm.as_str() { "sha256" => 64, "sha1" => 40, _ => 0 };
    if entry.id.is_empty() || entry.id.len() > 256 || entry.name.trim().is_empty() {
        entry.problem = "The catalog does not provide a valid plugin identity.".into();
    } else if repository_url(&entry.package).is_err() {
        entry.problem = "The catalog does not provide a usable package URL.".into();
    } else if digest_length == 0 || entry.digest.value.len() != digest_length
        || !entry.digest.value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        entry.problem = "The catalog does not provide a supported package checksum.".into();
    }
    entry.digest.value.make_ascii_lowercase();
    entry
}

#[derive(Deserialize)]
struct NativeCatalog { version: u32, plugins: Vec<NativeEntry> }
#[derive(Deserialize)]
struct ApiRange { min: u32, max: u32 }
#[derive(Deserialize)]
struct NativeEntry {
    id: String, name: String, repository: String, package: String, sha256: String,
    api: ApiRange,
    #[serde(default)] version: String,
    #[serde(default)] description: String,
    #[serde(default)] author: String,
    #[serde(default)] category: String,
    #[serde(default)] packages: std::collections::BTreeMap<String, NativePackage>,
    #[serde(default, deserialize_with = "understood")] kind: Option<Kind>,
    #[serde(default, deserialize_with = "understood")] permissions: Option<Vec<Capability>>,
    #[serde(default, deserialize_with = "understood")] package_bytes: Option<u64>,
    #[serde(default, deserialize_with = "understood")] extra_bytes: Option<u64>,
}

#[derive(Deserialize)]
struct NativePackage {
    package: String, sha256: String,
    #[serde(default, deserialize_with = "understood")] package_bytes: Option<u64>,
}

fn read_native(text: &str) -> Result<Vec<CatalogEntry>, CatalogError> {
    read_native_for_platform(text, &format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH))
}

fn read_native_for_platform(text: &str, platform: &str) -> Result<Vec<CatalogEntry>, CatalogError> {
    let catalog: NativeCatalog = serde_json::from_str(text).map_err(|_| CatalogError::Invalid)?;
    if catalog.version != 1 { return Err(CatalogError::Unsupported); }
    if catalog.plugins.len() > MAX_CATALOG_ENTRIES { return Err(CatalogError::TooLarge); }
    Ok(catalog.plugins.into_iter().filter_map(|mut entry| {
        let problem = if entry.api.min <= crate::API_VERSION && entry.api.max >= crate::API_VERSION { String::new() }
            else { "This plugin requires another version of the plugin API.".into() };
        let platform_build = !entry.packages.is_empty();
        if platform_build {
            match entry.packages.remove(platform) {
                Some(package) => {
                    entry.package = package.package;
                    entry.sha256 = package.sha256;
                    entry.package_bytes = package.package_bytes;
                }
                None => return None,
            }
        }
        Some(CatalogEntry {
            id: entry.id, name: entry.name, version: entry.version, description: entry.description,
            author: entry.author, category: entry.category, repository: entry.repository, package: entry.package,
            digest: Digest { algorithm: "sha256".into(), value: entry.sha256 }, adapter: "native".into(), problem, platform_build,
            kind: entry.kind, permissions: entry.permissions, extra_bytes: entry.extra_bytes,
            // No package is empty: a zero is a size nobody filled in.
            package_bytes: entry.package_bytes.filter(|bytes| *bytes > 0),
        })
    }).collect())
}

#[derive(Deserialize)]
struct Extensions { #[serde(default)] plugins: ExtensionList }
#[derive(Default, Deserialize)]
struct ExtensionList { #[serde(default, rename = "plugin")] entries: Vec<Extension> }
#[derive(Deserialize)]
struct Localized {
    #[serde(rename = "@lang", default)] language: String,
    #[serde(rename = "$text", default)] text: String,
}
#[derive(Deserialize)]
struct Extension {
    #[serde(rename = "@name")] name: String,
    #[serde(rename = "@version", default)] version: String,
    #[serde(rename = "@creator", default)] author: String,
    #[serde(rename = "@category", default)] category: String,
    #[serde(rename = "@link", default)] repository: String,
    #[serde(rename = "@url", default)] package: String,
    #[serde(rename = "@sha", default)] sha: String,
    #[serde(default)] title: Vec<Localized>,
    #[serde(default, rename = "desc")] descriptions: Vec<Localized>,
}

fn localized(values: &[Localized], language: &str) -> String {
    values.iter().find(|value| value.language.eq_ignore_ascii_case(language))
        .or_else(|| values.iter().find(|value| value.language.eq_ignore_ascii_case("EN")))
        .or_else(|| values.first()).map(|value| value.text.trim().to_string()).unwrap_or_default()
}

fn read_extensions(text: &str, language: &str) -> Result<Vec<CatalogEntry>, CatalogError> {
    validate_xml(text, b"extensions")?;
    let catalog: Extensions = quick_xml::de::from_str(text).map_err(|_| CatalogError::Invalid)?;
    Ok(catalog.plugins.entries.into_iter().map(|entry| {
        let title = localized(&entry.title, language);
        CatalogEntry { name: if title.is_empty() { entry.name.clone() } else { title }, id: entry.name,
            version: entry.version, author: entry.author, category: entry.category, description: localized(&entry.descriptions, language),
            repository: entry.repository, package: entry.package,
            digest: Digest { algorithm: "sha1".into(), value: entry.sha }, adapter: "perl".into(), problem: String::new(),
            ..CatalogEntry::default() }
    }).collect())
}

pub(crate) fn validate_xml(text: &str, expected_root: &[u8]) -> Result<(), CatalogError> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut depth = 0usize;
    let mut root = false;
    loop {
        match reader.read_event().map_err(|_| CatalogError::Invalid)? {
            Event::DocType(_) => return Err(CatalogError::Invalid),
            Event::Start(tag) => {
                if depth == 0 {
                    if root || tag.name().as_ref() != expected_root { return Err(CatalogError::Unsupported); }
                    root = true;
                }
                depth += 1;
                if depth > 32 { return Err(CatalogError::TooLarge); }
            }
            Event::End(_) => { depth = depth.checked_sub(1).ok_or(CatalogError::Invalid)?; }
            Event::Empty(tag) if depth == 0 => {
                if root || tag.name().as_ref() != expected_root { return Err(CatalogError::Unsupported); }
                root = true;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !root || depth != 0 { return Err(CatalogError::Invalid); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_catalog_is_localized_without_importing_applet_code_or_following_repositories() {
        let xml = br#"<extensions><applets><applet name="Ignored"/></applets><plugins>
            <plugin name="Guest" version="1" category="tools" creator="Author" url="https://example.org/package.zip" sha="0123456789012345678901234567890123456789">
            <title lang="EN">Music &amp; more</title><title lang="ES">Music</title><desc lang="EN">Description</desc></plugin>
            </plugins><repos><repo>https://elsewhere.example/automatic.xml</repo></repos></extensions>"#;
        let entries = read_catalog(xml, "EN").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Music & more");
        assert_eq!(entries[0].adapter, "perl");
        assert_eq!(entries[0].category, "tools");
        assert!(entries[0].problem.is_empty());
        assert_eq!(read_catalog(xml, "ES").unwrap()[0].name, "Music");
    }

    #[test]
    fn native_api_and_package_integrity_are_checked_without_running_anything() {
        let native = format!(r#"{{"version":1,"plugins":[{{"id":"org.example.guest","name":"Guest",
            "repository":"https://example.org/source","package":"https://example.org/package.zip",
            "sha256":"{}","api":{{"min":1,"max":1}}}}]}}"#, "a".repeat(64));
        assert!(read_catalog(native.as_bytes(), "EN").unwrap()[0].problem.is_empty());
        let incompatible = native.replace("\"min\":1", "\"min\":9");
        assert!(!read_catalog(incompatible.as_bytes(), "EN").unwrap()[0].problem.is_empty());
        assert_eq!(read_catalog(br#"{"version":1,"plugins":[]}"#, "EN").unwrap().len(), 0);
    }

    #[test]
    fn external_entities_credentials_and_unbounded_inputs_are_rejected() {
        assert_eq!(read_catalog(br#"<!DOCTYPE extensions [<!ENTITY x SYSTEM "file:///private">]><extensions/>"#, "EN"), Err(CatalogError::Invalid));
        assert_eq!(read_catalog(&vec![b'x'; MAX_CATALOG_BYTES + 1], "EN"), Err(CatalogError::TooLarge));
        assert!(repository_url("https://user:password@example.org/repo").is_err());
        assert!(repository_url("file:///plugins.json").is_err());
        assert_eq!(repository_url(" https://EXAMPLE.org/repo#part ").unwrap(), "https://example.org/repo");
    }

    #[test]
    fn a_platform_package_has_its_own_url_and_checksum() {
        let catalog = serde_json::json!({"version":1,"plugins":[{
            "id":"app.example.worker","name":"Worker","repository":"https://example.org/source",
            "package":"https://example.org/legacy.zip","sha256":"a".repeat(64),"api":{"min":1,"max":1},
            "packages":{
                "linux-x86_64":{"package":"https://example.org/linux.zip","sha256":"b".repeat(64)},
                "macos-aarch64":{"package":"https://example.org/macos.zip","sha256":"c".repeat(64)}
            }
        }]}).to_string();
        let linux = read_native_for_platform(&catalog, "linux-x86_64").unwrap().remove(0);
        assert_eq!(linux.package, "https://example.org/linux.zip");
        assert_eq!(linux.digest.value, "b".repeat(64));
        let mac = read_native_for_platform(&catalog, "macos-aarch64").unwrap().remove(0);
        assert_eq!(mac.package, "https://example.org/macos.zip");
        assert_eq!(mac.digest.value, "c".repeat(64));
        assert!(validate_entry(mac).problem.is_empty());
        for platform in ["windows-x86_64", "macos-x86_64", "linux-aarch64"] {
            assert!(read_native_for_platform(&catalog, platform).unwrap().is_empty());
        }
    }

    #[test]
    fn portable_packages_remain_visible_when_native_packages_have_no_matching_target() {
        let portable = serde_json::json!({"id":"app.example.portable","name":"Portable",
            "repository":"https://example.org/source","package":"https://example.org/plugin.wasm.zip",
            "sha256":"a".repeat(64),"api":{"min":1,"max":1}});
        let mut worker = portable.clone();
        worker["id"] = "app.example.worker".into();
        worker["packages"] = serde_json::json!({"linux-x86_64":{
            "package":"https://example.org/linux.zip","sha256":"b".repeat(64)}});
        let catalog = serde_json::json!({"version":1,"plugins":[worker,portable]}).to_string();
        for platform in ["macos-aarch64", "macos-x86_64", "linux-aarch64", "windows-x86_64"] {
            let entries = read_native_for_platform(&catalog, platform).unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].id, "app.example.portable");
        }
        let both = read_native_for_platform(&catalog, "linux-x86_64").unwrap();
        assert_eq!(both.len(), 2);
        assert!(both[0].platform_build, "a build for this platform is marked");
        assert!(!both[1].platform_build, "a portable package is not");
    }

    /// A catalog of one process plugin, with what `more` adds to its entry
    /// and `build` to its package for Linux.
    fn worker(more: serde_json::Value, build: serde_json::Value) -> CatalogEntry {
        let mut entry = serde_json::json!({"id":"app.example.worker","name":"Worker","repository":"https://example.org/source",
            "package":"https://example.org/legacy.zip","sha256":"a".repeat(64),"api":{"min":1,"max":1},
            "packages":{"linux-x86_64":{"package":"https://example.org/linux.zip","sha256":"b".repeat(64)}}});
        entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        entry["packages"]["linux-x86_64"].as_object_mut().unwrap().extend(build.as_object().unwrap().clone());
        let catalog = serde_json::json!({"version":1,"plugins":[entry]}).to_string();
        validate_entry(read_native_for_platform(&catalog, "linux-x86_64").unwrap().remove(0))
    }

    #[test]
    fn a_catalog_says_the_kind_the_permissions_and_the_sizes() {
        let asks = serde_json::json!([{"type":"network","domains":["models.example.org"]},{"type":"storage"}]);
        let entry = worker(serde_json::json!({"kind":"analyzer","permissions":asks,"package_bytes":1,"extra_bytes":22_000_000}),
            serde_json::json!({"package_bytes":45_000_000}));
        assert_eq!(entry.kind, Some(Kind::Analyzer));
        assert_eq!(entry.permissions, Some(vec![Capability::Network { domains: vec!["models.example.org".into()] }, Capability::Storage]));
        assert_eq!(entry.package_bytes, Some(45_000_000), "the size is of this platform's package");
        assert_eq!(entry.extra_bytes, Some(22_000_000));
        // Every entry goes through the cache before anyone reads it.
        assert_eq!(serde_json::from_value::<CatalogEntry>(serde_json::to_value(&entry).unwrap()).unwrap(), entry);

        let manifest = crate::Manifest::parse_for_runtime(&serde_json::json!({"id":"app.example.worker","name":"Worker","version":"1",
            "api_version":1,"kind":"analyzer","runtime":"process","capabilities":asks}).to_string(), Runtime::Process).unwrap();
        let (shown, asked) = (entry.asks_for().unwrap(), manifest.asks_for());
        assert!(shown.beyond(&asked).is_empty() && asked.beyond(&shown).is_empty(), "what is shown is what the manifest asks for");
    }

    #[test]
    fn a_catalog_that_does_not_say_is_unknown_and_never_nothing() {
        let old = worker(serde_json::json!({}), serde_json::json!({}));
        assert!(old.problem.is_empty(), "it still installs");
        assert_eq!((old.kind, &old.permissions, old.package_bytes, old.extra_bytes), (None, &None, None, None));
        assert_eq!(old.asks_for(), None);
        // The size of another package is not this one's.
        assert_eq!(worker(serde_json::json!({"package_bytes":45_000_000}), serde_json::json!({})).package_bytes, None);
        assert_eq!(worker(serde_json::json!({}), serde_json::json!({"package_bytes":0})).package_bytes, None, "no package is empty");

        // A cache written before the fields.
        let cached = serde_json::json!({"id":"app.example.worker","name":"Worker","version":"1","description":"","author":"","repository":"",
            "package":"https://example.org/linux.zip","digest":{"algorithm":"sha256","value":"b".repeat(64)},"adapter":"native","problem":""});
        let cached: CatalogEntry = serde_json::from_value(cached).unwrap();
        assert_eq!((cached.kind, cached.permissions, cached.package_bytes, cached.extra_bytes), (None, None, None, None));

        let none = worker(serde_json::json!({"kind":"analyzer","permissions":[],"extra_bytes":0}), serde_json::json!({}));
        assert_eq!(none.permissions, Some(vec![]), "a plugin that asks for nothing says so");
        assert_eq!(none.extra_bytes, Some(0));
    }

    #[test]
    fn a_permission_from_a_later_version_makes_the_list_unknown_not_shorter() {
        let entry = worker(serde_json::json!({"kind":"oracle","permissions":[{"type":"storage"},{"type":"read_the_whole_disk"}],"extra_bytes":-1}),
            serde_json::json!({"package_bytes":"43 MB"}));
        assert!(entry.problem.is_empty(), "the rest of the entry is read");
        assert_eq!((entry.kind, entry.permissions, entry.package_bytes, entry.extra_bytes), (None, None, None, None));
    }

    #[test]
    fn a_platform_package_does_not_bypass_integrity_checks() {
        let catalog = serde_json::json!({"version":1,"plugins":[{
            "id":"app.example.worker","name":"Worker","repository":"https://example.org/source",
            "package":"https://example.org/legacy.zip","sha256":"a".repeat(64),"api":{"min":1,"max":1},
            "packages":{"macos-aarch64":{"package":"https://example.org/macos.zip","sha256":"invalid"}}
        }]}).to_string();
        let entry = read_native_for_platform(&catalog, "macos-aarch64").unwrap().remove(0);
        assert!(validate_entry(entry).problem.contains("checksum"));
    }
}
