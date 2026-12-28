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
                map.insert(k.to_string(), v.to_string());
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
        _ => None,
    }
}

/// Build a sing-box config: local no-auth socks inbound -> node outbound.
pub fn build_config(node: &ProxyNode, raw_uri: &str, local_port: u16) -> Result<Value, String> {
    let params = query_params(raw_uri);
    let parsed = crate::subscription::parse_node_uri(raw_uri)
        .ok_or_else(|| "无法解析节点 URI".to_string())?;
    let mut outbound = match node.protocol.as_str() {
        "ss" => json!({
            "type": "shadowsocks",
            "tag": "out",
            "server": node.host,
            "server_port": node.port,
            "method": parsed.username.clone().unwrap_or_default(),
            "password": parsed.password.clone().unwrap_or_default(),
        }),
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
                _ => {}
            }
            if v.get("tls").and_then(|t| t.as_str()) == Some("tls") {
                o["tls"] = json!({
                    "enabled": true,
                    "server_name": v.get("sni").and_then(|s| s.as_str())
                        .or_else(|| v.get("host").and_then(|h| h.as_str()))
                        .unwrap_or(&node.host),
                });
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
            if let Some(t) = transport(&params) {
                o["transport"] = t;
            }
            o
        }
        "hysteria2" => json!({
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
        }),
        "socks5" => json!({
            "type": "socks",
            "tag": "out",
            "server": node.host,
            "server_port": node.port,
            "username": parsed.username,
            "password": parsed.password,
        }),
        "http" | "https" => json!({
            "type": "http",
            "tag": "out",
            "server": node.host,
            "server_port": node.port,
            "username": parsed.username,
            "password": parsed.password,
        }),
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
        .ok_or_else(|| "未配置 sing-box 路径：请在设置中填写 sing-box 二进制路径".to_string())?;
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
