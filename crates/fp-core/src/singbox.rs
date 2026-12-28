use crate::models::ProxyNode;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct SingboxHandle {
    pub port: u16,
    child: Child,
    config_path: PathBuf,
}

impl SingboxHandle {
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.config_path);
    }
}

impl Drop for SingboxHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    let mut h = Sha256::new();
    h.update(&data);
    Ok(format!("{:x}", h.finalize()))
}

fn query_params(uri: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    if let Some((_, q)) = uri.split_once('?') {
        let q = q.split('#').next().unwrap_or("");
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(k.to_string(), crate::subscription::percent_decode(v));
            }
        }
    }
    map
}

fn transport(params: &std::collections::HashMap<String, String>) -> Option<Value> {
    match params.get("type").map(|s| s.as_str()) {
        Some("ws") => Some(json!({
            "type": "ws",
            "path": params.get("path").cloned().unwrap_or_else(|| "/".to_string()),
            "headers": { "Host": params.get("host").cloned().unwrap_or_default() }
        })),
        Some("grpc") => Some(json!({
            "type": "grpc",
            "service_name": params.get("serviceName").cloned().unwrap_or_default()
        })),
        Some("httpupgrade") => Some(json!({
            "type": "httpupgrade",
            "host": params.get("host").cloned().unwrap_or_default(),
            "path": params.get("path").cloned().unwrap_or_else(|| "/".to_string()),
        })),
        Some("http") => Some(json!({
            "type": "http",
            "host": [params.get("host").cloned().unwrap_or_default()],
            "path": params.get("path").cloned().unwrap_or_else(|| "/".to_string()),
        })),
        _ => None,
    }
}

fn alpn_value(params: &std::collections::HashMap<String, String>) -> Option<Value> {
    params.get("alpn").and_then(|a| {
        let parts: Vec<&str> = a
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(json!(parts))
        }
    })
}

