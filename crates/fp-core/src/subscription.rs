use crate::models::ParsedNode;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};

/// Providers pick the subscription format by User-Agent. Same rotation as
/// the diehao (叠号) project: clash.meta first (Clash YAML), then other
/// common clients (base64 URI lines / sing-box JSON).
const SUBSCRIPTION_USER_AGENTS: &[&str] = &[
    "clash.meta/1.19.15",
    "clash-verge/v2.4.7",
    "Shadowrocket/2650 CFNetwork/3826.500.131 Darwin/24.5.0",
    "sing-box 1.12.24",
];

async fn fetch_subscription_text(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
) -> Result<String, String> {
    let resp = client
        .get(url)
        .header("User-Agent", ua)
        .header("Accept", "*/*")
        .send()
        .await
        .map_err(|e| format!("拉取订阅失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let hint = text.trim();
        return Err(
            if !hint.is_empty() && hint.chars().count() <= 80 && !hint.contains('<') {
                format!("订阅服务器返回异常状态 HTTP {} ({hint})", status.as_u16())
            } else {
                format!("订阅服务器返回异常状态 HTTP {}", status.as_u16())
            },
        );
    }
    if text.len() > 10 * 1024 * 1024 {
        return Err("订阅内容过大（超过 10MB）".to_string());
    }
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// Last-resort fetch via the system curl (same fallback as diehao): handles
/// providers whose TLS/gzip behaviour reqwest chokes on.
async fn fetch_subscription_via_curl(url: &str, ua: &str) -> Result<String, String> {
    let target = url.to_string();
    let ua = ua.to_string();
    let out = tokio::task::spawn_blocking(move || {
        std::process::Command::new("curl")
            .args([
                "-sSLk",
                "--compressed",
                "--max-time",
                "25",
                "-A",
                &ua,
                "--",
                &target,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()
    })
    .await
    .map_err(|e| format!("curl 调用失败: {e}"))?
    .map_err(|e| format!("执行 curl 失败: {e}"))?;
    if !out.status.success() && out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("curl 请求失败 ({})", out.status)
        } else {
            format!("curl 请求失败: {err}")
        });
    }
    let body = String::from_utf8_lossy(&out.stdout).to_string();
    Ok(body.strip_prefix('\u{feff}').unwrap_or(&body).to_string())
}

pub async fn fetch_subscription(url: &str) -> Result<Vec<ParsedNode>, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let mut first_err: Option<String> = None;
    let mut last_body: Option<String> = None;
    for ua in SUBSCRIPTION_USER_AGENTS {
        match fetch_subscription_text(&client, url, ua).await {
            Ok(text) => {
                let nodes = parse_subscription_content(&text);
                if !nodes.is_empty() {
                    return Ok(nodes);
                }
                last_body = Some(text);
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    for ua in [SUBSCRIPTION_USER_AGENTS[0], SUBSCRIPTION_USER_AGENTS[2]] {
        if let Ok(text) = fetch_subscription_via_curl(url, ua).await {
            let nodes = parse_subscription_content(&text);
            if !nodes.is_empty() {
                return Ok(nodes);
            }
            last_body = Some(text);
        }
    }
    match last_body {
        Some(text) => Err(describe_empty_subscription(&text)),
        None => Err(first_err.unwrap_or_else(|| "拉取订阅失败".to_string())),
    }
}

/// Human-readable diagnosis for a subscription body with zero parseable
/// nodes. Never includes the subscription URL/token.
pub fn describe_empty_subscription(text: &str) -> String {
    let trimmed = text.trim();
    let kind = if trimmed.is_empty() {
        "空内容"
    } else if trimmed.starts_with('<')
        || trimmed.to_ascii_lowercase().contains("<html")
        || trimmed.to_ascii_lowercase().contains("<!doctype")
    {
        "疑似 HTML 页面（可能是登录页/验证页，订阅链接可能已失效或需要登录）"
    } else if trimmed
        .lines()
        .any(|l| l.trim_start().starts_with("proxies:"))
    {
        "疑似 Clash YAML（proxies 列表为空或节点字段不完整）"
    } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
        "疑似 JSON（未找到 sing-box outbounds 节点）"
    } else if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "+/=-_ \t\r\n".contains(c))
    {
        "疑似 base64 内容（解码后没有可识别的节点 URI）"
    } else {
        "未知文本格式"
    };
    let preview: String = trimmed
        .chars()
        .take(80)
        .collect::<String>()
        .replace(['\n', '\r', '\t'], " ");
    format!(
        "订阅内容中没有可解析的节点（内容类型：{kind}；开头预览：「{preview}」）。请确认订阅链接有效且未过期。"
    )
}

pub fn parse_subscription_content(text: &str) -> Vec<ParsedNode> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Some(nodes) = parse_structured_content(trimmed) {
        if !nodes.is_empty() {
            return nodes;
        }
    }
    let body = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        decode_base64(&compact)
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_else(|| trimmed.to_string())
    };
    // Some providers base64-wrap Clash YAML / sing-box JSON.
    if let Some(nodes) = parse_structured_content(body.trim()) {
        if !nodes.is_empty() {
            return nodes;
        }
    }
    body.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter_map(parse_node_uri)
        .collect()
}

/// Clash YAML (`proxies:`) or sing-box JSON (`outbounds:`) content.
/// Returns None when the content is neither format.
fn parse_structured_content(text: &str) -> Option<Vec<ParsedNode>> {
    if text.starts_with('{') || text.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
            if v.get("outbounds").is_some() {
                return Some(parse_singbox_outbounds(&v));
            }
        }
        return None;
    }
    if text.contains("proxies:") {
        // Parse YAML into a JSON Value (diehao approach); if the whole
        // document fails (exotic top-level keys), retry with just the
        // proxies section.
        let parsed = serde_yaml::from_str::<serde_json::Value>(text)
            .ok()
            .or_else(|| {
                let mut section = String::new();
                let mut in_proxies = false;
                for line in text.lines() {
                    if !in_proxies {
                        if line.trim_start().starts_with("proxies:")
                            && !line.starts_with([' ', '\t'])
                        {
                            in_proxies = true;
                            section.push_str(line);
                            section.push('\n');
                        }
                    } else if !line.is_empty() && !line.starts_with([' ', '\t', '#']) {
                        break;
                    } else {
                        section.push_str(line);
                        section.push('\n');
                    }
                }
                if section.is_empty() {
                    None
                } else {
                    serde_yaml::from_str::<serde_json::Value>(&section).ok()
                }
            });
        if let Some(v) = parsed {
            if let Some(proxies) = v.get("proxies").and_then(|p| p.as_array()) {
                return Some(proxies.iter().filter_map(parse_clash_proxy).collect());
            }
        }
        return Some(Vec::new());
    }
    None
}

