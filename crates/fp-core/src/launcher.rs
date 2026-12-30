use crate::fingerprint::{build_launch_args, ProxyEndpoint, WindowPlacement};
use crate::models::*;
use crate::proxy_bridge::{start_bridge, BridgeHandle, Upstream};
use crate::secrets;
use crate::singbox::{self, SingboxHandle};
use crate::AppCore;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct RunningEnv {
    pub pid: u32,
    child: Child,
    bridge: Option<BridgeHandle>,
    singbox: Option<SingboxHandle>,
    pub debug_port: Option<u16>,
}

impl RunningEnv {
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Resolve the sing-box binary: explicit settings path first, then the
/// bundled sidecar next to the main executable (Contents/MacOS/sing-box in
/// the .app; target-suffixed names appear in dev builds).
pub(crate) fn resolve_singbox_path(settings_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = settings_path.map(|p| p.trim()).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        "sing-box",
        "sing-box-universal-apple-darwin",
        "sing-box-aarch64-apple-darwin",
        "sing-box-x86_64-apple-darwin",
    ]
    .iter()
    .map(|name| exe_dir.join(name))
    .find(|p| p.exists())
}

#[derive(Default, Clone, Copy)]
pub struct LaunchOpts {
    pub debug_port: Option<u16>,
    pub window: Option<WindowPlacement>,
}

fn pid_alive(pid: i32) -> bool {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid, 0) == 0
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// If SingletonLock points at a live pid, return it.
fn singleton_lock_pid(user_data_dir: &Path) -> Option<i32> {
    let lock = user_data_dir.join("SingletonLock");
    let target = std::fs::read_link(&lock).ok()?;
    let s = target.to_string_lossy();
    s.rsplit('-').next()?.parse().ok()
}

impl AppCore {
    pub fn is_running(&self, env_id: &str) -> bool {
        self.reap_dead();
        self.running.lock().unwrap().contains_key(env_id)
    }

    pub(crate) fn reap_dead(&self) {
        let mut running = self.running.lock().unwrap();
        running.retain(|_, r| r.alive());
    }

    /// Start bridge or sing-box for a node; returns local endpoint + handles.
    pub(crate) async fn start_proxy_for_node(
        &self,
        node: &ProxyNode,
    ) -> Result<(ProxyEndpoint, Option<BridgeHandle>, Option<SingboxHandle>), String> {
        match node.protocol.as_str() {
            "socks5" | "http" | "https" => {
                let password = self.secrets.get(&secrets::node_password_key(&node.id));
                let upstream = if node.protocol == "socks5" {
                    Upstream::Socks5 {
                        host: node.host.clone(),
                        port: node.port as u16,
                        username: node.username.clone(),
                        password,
                    }
                } else {
                    Upstream::Http {
                        host: node.host.clone(),
                        port: node.port as u16,
                        username: node.username.clone(),
                        password,
                    }
                };
                let bridge = start_bridge(upstream).await?;
                let endpoint = ProxyEndpoint {
                    scheme: "http".to_string(),
                    port: bridge.port,
                };
                Ok((endpoint, Some(bridge), None))
            }
            _ => {
                let raw_uri = self
                    .secrets
                    .get(&secrets::node_raw_uri_key(&node.id))
                    .ok_or_else(|| "节点缺少原始 URI，请刷新订阅后重试".to_string())?;
                let settings = self.get_settings();
                let singbox_path = resolve_singbox_path(settings.singbox_path.as_deref());
                // Lock sing-box hash on first use, verify afterwards. Only
                // for a user-configured binary: the bundled sidecar is
                // already SHA-256-verified at build time, and locking it
                // would break every app upgrade that bumps sing-box.
                let user_configured = settings
                    .singbox_path
                    .as_deref()
                    .map(|p| !p.trim().is_empty())
                    .unwrap_or(false);
                let expected = if !user_configured {
                    None
                } else {
                    match self.store.get_kv("singboxSha256") {
                        Some(h) => Some(h),
                        None => match singbox_path.as_deref().filter(|p| p.exists()) {
                            Some(p) => match singbox::sha256_file(p) {
                                Ok(h) => {
                                    let _ = self.store.set_kv("singboxSha256", &h);
                                    Some(h)
                                }
                                Err(_) => None,
                            },
                            None => None,
                        },
                    }
                };
                let work_dir = self.data_dir.join("singbox");
                let handle = singbox::start_singbox(
                    node,
                    &raw_uri,
                    singbox_path.as_deref().and_then(|p| p.to_str()),
                    expected.as_deref(),
                    &work_dir,
                )
                .await?;
                let endpoint = ProxyEndpoint {
                    scheme: "socks5".to_string(),
                    port: handle.port,
                };
                Ok((endpoint, None, Some(handle)))
            }
        }
    }

    pub fn launch_environment(&self, id: &str) -> Result<(), String> {
        self.runtime
            .block_on(self.launch_with_opts(id, LaunchOpts::default()))
    }

