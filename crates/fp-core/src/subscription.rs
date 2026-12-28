use crate::models::ParsedNode;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};

pub async fn fetch_subscription(url: &str) -> Result<Vec<ParsedNode>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let text = client
        .get(url)
        .header("User-Agent", "FingerprintBrowser/0.1")
        .send()
        .await
        .map_err(|e| format!("拉取订阅失败: {e}"))?
        .error_for_status()
        .map_err(|e| format!("拉取订阅失败: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_subscription_content(&text))
}

pub fn parse_subscription_content(text: &str) -> Vec<ParsedNode> {
    let trimmed = text.trim();
    let body = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        decode_base64(&compact)
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_else(|| trimmed.to_string())
    };
    body.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter_map(parse_node_uri)
        .collect()
}

pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut padded = s.trim().trim_end_matches('=').to_string();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    STANDARD
        .decode(&padded)
        .ok()
        .or_else(|| URL_SAFE_NO_PAD.decode(s.trim().trim_end_matches('=')).ok())
}

fn pct_decode(s: &str) -> String {
    percent_decode(s)
}

fn percent_decode(s: &str) -> String {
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
        "trojan" | "vless" | "hysteria2" | "hy2" => {
            let (main, name) = split_name(rest);
            let (user, pass, host, port) = parse_authority(&main)?;
            // trojan/hysteria2: userinfo is the password; vless: uuid.
            let (username, password) = if scheme == "vless" {
                (user, None)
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
