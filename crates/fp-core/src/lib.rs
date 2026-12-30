pub mod checker;
pub mod fingerprint;
pub mod importer;
pub mod launcher;
pub mod models;
pub mod proxy_bridge;
pub mod secrets;
pub mod singbox;
pub mod store;
pub mod subscription;
pub mod sync;

use models::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Trim an optional form field; empty means unset.
fn clean_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub struct AppCore {
    pub(crate) store: store::Store,
    pub(crate) secrets: secrets::SecretStore,
    pub(crate) data_dir: PathBuf,
    pub(crate) runtime: tokio::runtime::Runtime,
    pub(crate) running: Mutex<HashMap<String, launcher::RunningEnv>>,
    pub(crate) sync_session: Mutex<Option<sync::SyncSession>>,
}

impl AppCore {
    pub fn new(data_dir: PathBuf) -> Result<AppCore, String> {
        std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700));
        }
        let store = store::Store::open(&data_dir)?;
        let secrets = secrets::SecretStore::new(&data_dir);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        Ok(AppCore {
            store,
            secrets,
            data_dir,
            runtime,
            running: Mutex::new(HashMap::new()),
            sync_session: Mutex::new(None),
        })
    }

    // ---------- settings ----------
    pub fn get_settings(&self) -> Settings {
        let settings = match self.store.get_kv("settings") {
            Some(s) => serde_json::from_str(&s).unwrap_or_else(|_| self.default_settings()),
            None => self.default_settings(),
        };
        // Lazily (re)register the global browser apps when missing or when
        // the configured path changed; no-op when already in sync.
        self.ensure_global_apps(&settings);
        settings
    }
    fn default_settings(&self) -> Settings {
        Settings {
            data_dir: self.data_dir.to_string_lossy().to_string(),
            default_startup_url: None,
            exit_check_url: "https://ip-api.com/json/?fields=query,countryCode".to_string(),
            exit_check_enabled: true,
            allow_direct_launch: false,
            singbox_path: None,
            fingerprint_app_path: Some(DEFAULT_FINGERPRINT_APP_PATH.to_string()),
            chrome_app_path: Some(DEFAULT_CHROME_APP_PATH.to_string()),
            dock_position: "left".to_string(),
        }
    }
    pub fn update_settings(&self, mut settings: Settings) -> Result<Settings, String> {
        if settings.dock_position != "top" {
            settings.dock_position = "left".to_string();
        }
        std::fs::create_dir_all(&settings.data_dir).map_err(|e| e.to_string())?;
        self.store.set_kv(
            "settings",
            &serde_json::to_string(&settings).map_err(|e| e.to_string())?,
        )?;
        // Register/update the global browser apps from the new paths.
        // A missing/invalid path never fails saving the settings themselves.
        self.register_global_apps(&settings);
        Ok(settings)
    }

    /// Register one global browser app under its fixed id. Skips silently
    /// when the path is unset or does not exist. When the path is unchanged
    /// the previously pinned fingerprint-kernel hash is preserved, so merely
    /// re-saving settings cannot silently accept a replaced kernel binary.
    fn register_global_app(&self, id: &str, name: &str, kind: &str, app_path: Option<&str>) {
        let Some(app_path) = app_path.map(str::trim).filter(|p| !p.is_empty()) else {
            return;
        };
        if !Path::new(app_path).exists() {
            return;
        }
        let existing = self.store.get_browser_app(id).ok().flatten();
        if let Some(existing) = &existing {
            if existing.app_path == app_path {
                return; // already in sync (also avoids re-hashing the kernel)
            }
        }
        let Ok((executable_path, version)) = Self::resolve_app(app_path) else {
            return;
        };
        let sha256 = if kind == "fingerprint" {
            singbox::sha256_file(Path::new(&executable_path)).ok()
        } else {
            None
        };
        let app = BrowserApp {
            id: id.to_string(),
            name: name.to_string(),
            app_path: app_path.to_string(),
            executable_path,
            kind: kind.to_string(),
            version,
            sha256,
        };
        let _ = self.store.upsert_browser_app(&app);
    }

    fn register_global_apps(&self, settings: &Settings) {
        self.register_global_app(
            GLOBAL_FINGERPRINT_APP_ID,
            "Chromium（指纹内核）",
            "fingerprint",
            settings.fingerprint_app_path.as_deref(),
        );
        self.register_global_app(
            GLOBAL_CHROME_APP_ID,
            "Google Chrome",
            "chrome",
            settings.chrome_app_path.as_deref(),
        );
    }

    fn ensure_global_apps(&self, settings: &Settings) {
        self.register_global_apps(settings);
    }

    /// Resolve the browser app for a new environment: an explicitly given
    /// id wins; otherwise fall back to the global app for the env kind.
    fn resolve_env_browser_app_id(
        &self,
        env_kind: &str,
        browser_app_id: Option<String>,
    ) -> Result<String, String> {
        if let Some(id) = browser_app_id.filter(|id| !id.trim().is_empty()) {
            if self.store.get_browser_app(&id)?.is_none() {
                return Err(format!("浏览器应用不存在: {id}"));
            }
            return Ok(id);
        }
        let settings = self.get_settings();
        let (global_id, label, path) = if env_kind == "fingerprint" {
            (
                GLOBAL_FINGERPRINT_APP_ID,
                "指纹内核 Chromium.app",
                settings.fingerprint_app_path.clone(),
            )
        } else {
            (
                GLOBAL_CHROME_APP_ID,
                "Google Chrome.app",
                settings.chrome_app_path.clone(),
            )
        };
        match self.store.get_browser_app(global_id)? {
            Some(app) if Path::new(&app.executable_path).exists() => Ok(global_id.to_string()),
            _ => Err(format!(
                "全局浏览器未就绪：{label} 路径{}不存在或未设置，请先在设置页「全局浏览器」中填写正确路径",
                path.as_deref()
                    .map(|p| format!("（{p}）"))
                    .unwrap_or_default()
            )),
        }
    }

    // ---------- browser apps ----------
    pub fn list_browser_apps(&self) -> Result<Vec<BrowserApp>, String> {
        let settings = self.get_settings();
        self.ensure_global_apps(&settings);
        self.store.list_browser_apps()
    }

    fn resolve_app(app_path: &str) -> Result<(String, Option<String>), String> {
        let path = Path::new(app_path);
        if !path.exists() {
            return Err(format!("应用不存在: {app_path}"));
        }
        if path.is_file() {
            return Ok((app_path.to_string(), None));
        }
        let macos_dir = path.join("Contents").join("MacOS");
        let mut exe: Option<PathBuf> = None;
        if macos_dir.is_dir() {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let preferred = macos_dir.join(&stem);
            if preferred.is_file() {
                exe = Some(preferred);
            } else if let Ok(entries) = std::fs::read_dir(&macos_dir) {
                for e in entries.flatten() {
                    if e.path().is_file() {
                        exe = Some(e.path());
                        break;
                    }
                }
            }
        }
        let exe = exe.ok_or_else(|| format!("在 {app_path} 中找不到可执行文件"))?;
        // Version from Info.plist (simple XML scan).
        let version = std::fs::read_to_string(path.join("Contents").join("Info.plist"))
            .ok()
            .and_then(|plist| {
                let key = "CFBundleShortVersionString";
                let idx = plist.find(key)?;
                let rest = &plist[idx + key.len()..];
                let start = rest.find("<string>")? + "<string>".len();
                let end = rest[start..].find("</string>")? + start;
                Some(rest[start..end].to_string())
            });
        Ok((exe.to_string_lossy().to_string(), version))
    }

    pub fn add_browser_app(
        &self,
        app_path: String,
        name: String,
        kind: String,
    ) -> Result<BrowserApp, String> {
        if let Some(existing) = self.store.find_browser_app_by_path(&app_path) {
            return Ok(existing);
        }
        let (executable_path, version) = Self::resolve_app(&app_path)?;
        let sha256 = if kind == "fingerprint" {
            Some(singbox::sha256_file(Path::new(&executable_path))?)
        } else {
            None
        };
        let app = BrowserApp {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            app_path,
            executable_path,
            kind,
            version,
            sha256,
        };
        self.store.insert_browser_app(&app)?;
        Ok(app)
    }

    /// Detect the two global browsers: fill any unset global path from the
    /// default location when it exists there, then (re)register both.
    pub fn detect_browser_apps(&self) -> Result<Vec<BrowserApp>, String> {
        let mut settings = self.get_settings();
        let mut changed = false;
        if settings
            .fingerprint_app_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && Path::new(p).exists())
            .is_none()
            && Path::new(DEFAULT_FINGERPRINT_APP_PATH).exists()
        {
            settings.fingerprint_app_path = Some(DEFAULT_FINGERPRINT_APP_PATH.to_string());
            changed = true;
        }
        if settings
            .chrome_app_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && Path::new(p).exists())
            .is_none()
            && Path::new(DEFAULT_CHROME_APP_PATH).exists()
        {
            settings.chrome_app_path = Some(DEFAULT_CHROME_APP_PATH.to_string());
            changed = true;
        }
        if changed {
            self.store.set_kv(
                "settings",
                &serde_json::to_string(&settings).map_err(|e| e.to_string())?,
            )?;
        }
        self.register_global_apps(&settings);
        self.store.list_browser_apps()
    }

    pub fn delete_browser_app(&self, id: &str) -> Result<(), String> {
        if id == GLOBAL_FINGERPRINT_APP_ID || id == GLOBAL_CHROME_APP_ID {
            return Err("全局浏览器不能删除，请在设置页「全局浏览器」中修改其路径".to_string());
        }
        self.store.delete_browser_app(id)
    }

    // ---------- environments ----------
    pub fn list_environments(&self) -> Result<Vec<Environment>, String> {
        self.reap_dead();
        let running_ids: HashSet<String> = self.running.lock().unwrap().keys().cloned().collect();
        let mut envs = self.store.list_environments()?;
        for e in &mut envs {
            e.running = running_ids.contains(&e.id);
        }
        Ok(envs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_fingerprint_env(
        &self,
        name: String,
        group_name: String,
        browser_app_id: Option<String>,
        proxy_node_id: Option<String>,
        exit_country: Option<String>,
        timezone: Option<String>,
        language: Option<String>,
        screen_width: Option<i64>,
        screen_height: Option<i64>,
        startup_url: Option<String>,
        custom_args: Vec<String>,
        dock_icon: Option<String>,
        dock_label: Option<String>,
        dock_pinned: bool,
    ) -> Result<Environment, String> {
        let browser_app_id = self.resolve_env_browser_app_id("fingerprint", browser_app_id)?;
        let id = uuid::Uuid::new_v4().to_string();
        let seed = fingerprint::random_seed();
        let (sw, sh) = fingerprint::screen_for_seed(seed);
        let (preset_tz, preset_lang) = exit_country
            .as_deref()
            .and_then(fingerprint::country_preset)
            .map(|(tz, lang)| (Some(tz.to_string()), Some(lang.to_string())))
            .unwrap_or((None, None));
        let settings = self.get_settings();
        let user_data_dir = Path::new(&settings.data_dir)
            .join("profiles")
            .join(&id)
            .to_string_lossy()
            .to_string();
        let env = Environment {
            id,
            name,
            group_name,
            note: String::new(),
            kind: "fingerprint".to_string(),
            browser_app_id,
            user_data_dir,
            custom_args,
            startup_url: startup_url.or(settings.default_startup_url.clone()),
            proxy_node_id,
            seed: Some(seed),
            screen_width: Some(screen_width.unwrap_or(sw)),
            screen_height: Some(screen_height.unwrap_or(sh)),
            timezone: timezone.or(preset_tz),
            language: language.or(preset_lang),
            exit_country,
            created_at: now_ms(),
            last_launched_at: None,
            running: false,
            dock_icon: clean_opt(dock_icon),
            dock_label: clean_opt(dock_label),
            dock_pinned,
        };
        self.store.insert_environment(&env)?;
        Ok(env)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_chrome_env(
        &self,
        name: String,
        group_name: String,
        browser_app_id: Option<String>,
        user_data_dir: String,
        proxy_node_id: Option<String>,
        startup_url: Option<String>,
        custom_args: Vec<String>,
        dock_icon: Option<String>,
        dock_label: Option<String>,
        dock_pinned: bool,
    ) -> Result<Environment, String> {
        if !Path::new(&user_data_dir).is_dir() {
            return Err(format!("user-data-dir 不存在: {user_data_dir}"));
        }
        let browser_app_id = self.resolve_env_browser_app_id("chrome", browser_app_id)?;
        let env = Environment {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            group_name,
            note: String::new(),
            kind: "chrome".to_string(),
            browser_app_id,
            user_data_dir,
            custom_args,
            startup_url,
            proxy_node_id,
            seed: None,
            screen_width: None,
            screen_height: None,
            timezone: None,
            language: None,
            exit_country: None,
            created_at: now_ms(),
            last_launched_at: None,
            running: false,
            dock_icon: clean_opt(dock_icon),
            dock_label: clean_opt(dock_label),
            dock_pinned,
        };
        self.store.insert_environment(&env)?;
        Ok(env)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_environment(
        &self,
        id: String,
        name: String,
        group_name: String,
        note: String,
        browser_app_id: Option<String>,
        custom_args: Vec<String>,
        startup_url: Option<String>,
        proxy_node_id: Option<String>,
        dock_icon: Option<String>,
        dock_label: Option<String>,
        dock_pinned: bool,
    ) -> Result<Environment, String> {
        let mut env = self
            .store
            .get_environment(&id)?
            .ok_or_else(|| "环境不存在".to_string())?;
        env.name = name;
        env.group_name = group_name;
        env.note = note;
        // None = keep the environment's current browser app (the edit form
        // no longer offers a picker; global-path changes flow via fixed id).
        if let Some(browser_app_id) = browser_app_id.filter(|id| !id.trim().is_empty()) {
            if self.store.get_browser_app(&browser_app_id)?.is_none() {
                return Err(format!("浏览器应用不存在: {browser_app_id}"));
            }
            env.browser_app_id = browser_app_id;
        }
        env.custom_args = custom_args;
        env.startup_url = startup_url;
        env.proxy_node_id = proxy_node_id;
        env.dock_icon = clean_opt(dock_icon);
        env.dock_label = clean_opt(dock_label);
        env.dock_pinned = dock_pinned;
        self.store.update_environment(&env)?;
        env.running = self.is_running(&id);
        Ok(env)
    }

    pub fn delete_environment(&self, id: &str, delete_profile: bool) -> Result<(), String> {
        let env = self
            .store
            .get_environment(id)?
            .ok_or_else(|| "环境不存在".to_string())?;
        if self.is_running(id) {
            self.stop_environment(id)?;
        }
        self.store.delete_environment(id)?;
        if delete_profile {
            let dir = Path::new(&env.user_data_dir);
            // Safety: never delete shallow/system paths.
            if dir.components().count() >= 4 && dir.is_dir() {
                std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// Leftover profile directories under <data_dir>/profiles/ that no
    /// existing environment references (environment deleted, directory kept).
    pub fn list_orphan_profiles(&self) -> Result<Vec<OrphanProfile>, String> {
        let settings = self.get_settings();
        let profiles_dir = Path::new(&settings.data_dir).join("profiles");
        if !profiles_dir.is_dir() {
            return Ok(vec![]);
        }
        // Referenced dirs, both as stored and canonicalized, so a symlinked
        // or differently-spelled path still protects its directory.
        let mut referenced: HashSet<PathBuf> = HashSet::new();
        for env in self.store.list_environments()? {
            let p = PathBuf::from(&env.user_data_dir);
            if let Ok(canon) = std::fs::canonicalize(&p) {
                referenced.insert(canon);
            }
            referenced.insert(p);
        }
        let mut out = Vec::new();
        let entries = std::fs::read_dir(&profiles_dir).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            // Only real subdirectories; never follow symlinks.
            let is_real_dir = entry
                .file_type()
                .map(|t| t.is_dir() && !t.is_symlink())
                .unwrap_or(false);
            if !is_real_dir {
                continue;
            }
            let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if referenced.contains(&path) || referenced.contains(&canon) {
                continue;
            }
            let modified_at = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64);
            out.push(OrphanProfile {
                size_bytes: importer::dir_size(&path),
                path: path.to_string_lossy().to_string(),
                modified_at,
            });
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// Delete every orphan profile directory. Only directories computed by
    /// list_orphan_profiles are touched, re-validated immediately before
    /// removal: direct child of profiles/, deep enough, not a symlink.
    pub fn delete_orphan_profiles(&self) -> Result<CleanupResult, String> {
        let settings = self.get_settings();
        let profiles_dir = Path::new(&settings.data_dir).join("profiles");
        let profiles_canon =
            std::fs::canonicalize(&profiles_dir).unwrap_or_else(|_| profiles_dir.clone());
        let orphans = self.list_orphan_profiles()?;
        let mut deleted_count: i64 = 0;
        let mut freed_bytes: i64 = 0;
        let mut failures: Vec<String> = Vec::new();
        for orphan in orphans {
            let path = Path::new(&orphan.path);
            let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let safe = path.components().count() >= 4
                && canon.parent() == Some(profiles_canon.as_path())
                && !std::fs::symlink_metadata(path)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(true);
            if !safe {
                failures.push(format!("跳过不安全的路径: {}", orphan.path));
                continue;
            }
            match std::fs::remove_dir_all(path) {
                Ok(()) => {
                    deleted_count += 1;
                    freed_bytes += orphan.size_bytes;
                }
                Err(e) => failures.push(format!("{}: {e}", orphan.path)),
            }
        }
        if failures.is_empty() {
            Ok(CleanupResult {
                deleted_count,
                freed_bytes,
            })
        } else {
            Err(format!(
                "已删除 {deleted_count} 个残留目录，{} 个失败：{}",
                failures.len(),
                failures.join("；")
            ))
        }
    }

    pub fn scan_userdata(&self, parent_dir: &str) -> Result<Vec<UserDataCandidate>, String> {
        let parent = Path::new(parent_dir);
        if !parent.is_dir() {
            return Err(format!("目录不存在: {parent_dir}"));
        }
        let added: HashSet<String> = self
            .store
            .list_environments()?
            .into_iter()
            .map(|e| e.user_data_dir)
            .collect();
        Ok(importer::scan_userdata(parent, &added))
    }

    pub fn batch_add_chrome_envs(
        &self,
        items: Vec<(String, String)>,
        browser_app_id: Option<String>,
        custom_args: Vec<String>,
        proxy_node_ids: Vec<Option<String>>,
    ) -> Result<Vec<Environment>, String> {
        // Resolve once up front so a missing global Chrome fails the whole
        // batch before anything is created.
        let browser_app_id = self.resolve_env_browser_app_id("chrome", browser_app_id)?;
        let mut out = Vec::new();
        for (i, (name, dir)) in items.into_iter().enumerate() {
            let proxy = proxy_node_ids.get(i).cloned().flatten();
            out.push(self.add_chrome_env(
                name,
                String::new(),
                Some(browser_app_id.clone()),
                dir,
                proxy,
                None,
                custom_args.clone(),
                None,
                None,
                false,
            )?);
        }
        Ok(out)
    }

    // ---------- proxy pools ----------
    pub fn list_proxy_pools(&self) -> Result<Vec<ProxyPool>, String> {
        self.store.list_proxy_pools()
    }
    pub fn create_proxy_pool(
        &self,
        name: String,
        kind: String,
        subscription_url: Option<String>,
    ) -> Result<ProxyPool, String> {
        let pool = ProxyPool {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            kind,
            subscription_url,
            updated_at: None,
        };
        self.store.insert_proxy_pool(&pool)?;
        Ok(pool)
    }
    pub fn delete_proxy_pool(&self, id: &str) -> Result<(), String> {
        let node_ids = self.store.delete_proxy_pool(id)?;
        for nid in node_ids {
            self.secrets.delete(&secrets::node_password_key(&nid));
            self.secrets.delete(&secrets::node_raw_uri_key(&nid));
        }
        Ok(())
    }
    pub fn list_proxy_nodes(&self, pool_id: Option<String>) -> Result<Vec<ProxyNode>, String> {
        self.store.list_proxy_nodes(pool_id.as_deref())
    }

    fn insert_parsed_node(&self, pool_id: &str, parsed: &ParsedNode) -> Result<ProxyNode, String> {
        let node = ProxyNode {
            id: uuid::Uuid::new_v4().to_string(),
            pool_id: pool_id.to_string(),
            name: parsed.name.clone(),
            protocol: parsed.protocol.clone(),
            host: parsed.host.clone(),
            port: parsed.port,
            username: parsed.username.clone(),
            country: parsed.country.clone(),
            last_exit_ip: None,
            last_latency_ms: None,
            last_checked_at: None,
            last_check_ok: None,
            bound_env_ids: vec![],
        };
        self.store.insert_proxy_node(&node)?;
        if let Some(pw) = &parsed.password {
            self.secrets
                .set(&secrets::node_password_key(&node.id), pw)?;
        }
        if let Some(uri) = &parsed.raw_uri {
            self.secrets
                .set(&secrets::node_raw_uri_key(&node.id), uri)?;
        }
        Ok(node)
    }

    pub fn add_manual_nodes(&self, pool_id: &str, lines: String) -> Result<Vec<ProxyNode>, String> {
        if self.store.get_proxy_pool(pool_id)?.is_none() {
            return Err("代理池不存在".to_string());
        }
        let mut out = Vec::new();
        for line in lines.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let parsed = subscription::parse_manual_line(line)
                .ok_or_else(|| format!("无法解析代理行: {line}"))?;
            out.push(self.insert_parsed_node(pool_id, &parsed)?);
        }
        Ok(out)
    }

    pub fn refresh_subscription(&self, pool_id: &str) -> Result<Vec<ProxyNode>, String> {
        let pool = self
            .store
            .get_proxy_pool(pool_id)?
            .ok_or_else(|| "代理池不存在".to_string())?;
        let url = pool
            .subscription_url
            .clone()
            .ok_or_else(|| "该代理池没有订阅 URL".to_string())?;
        let parsed_nodes = self
            .runtime
            .block_on(subscription::fetch_subscription(&url))?;
        if parsed_nodes.is_empty() {
            return Err("订阅内容中没有可解析的节点".to_string());
        }
        // Reconcile: match existing by protocol+host+port to keep bindings.
        let existing = self.store.list_proxy_nodes(Some(pool_id))?;
        let mut matched_ids: HashSet<String> = HashSet::new();
        for parsed in &parsed_nodes {
            let found = existing.iter().find(|n| {
                !matched_ids.contains(&n.id)
                    && n.protocol == parsed.protocol
                    && n.host == parsed.host
                    && n.port == parsed.port
            });
            match found {
                Some(node) => {
                    matched_ids.insert(node.id.clone());
                    self.store.update_node_name_country(
                        &node.id,
                        &parsed.name,
                        parsed.country.as_deref(),
                    );
                    if let Some(uri) = &parsed.raw_uri {
                        self.secrets
                            .set(&secrets::node_raw_uri_key(&node.id), uri)?;
                    }
                    if let Some(pw) = &parsed.password {
                        self.secrets
                            .set(&secrets::node_password_key(&node.id), pw)?;
                    }
                }
                None => {
                    let node = self.insert_parsed_node(pool_id, parsed)?;
                    matched_ids.insert(node.id);
                }
            }
        }
        // Remove vanished nodes unless bound (bound ones are marked failed).
        for node in &existing {
            if !matched_ids.contains(&node.id) {
                if node.bound_env_ids.is_empty() {
                    self.store.delete_proxy_node(&node.id)?;
                    self.secrets.delete(&secrets::node_password_key(&node.id));
                    self.secrets.delete(&secrets::node_raw_uri_key(&node.id));
                } else {
                    self.store
                        .update_node_check(&node.id, None, None, None, false);
                }
            }
        }
        self.store.touch_pool(pool_id);
        self.store.list_proxy_nodes(Some(pool_id))
    }

    pub fn delete_proxy_node(&self, id: &str) -> Result<(), String> {
        self.store.delete_proxy_node(id)?;
        self.secrets.delete(&secrets::node_password_key(id));
        self.secrets.delete(&secrets::node_raw_uri_key(id));
        Ok(())
    }

    pub fn check_proxy_node(&self, id: &str) -> Result<ProxyNode, String> {
        let node = self
            .store
            .get_proxy_node(id)?
            .ok_or_else(|| "节点不存在".to_string())?;
        let settings = self.get_settings();
        let result = self.runtime.block_on(async {
            let (endpoint, _bridge, _singbox) = self.start_proxy_for_node(&node).await?;
            checker::check_exit(&endpoint.scheme, endpoint.port, &settings.exit_check_url).await
        });
        match result {
            Ok(r) => {
                self.store.update_node_check(
                    id,
                    r.exit_ip.as_deref(),
                    r.country.as_deref(),
                    Some(r.latency_ms),
                    r.exit_ip.is_some(),
                );
            }
            Err(_) => {
                self.store.update_node_check(id, None, None, None, false);
            }
        }
        self.store
            .get_proxy_node(id)?
            .ok_or_else(|| "节点不存在".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fp-core-test-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_app(parent: &Path, app_name: &str, exe_name: &str) -> String {
        let app = parent.join(app_name);
        let macos = app.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(macos.join(exe_name), b"fake-binary").unwrap();
        std::fs::write(
            app.join("Contents").join("Info.plist"),
            "<plist><dict><key>CFBundleShortVersionString</key><string>148.0.7778.215</string></dict></plist>",
        )
        .unwrap();
        app.to_string_lossy().to_string()
    }

    #[test]
    fn old_settings_json_gets_global_defaults() {
        let old = r#"{"dataDir":"/tmp/x","defaultStartupUrl":null,"exitCheckUrl":"https://example.com","exitCheckEnabled":true,"allowDirectLaunch":false,"singboxPath":null}"#;
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(
            settings.fingerprint_app_path.as_deref(),
            Some(DEFAULT_FINGERPRINT_APP_PATH)
        );
        assert_eq!(
            settings.chrome_app_path.as_deref(),
            Some(DEFAULT_CHROME_APP_PATH)
        );
        assert_eq!(settings.dock_position, "left");
    }

    #[test]
    fn global_apps_register_and_envs_follow_path_change() {
        let root = temp_dir("global");
        let core = AppCore::new(root.join("data")).unwrap();
        let fp_app = fake_app(&root, "Chromium.app", "Chromium");
        let chrome_app = fake_app(&root, "Google Chrome.app", "Google Chrome");

        // Missing global path: saving settings still succeeds, creating an
        // env without a browserAppId fails with a Settings hint.
        let mut settings = core.get_settings();
        settings.fingerprint_app_path = Some("/nonexistent/Chromium.app".to_string());
        settings.chrome_app_path = Some(chrome_app.clone());
        core.update_settings(settings.clone()).unwrap();
        let err = core
            .create_fingerprint_env(
                "a".into(),
                String::new(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                vec![],
                Some("🦊".to_string()),
                Some("狐狸号".to_string()),
                true,
            )
            .unwrap_err();
        assert!(err.contains("设置页"), "unexpected error: {err}");

        // Point settings at the fake apps: both globals register, the
        // fingerprint one with a pinned hash.
        settings.fingerprint_app_path = Some(fp_app.clone());
        core.update_settings(settings.clone()).unwrap();
        let apps = core.list_browser_apps().unwrap();
        let fp = apps
            .iter()
            .find(|a| a.id == GLOBAL_FINGERPRINT_APP_ID)
            .expect("global fingerprint app registered");
        assert_eq!(fp.app_path, fp_app);
        assert!(fp.sha256.is_some());
        assert!(apps.iter().any(|a| a.id == GLOBAL_CHROME_APP_ID));

        // Creating envs without browserAppId uses the global fixed ids.
        let env = core
            .create_fingerprint_env(
                "a".into(),
                String::new(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                vec![],
                Some("🦊".to_string()),
                Some("狐狸号".to_string()),
                true,
            )
            .unwrap();
        assert_eq!(env.browser_app_id, GLOBAL_FINGERPRINT_APP_ID);
        assert_eq!(env.dock_icon.as_deref(), Some("🦊"));
        assert_eq!(env.dock_label.as_deref(), Some("狐狸号"));
        assert!(env.dock_pinned);
        let userdata = root.join("userdata");
        std::fs::create_dir_all(&userdata).unwrap();
        let chrome_env = core
            .add_chrome_env(
                "c".into(),
                String::new(),
                None,
                userdata.to_string_lossy().to_string(),
                None,
                None,
                vec![],
                None,
                None,
                false,
            )
            .unwrap();
        assert_eq!(chrome_env.browser_app_id, GLOBAL_CHROME_APP_ID);
        assert!(!chrome_env.dock_pinned);

        // Changing the global path re-registers under the same fixed id, so
        // the existing environment follows without being edited.
        let fp_app2 = fake_app(&root.join("elsewhere"), "Chromium.app", "Chromium");
        settings.fingerprint_app_path = Some(fp_app2.clone());
        core.update_settings(settings).unwrap();
        let apps = core.list_browser_apps().unwrap();
        let fp = apps
            .iter()
            .find(|a| a.id == GLOBAL_FINGERPRINT_APP_ID)
            .unwrap();
        assert_eq!(fp.app_path, fp_app2);
        let envs = core.list_environments().unwrap();
        assert_eq!(
            envs.iter().find(|e| e.id == env.id).unwrap().browser_app_id,
            GLOBAL_FINGERPRINT_APP_ID
        );

        // Global apps cannot be deleted.
        assert!(core.delete_browser_app(GLOBAL_FINGERPRINT_APP_ID).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn orphan_profiles_list_and_delete_only_orphans() {
        let root = temp_dir("orphan");
        let core = AppCore::new(root.join("data")).unwrap();
        let profiles = root.join("data").join("profiles");
        let referenced = profiles.join("referenced-env");
        let orphan = profiles.join("orphan-env");
        std::fs::create_dir_all(&referenced).unwrap();
        std::fs::create_dir_all(&orphan).unwrap();
        std::fs::write(referenced.join("keep.txt"), b"keep").unwrap();
        std::fs::write(orphan.join("junk.txt"), vec![0u8; 100]).unwrap();

        let env = Environment {
            id: "referenced-env".to_string(),
            name: "keep".to_string(),
            group_name: String::new(),
            note: String::new(),
            kind: "fingerprint".to_string(),
            browser_app_id: GLOBAL_FINGERPRINT_APP_ID.to_string(),
            user_data_dir: referenced.to_string_lossy().to_string(),
            custom_args: vec![],
            startup_url: None,
            proxy_node_id: None,
            seed: Some(1),
            screen_width: None,
            screen_height: None,
            timezone: None,
            language: None,
            exit_country: None,
            created_at: now_ms(),
            last_launched_at: None,
            running: false,
            dock_icon: None,
            dock_label: None,
            dock_pinned: false,
        };
        core.store.insert_environment(&env).unwrap();

        let orphans = core.list_orphan_profiles().unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].path, orphan.to_string_lossy().to_string());
        assert_eq!(orphans[0].size_bytes, 100);
        assert!(orphans[0].modified_at.is_some());

        let result = core.delete_orphan_profiles().unwrap();
        assert_eq!(result.deleted_count, 1);
        assert_eq!(result.freed_bytes, 100);
        assert!(!orphan.exists(), "orphan directory must be deleted");
        assert!(
            referenced.join("keep.txt").is_file(),
            "referenced profile must survive cleanup"
        );
        assert!(core.list_orphan_profiles().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