    pub(crate) async fn launch_with_opts(&self, id: &str, opts: LaunchOpts) -> Result<(), String> {
        self.reap_dead();
        if self.running.lock().unwrap().contains_key(id) {
            return Err("该环境已在运行".to_string());
        }
        let env = self
            .store
            .get_environment(id)?
            .ok_or_else(|| "环境不存在".to_string())?;
        let app = self
            .store
            .get_browser_app(&env.browser_app_id)?
            .ok_or_else(|| "浏览器应用不存在，请先在设置中添加".to_string())?;
        if !Path::new(&app.executable_path).exists() {
            return Err(format!("浏览器可执行文件不存在: {}", app.executable_path));
        }
        // Fingerprint kernel hash pinning.
        if app.kind == "fingerprint" {
            let actual = singbox::sha256_file(Path::new(&app.executable_path))?;
            match &app.sha256 {
                None => {
                    self.store.update_browser_app_sha(&app.id, &actual)?;
                }
                Some(expected) if !actual.eq_ignore_ascii_case(expected) => {
                    return Err(
                        "指纹内核哈希与已锁定值不一致，已阻止启动（内核可能被替换或已升级，请审计后重新添加）"
                            .to_string(),
                    );
                }
                _ => {}
            }
        }

        let profile_dir = Path::new(&env.user_data_dir);
        if env.kind == "fingerprint" {
            std::fs::create_dir_all(profile_dir).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(profile_dir, std::fs::Permissions::from_mode(0o700));
            }
        } else if !profile_dir.is_dir() {
            return Err(format!("user-data-dir 不存在: {}", env.user_data_dir));
        }
        if let Some(pid) = singleton_lock_pid(profile_dir) {
            if pid_alive(pid) {
                return Err(format!(
                    "该 user-data-dir 正被另一个浏览器进程占用 (pid {pid})，请先关闭它"
                ));
            }
        }

        // Proxy (fail-closed: no node + no direct-launch allowance = refuse).
        let settings = self.get_settings();
        let (endpoint, bridge, singbox_handle) = match &env.proxy_node_id {
            Some(node_id) => {
                let node = self
                    .store
                    .get_proxy_node(node_id)?
                    .ok_or_else(|| "绑定的代理节点不存在".to_string())?;
                let (ep, b, s) = self.start_proxy_for_node(&node).await?;
                (Some(ep), b, s)
            }
            None => {
                if !settings.allow_direct_launch {
                    return Err(
                        "该环境未绑定代理节点，已阻止直连启动（可在设置中允许直连）".to_string()
                    );
                }
                (None, None, None)
            }
        };

        let args = build_launch_args(&env, endpoint.as_ref(), opts.debug_port, opts.window);
        let child = Command::new(&app.executable_path)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动浏览器失败: {e}"))?;
        let pid = child.id();
        self.store.touch_launched(id);
        self.running.lock().unwrap().insert(
            id.to_string(),
            RunningEnv {
                pid,
                child,
                bridge,
                singbox: singbox_handle,
                debug_port: opts.debug_port,
            },
        );
        Ok(())
    }

    /// Bring a running environment's browser window to the front (dock click).
    /// macOS: ask System Events to make the process with this unix id
    /// frontmost — distinguishes multiple profiles of the same .app, which
    /// `open -a` cannot. Needs the Automation/Accessibility permission macOS
    /// prompts for on first use.
    pub fn focus_environment(&self, id: &str) -> Result<(), String> {
        self.reap_dead();
        let pid = self
            .running
            .lock()
            .unwrap()
            .get(id)
            .map(|r| r.pid)
            .ok_or_else(|| "该环境未在运行".to_string())?;
        #[cfg(target_os = "macos")]
        {
            let script = format!(
                "tell application \"System Events\" to set frontmost of \
                 (first process whose unix id is {pid}) to true"
            );
            let out = Command::new("osascript")
                .arg("-e")
                .arg(&script)
                .output()
                .map_err(|e| format!("置前窗口失败: {e}"))?;
            if out.status.success() {
                Ok(())
            } else {
                let err = String::from_utf8_lossy(&out.stderr);
                Err(format!(
                    "置前窗口失败（可能需要允许千面浏览器控制 System Events：系统设置 → 隐私与安全性 → 自动化）: {}",
                    err.trim()
                ))
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = pid;
            Err("置前窗口仅支持 macOS".to_string())
        }
    }

    pub fn stop_environment(&self, id: &str) -> Result<(), String> {
        let mut running = self.running.lock().unwrap();
        let mut entry = running
            .remove(id)
            .ok_or_else(|| "该环境未在运行（或不是由本应用启动）".to_string())?;
        drop(running);
        #[cfg(unix)]
        unsafe {
            libc::kill(entry.pid as i32, libc::SIGTERM);
        }
        for _ in 0..50 {
            if matches!(entry.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if matches!(entry.child.try_wait(), Ok(None)) {
            let _ = entry.child.kill();
            let _ = entry.child.wait();
        }
        if let Some(b) = &entry.bridge {
            b.stop();
        }
        if let Some(s) = &mut entry.singbox {
            s.stop();
        }
        Ok(())
    }
}