/// Build a sing-box config: local no-auth socks inbound -> node outbound.
pub fn build_config(node: &ProxyNode, raw_uri: &str, local_port: u16) -> Result<Value, String> {
    let params = query_params(raw_uri);
    let parsed = crate::subscription::parse_node_uri(raw_uri)
        .ok_or_else(|| "无法解析节点 URI".to_string())?;
    let mut outbound = match node.protocol.as_str() {
        "ss" => {
            let mut o = json!({
                "type": "shadowsocks",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "method": parsed.username.clone().unwrap_or_default(),
                "password": parsed.password.clone().unwrap_or_default(),
            });
            if let Some(plugin) = params.get("plugin").filter(|v| !v.is_empty()) {
                o["plugin"] = json!(plugin);
                if let Some(opts) = params.get("plugin-opts").filter(|v| !v.is_empty()) {
                    o["plugin_opts"] = json!(opts);
                }
            }
            o
        }
        "vmess" => {
            let rest = raw_uri.split_once("://").map(|(_, r)| r).unwrap_or("");
            let main = rest.split('#').next().unwrap_or("");
            let decoded = crate::subscription::decode_base64(main).ok_or("vmess 解码失败")?;
            let v: Value = serde_json::from_slice(&decoded).map_err(|e| e.to_string())?;
            let mut o = json!({
                "type": "vmess",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "uuid": v.get("id").and_then(|i| i.as_str()).unwrap_or_default(),
                "security": v.get("scy").and_then(|s| s.as_str()).unwrap_or("auto"),
                "alter_id": v.get("aid").and_then(|a| a.as_str()).and_then(|a| a.parse::<i64>().ok()).unwrap_or(0),
            });
            match v.get("net").and_then(|n| n.as_str()) {
                Some("ws") => {
                    o["transport"] = json!({
                        "type": "ws",
                        "path": v.get("path").and_then(|p| p.as_str()).unwrap_or("/"),
                        "headers": { "Host": v.get("host").and_then(|h| h.as_str()).unwrap_or_default() }
                    });
                }
                Some("grpc") => {
                    o["transport"] = json!({
                        "type": "grpc",
                        "service_name": v.get("path").and_then(|p| p.as_str()).unwrap_or_default()
                    });
                }
                Some("httpupgrade") => {
                    o["transport"] = json!({
                        "type": "httpupgrade",
                        "host": v.get("host").and_then(|h| h.as_str()).unwrap_or_default(),
                        "path": v.get("path").and_then(|p| p.as_str()).unwrap_or("/"),
                    });
                }
                Some("http") => {
                    o["transport"] = json!({
                        "type": "http",
                        "host": [v.get("host").and_then(|h| h.as_str()).unwrap_or_default()],
                        "path": v.get("path").and_then(|p| p.as_str()).unwrap_or("/"),
                    });
                }
                _ => {}
            }
            if v.get("tls").and_then(|t| t.as_str()) == Some("tls") {
                let mut tls = json!({
                    "enabled": true,
                    "server_name": v.get("sni").and_then(|s| s.as_str()).filter(|s| !s.is_empty())
                        .or_else(|| v.get("host").and_then(|h| h.as_str()).filter(|h| !h.is_empty()))
                        .unwrap_or(&node.host),
                    "insecure": v.get("allowInsecure").and_then(|i| i.as_bool()).unwrap_or(false),
                });
                if let Some(alpn) = v
                    .get("alpn")
                    .and_then(|a| a.as_str())
                    .filter(|a| !a.is_empty())
                {
                    tls["alpn"] = json!(alpn.split(',').map(|s| s.trim()).collect::<Vec<_>>());
                }
                o["tls"] = tls;
            }
            o
        }
        "trojan" => {
            let mut o = json!({
                "type": "trojan",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "password": parsed.password.clone().unwrap_or_default(),
                "tls": {
                    "enabled": true,
                    "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                    "insecure": params.get("allowInsecure").map(|v| v == "1").unwrap_or(false),
                }
            });
            if let Some(alpn) = alpn_value(&params) {
                o["tls"]["alpn"] = alpn;
            }
            if let Some(fp) = params.get("fp").filter(|v| !v.is_empty()) {
                o["tls"]["utls"] = json!({ "enabled": true, "fingerprint": fp });
            }
            if let Some(t) = transport(&params) {
                o["transport"] = t;
            }
            o
        }
        "vless" => {
            let mut o = json!({
                "type": "vless",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "uuid": parsed.username.clone().unwrap_or_default(),
            });
            if let Some(flow) = params.get("flow") {
                o["flow"] = json!(flow);
            }
            match params.get("security").map(|s| s.as_str()) {
                Some("reality") => {
                    o["tls"] = json!({
                        "enabled": true,
                        "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                        "utls": { "enabled": true, "fingerprint": params.get("fp").cloned().unwrap_or_else(|| "chrome".to_string()) },
                        "reality": {
                            "enabled": true,
                            "public_key": params.get("pbk").cloned().unwrap_or_default(),
                            "short_id": params.get("sid").cloned().unwrap_or_default(),
                        }
                    });
                }
                Some("tls") => {
                    o["tls"] = json!({
                        "enabled": true,
                        "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                        "insecure": params.get("allowInsecure").map(|v| v == "1").unwrap_or(false),
                    });
                }
                _ => {}
            }
            if o.get("tls").is_some() {
                if let Some(alpn) = alpn_value(&params) {
                    o["tls"]["alpn"] = alpn;
                }
            }
            if let Some(t) = transport(&params) {
                o["transport"] = t;
            }
            o
        }
        "hysteria2" => {
            let mut o = json!({
            "type": "hysteria2",
            "tag": "out",
            "server": node.host,
            "server_port": node.port,
            "password": parsed.password.clone().unwrap_or_default(),
                "tls": {
                    "enabled": true,
                    "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                    "insecure": params.get("insecure").map(|v| v == "1").unwrap_or(false),
                }
            });
            if let Some(alpn) = alpn_value(&params) {
                o["tls"]["alpn"] = alpn;
            }
            if let Some(obfs) = params.get("obfs").filter(|v| !v.is_empty()) {
                o["obfs"] = json!({
                    "type": obfs,
                    "password": params.get("obfs-password").cloned().unwrap_or_default(),
                });
            }
            if let Some(ports) = params.get("ports").filter(|v| !v.is_empty()) {
                let server_ports: Vec<String> = ports
                    .split([',', '/'])
                    .map(|x| x.trim())
                    .filter(|x| !x.is_empty())
                    .map(
                        |part| match part.split_once('-').or_else(|| part.split_once(':')) {
                            Some((a, b)) => format!("{}:{}", a.trim(), b.trim()),
                            None => format!("{part}:{part}"),
                        },
                    )
                    .collect();
                if !server_ports.is_empty() {
                    o.as_object_mut().map(|m| m.remove("server_port"));
                    o["server_ports"] = json!(server_ports);
                }
            }
            for (param, key) in [("up", "up_mbps"), ("down", "down_mbps")] {
                if let Some(mbps) = params
                    .get(param)
                    .and_then(|v| {
                        v.chars()
                            .take_while(|c| c.is_ascii_digit())
                            .collect::<String>()
                            .parse::<i64>()
                            .ok()
                    })
                    .filter(|n| *n > 0)
                {
                    o[key] = json!(mbps);
                }
            }
            o
        }
        "anytls" => {
            let mut o = json!({
                "type": "anytls",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "password": parsed.password.clone().unwrap_or_default(),
                "tls": {
                    "enabled": true,
                    "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                    "insecure": params.get("allowInsecure").map(|v| v == "1").unwrap_or(false),
                }
            });
            if let Some(alpn) = alpn_value(&params) {
                o["tls"]["alpn"] = alpn;
            }
            if let Some(fp) = params.get("fp").filter(|v| !v.is_empty()) {
                o["tls"]["utls"] = json!({ "enabled": true, "fingerprint": fp });
            }
            o
        }
        "tuic" => {
            let mut o = json!({
                "type": "tuic",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "uuid": parsed.username.clone().unwrap_or_default(),
                "password": parsed.password.clone().unwrap_or_default(),
                "congestion_control": params.get("congestion_control").cloned().unwrap_or_else(|| "bbr".to_string()),
                "tls": {
                    "enabled": true,
                    "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                    "insecure": params.get("allowInsecure").map(|v| v == "1").unwrap_or(false),
                }
            });
            if let Some(alpn) = alpn_value(&params) {
                o["tls"]["alpn"] = alpn;
            }
            o
        }
        "socks5" => json!({
            "type": "socks",
            "tag": "out",
            "server": node.host,
            "server_port": node.port,
            "username": parsed.username,
            "password": parsed.password,
        }),
        "http" | "https" => {
            let mut o = json!({
                "type": "http",
                "tag": "out",
                "server": node.host,
                "server_port": node.port,
                "username": parsed.username,
                "password": parsed.password,
            });
            if node.protocol == "https" {
                o["tls"] = json!({
                    "enabled": true,
                    "server_name": params.get("sni").cloned().unwrap_or_else(|| node.host.clone()),
                    "insecure": params.get("allowInsecure").map(|v| v == "1").unwrap_or(false),
                });
            }
            o
        }
        other => return Err(format!("sing-box 不支持的协议: {other}")),
    };
    if outbound.get("tag").is_none() {
        outbound["tag"] = json!("out");
    }
    Ok(json!({
        "log": { "level": "error" },
        "inbounds": [{
            "type": "socks",
            "tag": "in",
            "listen": "127.0.0.1",
            "listen_port": local_port
        }],
        "outbounds": [outbound]
    }))
}

