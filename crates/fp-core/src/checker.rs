use std::time::Instant;

pub struct CheckResult {
    pub exit_ip: Option<String>,
    pub country: Option<String>,
    pub latency_ms: i64,
}

/// Query exit IP / country through a local proxy port.
/// `proxy_scheme`: "http" (bridge) or "socks5" (sing-box).
pub async fn check_exit(
    proxy_scheme: &str,
    proxy_port: u16,
    check_url: &str,
) -> Result<CheckResult, String> {
    let proxy_url = format!("{proxy_scheme}://127.0.0.1:{proxy_port}");
    let proxy = reqwest::Proxy::all(&proxy_url).map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    let resp = client
        .get(check_url)
        .send()
        .await
        .map_err(|e| format!("出口校验请求失败: {e}"))?;
    let latency_ms = start.elapsed().as_millis() as i64;
    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("出口校验响应不是 JSON: {e}"))?;
    let exit_ip = v
        .get("ip")
        .or_else(|| v.get("query"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let country = v
        .get("countryCode")
        .or_else(|| v.get("country_code"))
        .or_else(|| v.get("country"))
        .and_then(|x| x.as_str())
        .map(|s| {
            // ip-api returns countryCode already; if a full name came back
            // keep it only when it looks like a code.
            if s.len() == 2 {
                s.to_ascii_uppercase()
            } else {
                s.to_string()
            }
        });
    Ok(CheckResult {
        exit_ip,
        country,
        latency_ms,
    })
}