// ---------- raw URI reconstruction (consumed by singbox::build_config) ----------

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn host_for_uri(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

fn build_uri(
    scheme: &str,
    userinfo: Option<&str>,
    host: &str,
    port: i64,
    query: &[(&str, Option<String>)],
    name: &str,
) -> String {
    let mut uri = format!("{scheme}://");
    if let Some(u) = userinfo.filter(|u| !u.is_empty()) {
        uri.push_str(u);
        uri.push('@');
    }
    uri.push_str(&format!("{}:{port}", host_for_uri(host)));
    let pairs: Vec<String> = query
        .iter()
        .filter_map(|(k, v)| {
            v.as_ref()
                .filter(|v| !v.is_empty())
                .map(|v| format!("{k}={}", pct_encode(v)))
        })
        .collect();
    if !pairs.is_empty() {
        uri.push('?');
        uri.push_str(&pairs.join("&"));
    }
    uri.push('#');
    uri.push_str(&pct_encode(name));
    uri
}

fn bool_param(b: bool) -> Option<String> {
    if b {
        Some("1".to_string())
    } else {
        None
    }
}

/// Transport fields shared by Clash / sing-box node descriptions.
#[derive(Default)]
struct TransportOpts {
    network: Option<String>, // ws / grpc / httpupgrade / http
    path: Option<String>,
    host: Option<String>,
    service_name: Option<String>,
}

impl TransportOpts {
    fn query(&self) -> Vec<(&'static str, Option<String>)> {
        let network = self
            .network
            .as_deref()
            .filter(|n| matches!(*n, "ws" | "grpc" | "httpupgrade" | "http" | "h2"))
            .map(|n| {
                if n == "h2" {
                    "http".to_string()
                } else {
                    n.to_string()
                }
            });
        vec![
            ("type", network),
            ("path", self.path.clone()),
            ("host", self.host.clone()),
            ("serviceName", self.service_name.clone()),
        ]
    }
}

fn vmess_raw_uri(
    name: &str,
    host: &str,
    port: i64,
    uuid: &str,
    alter_id: i64,
    cipher: Option<&str>,
    tls: bool,
    sni: Option<&str>,
    insecure: bool,
    alpn: Option<&str>,
    transport: &TransportOpts,
) -> String {
    let (net, path, ws_host) = match transport.network.as_deref() {
        Some("ws") => ("ws", transport.path.clone(), transport.host.clone()),
        Some("grpc") => ("grpc", transport.service_name.clone(), None),
        Some("httpupgrade") => (
            "httpupgrade",
            transport.path.clone(),
            transport.host.clone(),
        ),
        Some("http") | Some("h2") => ("http", transport.path.clone(), transport.host.clone()),
        _ => ("tcp", None, None),
    };
    let v = serde_json::json!({
        "v": "2",
        "ps": name,
        "add": host,
        "port": port.to_string(),
        "id": uuid,
        "aid": alter_id.to_string(),
        "scy": cipher.unwrap_or("auto"),
        "net": net,
        "type": "none",
        "host": ws_host.unwrap_or_default(),
        "path": path.unwrap_or_default(),
        "tls": if tls { "tls" } else { "" },
        "sni": sni.unwrap_or_default(),
        "alpn": alpn.unwrap_or_default(),
        "allowInsecure": insecure,
    });
    format!("vmess://{}", STANDARD.encode(v.to_string()))
}

fn make_node(
    name: String,
    protocol: &str,
    host: String,
    port: i64,
    username: Option<String>,
    password: Option<String>,
    raw_uri: Option<String>,
) -> ParsedNode {
    ParsedNode {
        country: guess_country(&name),
        name,
        protocol: protocol.to_string(),
        host,
        port,
        username,
        password,
        raw_uri,
    }
}

// ---------- shared JSON-value helpers (Clash YAML is parsed into these) ----------

fn j_str(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        v.get(*k).and_then(|x| match x {
            serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
    })
}

fn j_i64(v: &serde_json::Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| {
        v.get(*k).and_then(|x| match x {
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        })
    })
}

/// Port may be "443", 443, or a range/list like "443,8443" / "20000-30000"
/// (diehao val_as_u16): take the first port.
fn j_port(v: &serde_json::Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| {
        v.get(*k).and_then(|x| match x {
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s
                .trim()
                .split([',', '-', '/'])
                .next()
                .and_then(|first| first.trim().parse().ok()),
            _ => None,
        })
    })
}

fn j_bool(v: &serde_json::Value, keys: &[&str]) -> bool {
    keys.iter().any(|k| match v.get(*k) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().map(|x| x != 0).unwrap_or(false),
        Some(serde_json::Value::String(s)) => {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "tls"
            )
        }
        _ => false,
    })
}

fn j_alpn(v: &serde_json::Value) -> Option<String> {
    match v.get("alpn") {
        Some(serde_json::Value::Array(arr)) => {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(","))
            }
        }
        Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn first_str_or_arr(v: Option<&serde_json::Value>) -> Option<String> {
    let v = v?;
    match v {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        serde_json::Value::Array(arr) => arr.first().and_then(|x| match x {
            serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            _ => None,
        }),
        _ => None,
    }
}

// ---------- Clash YAML (adapted from diehao convert_clash_proxy_to_node) ----------

fn clash_transport(p: &serde_json::Value) -> TransportOpts {
    let network = j_str(p, &["network"]);
    let mut t = TransportOpts {
        network: network.clone(),
        ..Default::default()
    };
    match network.as_deref() {
        Some("ws") => {
            if let Some(opts) = p.get("ws-opts") {
                t.path = j_str(opts, &["path"]);
                if let Some(headers) = opts.get("headers") {
                    t.host = j_str(headers, &["Host", "host"]);
                }
            }
        }
        Some("grpc") => {
            if let Some(opts) = p.get("grpc-opts") {
                t.service_name = j_str(opts, &["grpc-service-name", "service-name"]);
            }
        }
        Some("h2") | Some("http") => {
            let h2 = p.get("h2-opts");
            let http = p.get("http-opts");
            t.path = first_str_or_arr(h2.and_then(|o| o.get("path")))
                .or_else(|| first_str_or_arr(http.and_then(|o| o.get("path"))));
            t.host = first_str_or_arr(h2.and_then(|o| o.get("host"))).or_else(|| {
                http.and_then(|o| o.get("headers"))
                    .and_then(|h| first_str_or_arr(h.get("Host").or_else(|| h.get("host"))))
            });
        }
        Some("httpupgrade") => {
            let opts = p.get("httpupgrade-opts").or_else(|| p.get("ws-opts"));
            if let Some(opts) = opts {
                t.path = j_str(opts, &["path"]);
                t.host = j_str(opts, &["host"]).or_else(|| {
                    opts.get("headers")
                        .and_then(|h| j_str(h, &["Host", "host"]))
                });
            }
        }
        _ => {}
    }
    t
}