pub fn pick_free_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

/// Spawn sing-box for a node. `expected_sha256`: if Some, verify binary hash.
pub async fn start_singbox(
    node: &ProxyNode,
    raw_uri: &str,
    singbox_path: Option<&str>,
    expected_sha256: Option<&str>,
    work_dir: &Path,
) -> Result<SingboxHandle, String> {
    let bin = singbox_path
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| {
            "未找到 sing-box：内置 sidecar 缺失且设置中未填写 sing-box 路径".to_string()
        })?;
    let bin_path = Path::new(bin);
    if !bin_path.exists() {
        return Err(format!("sing-box 二进制不存在: {bin}"));
    }
    if let Some(expected) = expected_sha256 {
        let actual = sha256_file(bin_path)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err("sing-box 二进制哈希与已锁定值不一致，已阻止启动".to_string());
        }
    }
    let port = pick_free_port()?;
    let config = build_config(node, raw_uri, port)?;
    std::fs::create_dir_all(work_dir).map_err(|e| e.to_string())?;
    let config_path = work_dir.join(format!("singbox-{}-{}.json", node.id, port));
    std::fs::write(&config_path, serde_json::to_string(&config).unwrap())
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o600));
    }
    let mut child = Command::new(bin_path)
        .args(["run", "-c"])
        .arg(&config_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 sing-box 失败: {e}"))?;
    // Wait for the inbound port to accept.
    for _ in 0..40 {
        if let Ok(Some(status)) = child.try_wait() {
            let _ = std::fs::remove_file(&config_path);
            return Err(format!(
                "sing-box 启动后立即退出 ({status})，请检查节点配置"
            ));
        }
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return Ok(SingboxHandle {
                port,
                child,
                config_path,
            });
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let _ = child.kill();
    let _ = std::fs::remove_file(&config_path);
    Err("sing-box 启动超时".to_string())
}
