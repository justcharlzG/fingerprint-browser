//! Secret storage for proxy passwords and subscription node URIs.
//! macOS: Keychain via security-framework.
//! Non-macOS: local JSON file fallback — DEVELOPMENT ONLY, not secure.

use std::collections::HashMap;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(target_os = "macos")]
const SERVICE: &str = "com.fingerprintbrowser.app";

pub struct SecretStore {
    #[cfg(not(target_os = "macos"))]
    file: PathBuf,
    #[cfg(not(target_os = "macos"))]
    cache: Mutex<HashMap<String, String>>,
    #[cfg(target_os = "macos")]
    _marker: Mutex<()>,
}

impl SecretStore {
    pub fn new(data_dir: &std::path::Path) -> Self {
        #[cfg(not(target_os = "macos"))]
        {
            let file = data_dir.join("secrets.dev.json");
            let cache = std::fs::read_to_string(&file)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            SecretStore {
                file,
                cache: Mutex::new(cache),
            }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = data_dir;
            SecretStore {
                _marker: Mutex::new(()),
            }
        }
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            security_framework::passwords::set_generic_password(SERVICE, key, value.as_bytes())
                .map_err(|e| format!("写入 Keychain 失败: {e}"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut cache = self.cache.lock().unwrap();
            cache.insert(key.to_string(), value.to_string());
            self.flush(&cache)
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            security_framework::passwords::get_generic_password(SERVICE, key)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.cache.lock().unwrap().get(key).cloned()
        }
    }

    pub fn delete(&self, key: &str) {
        #[cfg(target_os = "macos")]
        {
            let _ = security_framework::passwords::delete_generic_password(SERVICE, key);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut cache = self.cache.lock().unwrap();
            cache.remove(key);
            let _ = self.flush(&cache);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn flush(&self, cache: &HashMap<String, String>) -> Result<(), String> {
        // DEVELOPMENT ONLY fallback (non-macOS): plaintext JSON, 0600.
        let s = serde_json::to_string(cache).map_err(|e| e.to_string())?;
        std::fs::write(&self.file, s).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.file, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

pub fn node_password_key(node_id: &str) -> String {
    format!("proxy-node:{node_id}:password")
}
pub fn node_raw_uri_key(node_id: &str) -> String {
    format!("proxy-node:{node_id}:raw-uri")
}