/// Normalize Clash ss plugin name to the sing-box plugin name (diehao).
fn normalize_ss_plugin(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "obfs" | "simple-obfs" | "obfs-local" => Some("obfs-local".to_string()),
        "v2ray-plugin" => Some("v2ray-plugin".to_string()),
        _ => None,
    }
}

fn clash_ss_plugin_opts(plugin: &str, opts: &serde_json::Value) -> Option<String> {
    let mode = j_str(opts, &["mode"]);
    let host = j_str(opts, &["host"]);
    let path = j_str(opts, &["path"]);
    let mut parts: Vec<String> = Vec::new();
    if plugin == "obfs-local" {
        parts.push(format!("obfs={}", mode.as_deref().unwrap_or("http")));
        if let Some(h) = host {
            parts.push(format!("obfs-host={h}"));
        }
    } else {
        // v2ray-plugin
        parts.push(format!("mode={}", mode.as_deref().unwrap_or("websocket")));
        if let Some(h) = host {
            parts.push(format!("host={h}"));
        }
        if let Some(pa) = path {
            parts.push(format!("path={pa}"));
        }
        if j_bool(opts, &["tls"]) {
            parts.push("tls".to_string());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(";"))
    }
}

fn parse_clash_proxy(p: &serde_json::Value) -> Option<ParsedNode> {
    let kind = j_str(p, &["type"])?.to_ascii_lowercase();
    let server = j_str(p, &["server"])?.trim_matches(['[', ']']).to_string();
    if server.is_empty() {
        return None;
    }
    let port = j_port(p, &["port"]).filter(|p| *p > 0)?;
    let name = j_str(p, &["name"]).unwrap_or_else(|| format!("{server}:{port}"));
    let insecure = j_bool(p, &["skip-cert-verify", "allowInsecure", "insecure"]);
    let alpn = j_alpn(p);
    let fp = j_str(p, &["client-fingerprint", "fingerprint"]);
    match kind.as_str() {
        "ss" | "shadowsocks" => {
            let cipher = j_str(p, &["cipher", "method"])?;
            let password = j_str(p, &["password"])?;
            let userinfo = STANDARD.encode(format!("{cipher}:{password}"));
            let plugin = j_str(p, &["plugin"]).and_then(|raw| normalize_ss_plugin(&raw));
            let plugin_opts = plugin.as_ref().and_then(|pl| {
                p.get("plugin-opts")
                    .or_else(|| p.get("plugin_opts"))
                    .and_then(|o| clash_ss_plugin_opts(pl, o))
            });
            let query = vec![("plugin", plugin), ("plugin-opts", plugin_opts)];
            let raw = build_uri("ss", Some(&userinfo), &server, port, &query, &name);
            Some(make_node(
                name,
                "ss",
                server,
                port,
                Some(cipher),
                Some(password),
                Some(raw),
            ))
        }
        "vmess" => {
            let uuid = j_str(p, &["uuid"])?;
            let transport = clash_transport(p);
            let raw = vmess_raw_uri(
                &name,
                &server,
                port,
                &uuid,
                j_i64(p, &["alterId", "alter-id", "alter_id"]).unwrap_or(0),
                j_str(p, &["cipher"]).as_deref(),
                j_bool(p, &["tls"]),
                j_str(p, &["servername", "sni"]).as_deref(),
                insecure,
                alpn.as_deref(),
                &transport,
            );
            Some(make_node(
                name,
                "vmess",
                server,
                port,
                Some(uuid),
                None,
                Some(raw),
            ))
        }
        "trojan" => {
            let password = j_str(p, &["password"])?;
            let transport = clash_transport(p);
            let mut query = vec![
                ("sni", j_str(p, &["sni", "servername"])),
                ("allowInsecure", bool_param(insecure)),
                ("alpn", alpn),
                ("fp", fp),
            ];
            query.extend(transport.query());
            let raw = build_uri(
                "trojan",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "trojan",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "vless" => {
            let uuid = j_str(p, &["uuid"])?;
            let transport = clash_transport(p);
            let reality = p.get("reality-opts");
            let pbk = reality.and_then(|r| j_str(r, &["public-key"]));
            let sid = reality.and_then(|r| j_str(r, &["short-id"]));
            let security = if pbk.is_some() {
                "reality"
            } else if j_bool(p, &["tls"]) {
                "tls"
            } else {
                "none"
            };
            let mut query = vec![
                ("encryption", Some("none".to_string())),
                ("security", Some(security.to_string())),
                ("sni", j_str(p, &["servername", "sni"])),
                ("fp", fp),
                ("pbk", pbk),
                ("sid", sid),
                ("flow", j_str(p, &["flow"])),
                ("allowInsecure", bool_param(insecure)),
                ("alpn", alpn),
            ];
            query.extend(transport.query());
            let raw = build_uri("vless", Some(&uuid), &server, port, &query, &name);
            Some(make_node(
                name,
                "vless",
                server,
                port,
                Some(uuid),
                None,
                Some(raw),
            ))
        }
        "hysteria2" | "hy2" => {
            let password = j_str(p, &["password", "auth"])?;
            let query = vec![
                ("sni", j_str(p, &["sni", "servername"])),
                ("insecure", bool_param(insecure)),
                ("obfs", j_str(p, &["obfs"])),
                ("obfs-password", j_str(p, &["obfs-password"])),
                ("alpn", alpn),
                ("ports", j_str(p, &["ports"])),
                ("up", j_str(p, &["up"])),
                ("down", j_str(p, &["down"])),
            ];
            let raw = build_uri(
                "hysteria2",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "hysteria2",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "anytls" => {
            let password = j_str(p, &["password"])?;
            let query = vec![
                ("sni", j_str(p, &["sni", "servername"])),
                ("allowInsecure", bool_param(insecure)),
                ("alpn", alpn),
                ("fp", fp),
            ];
            let raw = build_uri(
                "anytls",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "anytls",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "tuic" => {
            let uuid = j_str(p, &["uuid"])?;
            let password = j_str(p, &["password"]).unwrap_or_default();
            let query = vec![
                ("sni", j_str(p, &["sni", "servername"])),
                ("allowInsecure", bool_param(insecure)),
                ("alpn", alpn),
                (
                    "congestion_control",
                    j_str(p, &["congestion-controller", "congestion_control"]),
                ),
            ];
            let userinfo = format!("{uuid}:{}", pct_encode(&password));
            let raw = build_uri("tuic", Some(&userinfo), &server, port, &query, &name);
            Some(make_node(
                name,
                "tuic",
                server,
                port,
                Some(uuid),
                Some(password),
                Some(raw),
            ))
        }
        "socks5" | "socks" | "http" | "https" => {
            let username = j_str(p, &["username"]);
            let password = j_str(p, &["password"]);
            let protocol = if kind == "socks" {
                "socks5".to_string()
            } else if kind == "http" && j_bool(p, &["tls"]) {
                "https".to_string()
            } else {
                kind.clone()
            };
            let userinfo = match (&username, &password) {
                (Some(u), Some(pw)) => Some(format!("{}:{}", pct_encode(u), pct_encode(pw))),
                (Some(u), None) => Some(pct_encode(u)),
                _ => None,
            };
            let query = vec![
                ("sni", j_str(p, &["sni", "servername"])),
                ("allowInsecure", bool_param(insecure)),
            ];
            let raw = build_uri(&protocol, userinfo.as_deref(), &server, port, &query, &name);
            Some(make_node(
                name,
                &protocol,
                server,
                port,
                username,
                password,
                Some(raw),
            ))
        }
        _ => None,
    }
}

// ---------- sing-box JSON ----------

struct TlsOpts {
    enabled: bool,
    server_name: Option<String>,
    insecure: bool,
    alpn: Option<String>,
    reality_public_key: Option<String>,
    reality_short_id: Option<String>,
    fingerprint: Option<String>,
}

fn singbox_tls(o: &serde_json::Value) -> TlsOpts {
    let tls = o.get("tls");
    let get = |k: &str| tls.and_then(|t| t.get(k));
    let alpn = match get("alpn") {
        Some(serde_json::Value::Array(arr)) => {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(","))
            }
        }
        Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let reality =
        get("reality").filter(|r| r.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true));
    TlsOpts {
        enabled: tls
            .map(|t| t.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true))
            .unwrap_or(false),
        server_name: get("server_name")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string()),
        insecure: get("insecure").and_then(|i| i.as_bool()).unwrap_or(false),
        alpn,
        reality_public_key: reality
            .and_then(|r| r.get("public_key"))
            .and_then(|s| s.as_str())
            .map(|s| s.to_string()),
        reality_short_id: reality
            .and_then(|r| r.get("short_id"))
            .and_then(|s| s.as_str())
            .map(|s| s.to_string()),
        fingerprint: get("utls")
            .and_then(|u| u.get("fingerprint"))
            .and_then(|s| s.as_str())
            .map(|s| s.to_string()),
    }
}

fn singbox_transport(o: &serde_json::Value) -> TransportOpts {
    let mut t = TransportOpts::default();
    if let Some(tr) = o.get("transport") {
        t.network = j_str(tr, &["type"]);
        t.path = j_str(tr, &["path"]);
        t.service_name = j_str(tr, &["service_name"]);
        t.host = j_str(tr, &["host"])
            .or_else(|| tr.get("headers").and_then(|h| j_str(h, &["Host", "host"])));
    }
    t
}

fn parse_singbox_outbounds(v: &serde_json::Value) -> Vec<ParsedNode> {
    let Some(outbounds) = v.get("outbounds").and_then(|o| o.as_array()) else {
        return Vec::new();
    };
    outbounds
        .iter()
        .filter_map(parse_singbox_outbound)
        .collect()
}

fn parse_singbox_outbound(o: &serde_json::Value) -> Option<ParsedNode> {
    let kind = j_str(o, &["type"])?.to_ascii_lowercase();
    if matches!(
        kind.as_str(),
        "direct" | "block" | "dns" | "selector" | "urltest"
    ) {
        return None;
    }
    let server = j_str(o, &["server"])?;
    let port = j_i64(o, &["server_port", "port"]).filter(|p| *p > 0)?;
    let name = j_str(o, &["tag"]).unwrap_or_else(|| format!("{kind} {server}:{port}"));
    let tls = singbox_tls(o);
    let transport = singbox_transport(o);
    match kind.as_str() {
        "shadowsocks" | "ss" => {
            let method = j_str(o, &["method"])?;
            let password = j_str(o, &["password"])?;
            let userinfo = STANDARD.encode(format!("{method}:{password}"));
            let query = vec![
                ("plugin", j_str(o, &["plugin"])),
                ("plugin-opts", j_str(o, &["plugin_opts"])),
            ];
            let raw = build_uri("ss", Some(&userinfo), &server, port, &query, &name);
            Some(make_node(
                name,
                "ss",
                server,
                port,
                Some(method),
                Some(password),
                Some(raw),
            ))
        }
        "vmess" => {
            let uuid = j_str(o, &["uuid"])?;
            let raw = vmess_raw_uri(
                &name,
                &server,
                port,
                &uuid,
                j_i64(o, &["alter_id"]).unwrap_or(0),
                j_str(o, &["security"]).as_deref(),
                tls.enabled,
                tls.server_name.as_deref(),
                tls.insecure,
                tls.alpn.as_deref(),
                &transport,
            );
            Some(make_node(
                name,
                "vmess",
                server,
                port,
                Some(uuid),
                None,
                Some(raw),
            ))
        }
        "trojan" => {
            let password = j_str(o, &["password"])?;
            let mut query = vec![
                ("sni", tls.server_name),
                ("allowInsecure", bool_param(tls.insecure)),
                ("alpn", tls.alpn),
            ];
            query.extend(transport.query());
            let raw = build_uri(
                "trojan",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "trojan",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "vless" => {
            let uuid = j_str(o, &["uuid"])?;
            let security = if tls.reality_public_key.is_some() {
                "reality"
            } else if tls.enabled {
                "tls"
            } else {
                "none"
            };
            let mut query = vec![
                ("encryption", Some("none".to_string())),
                ("security", Some(security.to_string())),
                ("sni", tls.server_name),
                ("fp", tls.fingerprint),
                ("pbk", tls.reality_public_key),
                ("sid", tls.reality_short_id),
                ("flow", j_str(o, &["flow"])),
                ("allowInsecure", bool_param(tls.insecure)),
                ("alpn", tls.alpn),
            ];
            query.extend(transport.query());
            let raw = build_uri("vless", Some(&uuid), &server, port, &query, &name);
            Some(make_node(
                name,
                "vless",
                server,
                port,
                Some(uuid),
                None,
                Some(raw),
            ))
        }
        "hysteria2" | "hy2" => {
            let password = j_str(o, &["password"])?;
            let obfs = o.get("obfs");
            let query = vec![
                ("sni", tls.server_name),
                ("insecure", bool_param(tls.insecure)),
                ("obfs", obfs.and_then(|b| j_str(b, &["type"]))),
                ("obfs-password", obfs.and_then(|b| j_str(b, &["password"]))),
                ("alpn", tls.alpn),
                (
                    "ports",
                    o.get("server_ports").and_then(|v| match v {
                        serde_json::Value::Array(arr) => Some(
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.replace(':', "-")))
                                .collect::<Vec<_>>()
                                .join(","),
                        ),
                        serde_json::Value::String(s) => Some(s.clone()),
                        _ => None,
                    }),
                ),
                ("up", j_str(o, &["up_mbps"])),
                ("down", j_str(o, &["down_mbps"])),
            ];
            let raw = build_uri(
                "hysteria2",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "hysteria2",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "anytls" => {
            let password = j_str(o, &["password"])?;
            let query = vec![
                ("sni", tls.server_name),
                ("allowInsecure", bool_param(tls.insecure)),
                ("alpn", tls.alpn),
                ("fp", tls.fingerprint),
            ];
            let raw = build_uri(
                "anytls",
                Some(&pct_encode(&password)),
                &server,
                port,
                &query,
                &name,
            );
            Some(make_node(
                name,
                "anytls",
                server,
                port,
                None,
                Some(password),
                Some(raw),
            ))
        }
        "tuic" => {
            let uuid = j_str(o, &["uuid"])?;
            let password = j_str(o, &["password"]).unwrap_or_default();
            let query = vec![
                ("sni", tls.server_name),
                ("allowInsecure", bool_param(tls.insecure)),
                ("alpn", tls.alpn),
                ("congestion_control", j_str(o, &["congestion_control"])),
            ];
            let userinfo = format!("{uuid}:{}", pct_encode(&password));
            let raw = build_uri("tuic", Some(&userinfo), &server, port, &query, &name);
            Some(make_node(
                name,
                "tuic",
                server,
                port,
                Some(uuid),
                Some(password),
                Some(raw),
            ))
        }
        "socks" | "socks5" | "http" | "https" => {
            let username = j_str(o, &["username"]);
            let password = j_str(o, &["password"]);
            let protocol = if kind == "socks" {
                "socks5".to_string()
            } else if kind == "http" && tls.enabled {
                "https".to_string()
            } else {
                kind.clone()
            };
            let userinfo = match (&username, &password) {
                (Some(u), Some(pw)) => Some(format!("{}:{}", pct_encode(u), pct_encode(pw))),
                (Some(u), None) => Some(pct_encode(u)),
                _ => None,
            };
            let raw = build_uri(&protocol, userinfo.as_deref(), &server, port, &[], &name);
            Some(make_node(
                name,
                &protocol,
                server,
                port,
                username,
                password,
                Some(raw),
            ))
        }
        _ => None,
    }
}

pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let cleaned: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return None;
    }
    let std_normalized = cleaned.replace('-', "+").replace('_', "/");
    let pad_len = (4 - (std_normalized.len() % 4)) % 4;
    let padded = format!("{std_normalized}{}", "=".repeat(pad_len));
    STANDARD
        .decode(padded.as_bytes())
        .or_else(|_| {
            base64::engine::general_purpose::STANDARD_NO_PAD.decode(std_normalized.as_bytes())
        })
        .or_else(|_| URL_SAFE_NO_PAD.decode(cleaned.as_bytes()))
        .ok()
}

fn pct_decode(s: &str) -> String {
    percent_decode(s)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn guess_country(name: &str) -> Option<String> {
    const HINTS: &[(&str, &str)] = &[
        ("日本", "JP"),
        ("东京", "JP"),
        ("大阪", "JP"),
        ("Japan", "JP"),
        ("Tokyo", "JP"),
        ("香港", "HK"),
        ("Hong Kong", "HK"),
        ("新加坡", "SG"),
        ("Singapore", "SG"),
        ("美国", "US"),
        ("洛杉矶", "US"),
        ("纽约", "US"),
        ("United States", "US"),
        ("英国", "GB"),
        ("伦敦", "GB"),
        ("London", "GB"),
        ("德国", "DE"),
        ("法兰克福", "DE"),
        ("Germany", "DE"),
        ("台湾", "TW"),
        ("台北", "TW"),
        ("Taiwan", "TW"),
        ("韩国", "KR"),
        ("首尔", "KR"),
        ("Korea", "KR"),
        ("Seoul", "KR"),
        ("澳大利亚", "AU"),
        ("悉尼", "AU"),
        ("Australia", "AU"),
        ("加拿大", "CA"),
        ("Canada", "CA"),
        ("法国", "FR"),
        ("France", "FR"),
        ("荷兰", "NL"),
        ("Netherlands", "NL"),
        ("印度", "IN"),
        ("India", "IN"),
    ];
    for (hint, code) in HINTS {
        if name.contains(hint) {
            return Some(code.to_string());
        }
    }
    None
}

fn split_name(uri: &str) -> (String, Option<String>) {
    match uri.split_once('#') {
        Some((main, name)) => (main.to_string(), Some(pct_decode(name))),
        None => (uri.to_string(), None),
    }
}

/// Parse userinfo@host:port (userinfo may be user:pass or just pass/uuid).
fn parse_authority(authority: &str) -> Option<(Option<String>, Option<String>, String, i64)> {
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u.to_string()), h.to_string()),
        None => (None, authority.to_string()),
    };
    let hostport = hostport.split(['?', '/']).next().unwrap_or("").to_string();
    let (host, port) = crate::proxy_bridge::split_host_port(&hostport, 0);
    if host.is_empty() || port == 0 {
        return None;
    }
    let (user, pass) = match userinfo {
        Some(u) => match u.split_once(':') {
            Some((a, b)) => (Some(pct_decode(a)), Some(pct_decode(b))),
            None => (Some(pct_decode(&u)), None),
        },
        None => (None, None),
    };
    Some((user, pass, host, port as i64))
}

