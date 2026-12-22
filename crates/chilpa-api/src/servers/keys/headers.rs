//! The headers a server's proxy asks for, sealed beside its credential:
//! a proxy's own key (a service token, a session cookie) is a secret as
//! much as the server's.

use super::Keys;
use std::path::PathBuf;

impl Keys {
    fn headers_file(&self, instance: &str) -> Option<PathBuf> {
        self.file(instance).map(|file| file.with_file_name("headers.sealed"))
    }

    /// That server's headers, read the first time. A server with none
    /// never opens the box for them; one whose headers cannot be opened
    /// sends none, and its proxy says so.
    pub(crate) fn headers(&self, instance: &str) -> Vec<(String, String)> {
        if let Some(known) = self.headers.read().ok().and_then(|headers| headers.get(instance).cloned()) {
            return known;
        }
        let read = self.headers_file(instance).filter(|file| file.exists()).map(|file| {
            std::fs::read(&file).ok().and_then(|sealed| self.secrets()?.open_sealed(&sealed).ok())
                .inspect(|plain| chilpa_diagnostics::secrets::remember_sealed(plain)).and_then(|plain| serde_json::from_slice(&plain).ok())
        });
        let found: Vec<(String, String)> = match read {
            None => Vec::new(),
            Some(Some(found)) => found,
            Some(None) => {
                self.report(instance, "headers-unreadable");
                Vec::new()
            }
        };
        if let Ok(mut headers) = self.headers.write() {
            headers.insert(instance.to_string(), found.clone());
        }
        found
    }

    /// Keeps them, in place of the ones it had; none is no file. `false`
    /// when they could not be kept.
    pub(crate) fn put_headers(&self, instance: &str, headers: &[(String, String)]) -> bool {
        let Some(file) = self.headers_file(instance) else { return false };
        let kept = if headers.is_empty() {
            match std::fs::remove_file(&file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err("unwritable-file"),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(headers).map_err(|_| "serialize").and_then(|plain| self.seal_to(&file, &plain))
        };
        match kept {
            Ok(()) => {
                if let Ok(mut known) = self.headers.write() {
                    known.insert(instance.to_string(), headers.to_vec());
                }
                true
            }
            Err(step) => {
                eprintln!("chilpa-servers: server {instance} headers not kept: step={step} backend={}", self.backend());
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::mint;
    use super::*;

    #[test]
    fn a_proxy_s_headers_are_kept_sealed_and_read_back_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let instance = mint();
        let headers = vec![("CF-Access-Client-Id".to_string(), "id.access".to_string()), ("CF-Access-Client-Secret".to_string(), "s3cr3t-value".to_string())];
        assert!(Keys::derived(root.path().to_path_buf()).headers(&instance).is_empty(), "none until some are kept");
        assert!(Keys::derived(root.path().to_path_buf()).put_headers(&instance, &headers));
        let on_disk = std::fs::read(root.path().join(&instance).join("headers.sealed")).unwrap();
        assert!(!String::from_utf8_lossy(&on_disk).contains("s3cr3t-value"), "never in the clear");
        let keys = Keys::derived(root.path().to_path_buf());
        assert_eq!(keys.headers(&instance), headers);
        assert!(keys.put_headers(&instance, &[]));
        assert!(!root.path().join(&instance).join("headers.sealed").exists(), "none is no file");
        assert!(Keys::derived(root.path().to_path_buf()).headers(&instance).is_empty());
        assert!(!keys.put_headers("not-an-instance", &headers));
    }
}
