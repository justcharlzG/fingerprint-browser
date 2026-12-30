use serde::{Deserialize, Serialize};

/// Fixed ids for the two global browser apps configured in Settings.
/// Environments reference these ids, so changing the global path in
/// Settings makes every existing environment follow the new path.
pub const GLOBAL_FINGERPRINT_APP_ID: &str = "global-fingerprint";
pub const GLOBAL_CHROME_APP_ID: &str = "global-chrome";
pub const DEFAULT_FINGERPRINT_APP_PATH: &str = "/Applications/Chromium.app";
pub const DEFAULT_CHROME_APP_PATH: &str = "/Applications/Google Chrome.app";

fn default_fingerprint_app_path() -> Option<String> {
    Some(DEFAULT_FINGERPRINT_APP_PATH.to_string())
}
fn default_chrome_app_path() -> Option<String> {
    Some(DEFAULT_CHROME_APP_PATH.to_string())
}
fn default_dock_position() -> String {
    "left".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserApp {
    pub id: String,
    pub name: String,
    pub app_path: String,
    pub executable_path: String,
    /// "fingerprint" | "chrome" | "chromium" | "other"
    pub kind: String,
    pub version: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub group_name: String,
    pub note: String,
    /// "fingerprint" | "chrome"
    pub kind: String,
    pub browser_app_id: String,
    pub user_data_dir: String,
    pub custom_args: Vec<String>,
    pub startup_url: Option<String>,
    pub proxy_node_id: Option<String>,
    pub seed: Option<i64>,
    pub screen_width: Option<i64>,
    pub screen_height: Option<i64>,
    pub timezone: Option<String>,
    pub language: Option<String>,
    pub exit_country: Option<String>,
    pub created_at: i64,
    pub last_launched_at: Option<i64>,
    pub running: bool,
    /// Dock （停靠栏） icon: a single emoji or 1-2 chars; None = first char of label/name.
    #[serde(default)]
    pub dock_icon: Option<String>,
    /// Dock title; None/empty = use the environment name.
    #[serde(default)]
    pub dock_label: Option<String>,
    /// Pinned to the dock: shown even when not running, click launches it.
    /// Unpinned envs only appear in the dock while running.
    #[serde(default)]
    pub dock_pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPool {
    pub id: String,
    pub name: String,
    /// "subscription" | "manual"
    pub kind: String,
    pub subscription_url: Option<String>,
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyNode {
    pub id: String,
    pub pool_id: String,
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: i64,
    pub username: Option<String>,
    pub country: Option<String>,
    pub last_exit_ip: Option<String>,
    pub last_latency_ms: Option<i64>,
    pub last_checked_at: Option<i64>,
    pub last_check_ok: Option<bool>,
    pub bound_env_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub data_dir: String,
    pub default_startup_url: Option<String>,
    pub exit_check_url: String,
    pub exit_check_enabled: bool,
    pub allow_direct_launch: bool,
    pub singbox_path: Option<String>,
    /// Global fingerprint kernel (Chromium.app), configured once in Settings.
    #[serde(default = "default_fingerprint_app_path")]
    pub fingerprint_app_path: Option<String>,
    /// Global Google Chrome.app, configured once in Settings.
    #[serde(default = "default_chrome_app_path")]
    pub chrome_app_path: Option<String>,
    /// Dock edge: "left" | "top".
    #[serde(default = "default_dock_position")]
    pub dock_position: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDataCandidate {
    pub path: String,
    pub name: String,
    pub profile_count: i64,
    pub size_bytes: i64,
    pub already_added: bool,
}

/// A leftover profile directory under <data_dir>/profiles/ that no existing
/// environment references (e.g. the environment was deleted but its profile
/// directory was kept).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanProfile {
    pub path: String,
    pub size_bytes: i64,
    /// Directory mtime in epoch milliseconds; None if unreadable.
    pub modified_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub deleted_count: i64,
    pub freed_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub active: bool,
    pub master_id: Option<String>,
    pub follower_ids: Vec<String>,
    pub paused_ids: Vec<String>,
    pub diverged_ids: Vec<String>,
    /// Master-window events captured so far (diagnostic: 0 = capture broken).
    pub events_received: u64,
}

impl Default for SyncStatus {
    fn default() -> Self {
        SyncStatus {
            active: false,
            master_id: None,
            follower_ids: vec![],
            paused_ids: vec![],
            diverged_ids: vec![],
            events_received: 0,
        }
    }
}

/// A node as parsed from a subscription URI or a manual line, before storage.
/// `password` / `raw_uri` go to the secret store, never the database.
#[derive(Debug, Clone)]
pub struct ParsedNode {
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: i64,
    pub username: Option<String>,
    pub password: Option<String>,
    pub raw_uri: Option<String>,
    pub country: Option<String>,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