pub fn parse_node_uri(line: &str) -> Option<ParsedNode> {
    let line = line.trim();
    let (scheme, rest) = line.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "ss" => parse_ss(line, rest),
        "vmess" => parse_vmess(line, rest),
        "trojan" | "vless" | "hysteria2" | "hy2" | "anytls" | "tuic" => {
            let (main, name) = split_name(rest);
            let (user, pass, host, port) = parse_authority(&main)?;
            // trojan/hysteria2: userinfo is the password; vless: uuid.
            let (username, password) = if scheme == "vless" {
                (user, None)
            } else if scheme == "tuic" {
                (user, pass)
            } else {
                (None, pass.or(user))
            };
            let protocol = if scheme == "hy2" {
                "hysteria2".to_string()
            } else {
                scheme.clone()
            };
            let name = name.unwrap_or_else(|| format!("{protocol} {host}:{port}"));
            Some(ParsedNode {
                country: guess_country(&name),
                name,
                protocol,
                host,
                port,
                username,
                password,
                raw_uri: Some(line.to_string()),
            })
        }
        "socks5" | "socks" | "http" | "https" => parse_manual_line(line),
        _ => None,
    }
}

fn parse_ss(line: &str, rest: &str) -> Option<ParsedNode> {
    let (main, name) = split_name(rest);
    // Forms: ss://base64(method:pass)@host:port  |  ss://base64(method:pass@host:port)
    let (method_pass, host, port) = if let Some((userinfo, hostport)) = main.rsplit_once('@') {
        let decoded = decode_base64(userinfo)
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_else(|| pct_decode(userinfo));
        let (host, port) = crate::proxy_bridge::split_host_port(
            hostport.split(['?', '/']).next().unwrap_or(""),
            0,
        );
        (decoded, host, port as i64)
    } else {
        let decoded = decode_base64(&main).and_then(|b| String::from_utf8(b).ok())?;
        let (mp, hostport) = decoded.rsplit_once('@')?;
        let (host, port) = crate::proxy_bridge::split_host_port(hostport, 0);
        (mp.to_string(), host, port as i64)
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    let (method, password) = method_pass.split_once(':')?;
    let name = name.unwrap_or_else(|| format!("ss {host}:{port}"));
    Some(ParsedNode {
        country: guess_country(&name),
        name,
        protocol: "ss".to_string(),
        host,
        port,
        username: Some(method.to_string()),
        password: Some(password.to_string()),
        raw_uri: Some(line.to_string()),
    })
}

fn parse_vmess(line: &str, rest: &str) -> Option<ParsedNode> {
    let (main, _name) = split_name(rest);
    let decoded = decode_base64(&main)?;
    let v: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let host = v.get("add")?.as_str()?.to_string();
    let port = match v.get("port")? {
        serde_json::Value::Number(n) => n.as_i64()?,
        serde_json::Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    let name = v
        .get("ps")
        .and_then(|p| p.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("vmess {host}:{port}"));
    Some(ParsedNode {
        country: guess_country(&name),
        name,
        protocol: "vmess".to_string(),
        host,
        port,
        username: v.get("id").and_then(|i| i.as_str()).map(|s| s.to_string()),
        password: None,
        raw_uri: Some(line.to_string()),
    })
}

/// Manual node line: socks5://user:pass@host:port, http://…, host:port:user:pass,
/// user:pass@host:port, host:port.
pub fn parse_manual_line(line: &str) -> Option<ParsedNode> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    if let Some((scheme, rest)) = line.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "socks5" | "socks" | "http" | "https") {
            return parse_node_uri(line);
        }
        let (main, name) = split_name(rest);
        let (user, pass, host, port) = parse_authority(&main)?;
        let protocol = if scheme == "socks" {
            "socks5".to_string()
        } else {
            scheme
        };
        let name = name.unwrap_or_else(|| format!("{protocol} {host}:{port}"));
        return Some(ParsedNode {
            country: guess_country(&name),
            name,
            protocol,
            host,
            port,
            username: user,
            password: pass,
            raw_uri: None,
        });
    }
    // host:port:user:pass first (password may itself contain '@').
    {
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        if parts.len() == 4 && !parts[0].contains('@') {
            if let Ok(port) = parts[1].parse::<i64>() {
                return Some(ParsedNode {
                    name: format!("socks5 {}:{}", parts[0], port),
                    protocol: "socks5".to_string(),
                    host: parts[0].to_string(),
                    port,
                    username: Some(parts[2].to_string()),
                    password: Some(parts[3].to_string()),
                    raw_uri: None,
                    country: None,
                });
            }
        }
    }
    if line.contains('@') {
        let (user, pass, host, port) = parse_authority(line)?;
        return Some(ParsedNode {
            country: None,
            name: format!("socks5 {host}:{port}"),
            protocol: "socks5".to_string(),
            host,
            port,
            username: user,
            password: pass,
            raw_uri: None,
        });
    }
    let parts: Vec<&str> = line.splitn(4, ':').collect();
    match parts.len() {
        2 => {
            let port: i64 = parts[1].parse().ok()?;
            Some(ParsedNode {
                name: format!("socks5 {}:{}", parts[0], port),
                protocol: "socks5".to_string(),
                host: parts[0].to_string(),
                port,
                username: None,
                password: None,
                raw_uri: None,
                country: None,
            })
        }
        4 => {
            let port: i64 = parts[1].parse().ok()?;
            Some(ParsedNode {
                name: format!("socks5 {}:{}", parts[0], port),
                protocol: "socks5".to_string(),
                host: parts[0].to_string(),
                port,
                username: Some(parts[2].to_string()),
                password: Some(parts[3].to_string()),
                raw_uri: None,
                country: None,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn manual_lines() {
        let n = parse_manual_line("socks5://alice:secret@1.2.3.4:1080").unwrap();
        assert_eq!(n.protocol, "socks5");
        assert_eq!(n.username.as_deref(), Some("alice"));
        assert_eq!(n.password.as_deref(), Some("secret"));
        assert_eq!(n.port, 1080);

        let n = parse_manual_line("http://bob:pw@proxy.example.com:8080").unwrap();
        assert_eq!(n.protocol, "http");
        assert_eq!(n.host, "proxy.example.com");

        let n = parse_manual_line("5.6.7.8:3128:carol:p@ss").unwrap();
        assert_eq!(n.host, "5.6.7.8");
        assert_eq!(n.port, 3128);
        assert_eq!(n.username.as_deref(), Some("carol"));
        assert_eq!(n.password.as_deref(), Some("p@ss"));

        let n = parse_manual_line("9.9.9.9:1080").unwrap();
        assert!(n.username.is_none());
    }

    #[test]
    fn subscription_uris() {
        let ss_userinfo = STANDARD.encode("aes-256-gcm:mypassword");
        let n =
            parse_node_uri(&format!("ss://{ss_userinfo}@ss.example.com:8388#日本节点")).unwrap();
        assert_eq!(n.protocol, "ss");
        assert_eq!(n.username.as_deref(), Some("aes-256-gcm"));
        assert_eq!(n.password.as_deref(), Some("mypassword"));
        assert_eq!(n.country.as_deref(), Some("JP"));

        let vmess_json = serde_json::json!({
            "v":"2","ps":"香港 vmess","add":"hk.example.com","port":"443",
            "id":"11111111-2222-3333-4444-555555555555","aid":"0","net":"ws","tls":"tls"
        });
        let n = parse_node_uri(&format!(
            "vmess://{}",
            STANDARD.encode(vmess_json.to_string())
        ))
        .unwrap();
        assert_eq!(n.protocol, "vmess");
        assert_eq!(n.host, "hk.example.com");
        assert_eq!(n.port, 443);
        assert_eq!(n.country.as_deref(), Some("HK"));

        let n =
            parse_node_uri("trojan://pw123@tj.example.com:443?sni=tj.example.com#新加坡").unwrap();
        assert_eq!(n.protocol, "trojan");
        assert_eq!(n.password.as_deref(), Some("pw123"));
        assert_eq!(n.country.as_deref(), Some("SG"));

        let n = parse_node_uri(
            "vless://11111111-2222-3333-4444-555555555555@vl.example.com:443?security=reality&pbk=abc&sid=01#US node",
        )
        .unwrap();
        assert_eq!(n.protocol, "vless");
        assert_eq!(
            n.username.as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );

        let n = parse_node_uri("hysteria2://pw@hy.example.com:8443#hy").unwrap();
        assert_eq!(n.protocol, "hysteria2");
        assert_eq!(n.password.as_deref(), Some("pw"));
    }

    const CLASH_YAML: &str = r#"
port: 7890
proxies:
  - name: 日本 SS
    type: ss
    server: ss.example.com
    port: 8388
    cipher: aes-256-gcm
    password: ss-pw
    udp: true
  - name: 香港 VMess
    type: vmess
    server: vm.example.com
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    alterId: 0
    cipher: auto
    tls: true
    servername: vm.example.com
    skip-cert-verify: true
    network: ws
    ws-opts:
      path: /ws-path?ed=2048
      headers:
        Host: cdn.example.com
  - name: 美国 Reality
    type: vless
    server: vl.example.com
    port: 443
    uuid: 22222222-3333-4444-5555-666666666666
    flow: xtls-rprx-vision
    tls: true
    servername: www.microsoft.com
    client-fingerprint: chrome
    reality-opts:
      public-key: AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abc
      short-id: 0123abcd
  - name: 新加坡 Trojan
    type: trojan
    server: tj.example.com
    port: 443
    password: tj-pw
    sni: tj.example.com
    skip-cert-verify: false
    alpn: [h2, http/1.1]
  - name: 韩国 HY2
    type: hysteria2
    server: hy.example.com
    port: 8443
    password: hy-pw
    sni: hy.example.com
    skip-cert-verify: true
    obfs: salamander
    obfs-password: obfs-pw
  - name: 台湾 SOCKS
    type: socks5
    server: sk.example.com
    port: 1080
    username: alice
    password: secret
  - name: 德国 AnyTLS
    type: anytls
    server: at.example.com
    port: 443
    password: at-pw
    sni: at.example.com
  - name: 英国 TUIC
    type: tuic
    server: tu.example.com
    port: 443
    uuid: 33333333-4444-5555-6666-777777777777
    password: tu-pw
    sni: tu.example.com
    congestion-controller: bbr
  - name: 缺字段节点
    type: ss
    server: broken.example.com
proxy-groups:
  - name: PROXY
    type: select
    proxies: [日本 SS]
"#;

    #[test]
    fn clash_yaml_subscription() {
        let nodes = parse_subscription_content(CLASH_YAML);
        assert_eq!(nodes.len(), 8, "broken node without port is skipped");
        let by_name = |n: &str| nodes.iter().find(|x| x.name == n).unwrap();

        let ss = by_name("日本 SS");
        assert_eq!(ss.protocol, "ss");
        assert_eq!(ss.username.as_deref(), Some("aes-256-gcm"));
        assert_eq!(ss.password.as_deref(), Some("ss-pw"));
        assert_eq!(ss.country.as_deref(), Some("JP"));

        let vm = by_name("香港 VMess");
        assert_eq!(vm.protocol, "vmess");
        assert_eq!(vm.country.as_deref(), Some("HK"));

        let vl = by_name("美国 Reality");
        assert_eq!(vl.protocol, "vless");
        let raw = vl.raw_uri.as_deref().unwrap();
        assert!(raw.contains("security=reality"), "{raw}");
        assert!(raw.contains("pbk=AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abc"));
        assert!(raw.contains("sid=0123abcd"));
        assert!(raw.contains("flow=xtls-rprx-vision"));
        assert!(raw.contains("fp=chrome"));
        assert!(raw.contains("sni=www.microsoft.com"));

        let tj = by_name("新加坡 Trojan");
        assert_eq!(tj.password.as_deref(), Some("tj-pw"));
        assert!(tj
            .raw_uri
            .as_deref()
            .unwrap()
            .contains("alpn=h2%2Chttp%2F1.1"));

        let hy = by_name("韩国 HY2");
        let raw = hy.raw_uri.as_deref().unwrap();
        assert!(raw.contains("obfs=salamander"), "{raw}");
        assert!(raw.contains("obfs-password=obfs-pw"));
        assert!(raw.contains("insecure=1"));

        assert_eq!(by_name("德国 AnyTLS").protocol, "anytls");
        let tu = by_name("英国 TUIC");
        assert_eq!(tu.protocol, "tuic");
        assert_eq!(tu.username.as_deref(), Some("33333333-4444-5555-6666-777777777777"));
        assert_eq!(tu.password.as_deref(), Some("tu-pw"));

        let sk = by_name("台湾 SOCKS");
        assert_eq!(sk.protocol, "socks5");
        assert_eq!(sk.username.as_deref(), Some("alice"));
        assert_eq!(sk.password.as_deref(), Some("secret"));

        // Every reconstructed raw_uri round-trips through the URI parser.
        for n in &nodes {
            let parsed = parse_node_uri(n.raw_uri.as_deref().unwrap())
                .unwrap_or_else(|| panic!("raw_uri not parseable for {}", n.name));
            assert_eq!(parsed.protocol, n.protocol, "{}", n.name);
            assert_eq!(parsed.host, n.host, "{}", n.name);
            assert_eq!(parsed.port, n.port, "{}", n.name);
        }
    }

    #[test]
    fn clash_nodes_build_singbox_config() {
        let nodes = parse_subscription_content(CLASH_YAML);
        for n in &nodes {
            let node = crate::models::ProxyNode {
                id: "test".to_string(),
                pool_id: "pool".to_string(),
                name: n.name.clone(),
                protocol: n.protocol.clone(),
                host: n.host.clone(),
                port: n.port,
                username: n.username.clone(),
                country: n.country.clone(),
                last_exit_ip: None,
                last_latency_ms: None,
                last_checked_at: None,
                last_check_ok: None,
                bound_env_ids: vec![],
            };
            let cfg = crate::singbox::build_config(&node, n.raw_uri.as_deref().unwrap(), 10808)
                .unwrap_or_else(|e| panic!("{}: {e}", n.name));
            let out = &cfg["outbounds"][0];
            assert_eq!(out["server"], n.host, "{}", n.name);
            match n.protocol.as_str() {
                "vmess" => {
                    assert_eq!(out["transport"]["type"], "ws");
                    assert_eq!(out["transport"]["path"], "/ws-path?ed=2048");
                    assert_eq!(out["transport"]["headers"]["Host"], "cdn.example.com");
                    assert_eq!(out["tls"]["server_name"], "vm.example.com");
                    assert_eq!(out["tls"]["insecure"], true);
                }
                "vless" => {
                    assert_eq!(out["flow"], "xtls-rprx-vision");
                    assert_eq!(
                        out["tls"]["reality"]["public_key"],
                        "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abc"
                    );
                    assert_eq!(out["tls"]["reality"]["short_id"], "0123abcd");
                    assert_eq!(out["tls"]["utls"]["fingerprint"], "chrome");
                }
                "trojan" => {
                    assert_eq!(out["tls"]["alpn"], serde_json::json!(["h2", "http/1.1"]));
                }
                "hysteria2" => {
                    assert_eq!(out["obfs"]["type"], "salamander");
                    assert_eq!(out["obfs"]["password"], "obfs-pw");
                    assert_eq!(out["tls"]["insecure"], true);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn singbox_json_subscription() {
        let body = serde_json::json!({
            "outbounds": [
                {"type": "direct", "tag": "direct"},
                {"type": "selector", "tag": "proxy", "outbounds": ["日本 SS"]},
                {"type": "shadowsocks", "tag": "日本 SS", "server": "ss.example.com",
                 "server_port": 8388, "method": "chacha20-ietf-poly1305", "password": "pw1"},
                {"type": "vless", "tag": "美国 Reality", "server": "vl.example.com",
                 "server_port": 443, "uuid": "22222222-3333-4444-5555-666666666666",
                 "flow": "xtls-rprx-vision",
                 "tls": {"enabled": true, "server_name": "www.apple.com",
                         "utls": {"enabled": true, "fingerprint": "firefox"},
                         "reality": {"enabled": true, "public_key": "PUBKEY", "short_id": "ab12"}}},
                {"type": "vmess", "tag": "香港 VMess", "server": "vm.example.com",
                 "server_port": 443, "uuid": "11111111-2222-3333-4444-555555555555",
                 "security": "auto", "alter_id": 0,
                 "tls": {"enabled": true, "server_name": "vm.example.com", "insecure": true},
                 "transport": {"type": "grpc", "service_name": "grpc-svc"}},
                {"type": "hysteria2", "tag": "韩国 HY2", "server": "hy.example.com",
                 "server_port": 8443, "password": "hy-pw",
                 "obfs": {"type": "salamander", "password": "obfs-pw"},
                 "tls": {"enabled": true, "server_name": "hy.example.com"}},
                {"type": "socks", "tag": "台湾 SOCKS", "server": "sk.example.com",
                 "server_port": 1080, "username": "alice", "password": "secret"}
            ]
        })
        .to_string();
        let nodes = parse_subscription_content(&body);
        assert_eq!(nodes.len(), 5);
        let by_name = |n: &str| nodes.iter().find(|x| x.name == n).unwrap();
        assert_eq!(by_name("日本 SS").protocol, "ss");
        assert_eq!(
            by_name("日本 SS").username.as_deref(),
            Some("chacha20-ietf-poly1305")
        );
        let vl = by_name("美国 Reality");
        let raw = vl.raw_uri.as_deref().unwrap();
        assert!(
            raw.contains("security=reality") && raw.contains("pbk=PUBKEY"),
            "{raw}"
        );
        assert!(raw.contains("fp=firefox"));
        let vm = by_name("香港 VMess");
        let parsed = parse_node_uri(vm.raw_uri.as_deref().unwrap()).unwrap();
        assert_eq!(parsed.protocol, "vmess");
        assert!(by_name("韩国 HY2")
            .raw_uri
            .as_deref()
            .unwrap()
            .contains("obfs-password=obfs-pw"));
        assert_eq!(by_name("台湾 SOCKS").protocol, "socks5");
    }

    #[test]
    fn empty_subscription_diagnosis() {
        let msg = describe_empty_subscription("<!DOCTYPE html><html><body>login</body></html>");
        assert!(msg.contains("HTML"), "{msg}");
        let msg = describe_empty_subscription("proxies: []\n");
        assert!(msg.contains("Clash YAML"), "{msg}");
        let msg = describe_empty_subscription("");
        assert!(msg.contains("空内容"), "{msg}");
        assert!(parse_subscription_content("proxies: []\n").is_empty());
    }

    #[test]
    fn base64_subscription_body() {
        let inner = "trojan://pw@a.example.com:443#A\nss://".to_string()
            + &STANDARD.encode("aes-128-gcm:pw")
            + "@b.example.com:8388#B\n";
        let encoded = STANDARD.encode(inner);
        let nodes = parse_subscription_content(&encoded);
        assert_eq!(nodes.len(), 2);
    }
}
