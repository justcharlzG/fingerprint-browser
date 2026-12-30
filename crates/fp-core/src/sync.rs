//! Multi-window synchronization v1 (DESIGN §8): master window events are
//! captured by an injected script and replayed to follower windows with
//! trusted CDP Input events. Element-anchor alignment is preferred over
//! raw coordinates.
//!
//! Capture is dual-channel: the script POSTs each event to a loopback HTTP
//! receiver (primary) and also calls the CDP Runtime binding (fallback).
//! The fingerprint kernel's anti-detection patches can swallow Runtime
//! domain events, so the binding alone silently captures nothing; the
//! HTTP channel does not depend on CDP. Events carry a per-document id +
//! sequence number and are deduplicated on arrival.

use crate::fingerprint::WindowPlacement;
use crate::launcher::LaunchOpts;
use crate::models::SyncStatus;
use crate::AppCore;
use futures_util::{SinkExt, StreamExt};
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

const CAPTURE_SCRIPT_TEMPLATE: &str = r#"
(() => {
  // Endpoint lives on window so re-injection after a sync restart (new
  // port) updates it even though the listeners are already installed.
  window.__fpSyncEndpoint = 'http://127.0.0.1:__FP_PORT__/event';
  if (window.__fpSyncInstalled) return;
  window.__fpSyncInstalled = true;
  const docId = Math.random().toString(36).slice(2) + Date.now().toString(36);
  let seq = 0;
  const send = (e) => {
    const payload = JSON.stringify({ ...e, doc: docId, seq: ++seq, ts: Date.now() });
    try {
      fetch(window.__fpSyncEndpoint, {
        method: 'POST', body: payload, keepalive: true,
        headers: { 'Content-Type': 'text/plain' },
      }).catch(() => {});
    } catch (_) {}
    try { window.__fpSync && window.__fpSync(payload); } catch (_) {}
  };
  const selectorOf = (el) => {
    if (!el || el.nodeType !== 1) return null;
    if (el.id) return '#' + CSS.escape(el.id);
    const parts = [];
    let node = el;
    while (node && node.nodeType === 1 && node !== document.body && parts.length < 6) {
      let part = node.tagName.toLowerCase();
      const parent = node.parentElement;
      if (parent) {
        const sibs = Array.from(parent.children).filter(c => c.tagName === node.tagName);
        if (sibs.length > 1) part += ':nth-of-type(' + (sibs.indexOf(node) + 1) + ')';
      }
      parts.unshift(part);
      node = parent;
    }
    return parts.join(' > ');
  };
  const anchorOf = (e) => {
    const el = e.target;
    let relX = 0.5, relY = 0.5;
    if (el && el.getBoundingClientRect) {
      const r = el.getBoundingClientRect();
      if (r.width > 0) relX = (e.clientX - r.left) / r.width;
      if (r.height > 0) relY = (e.clientY - r.top) / r.height;
    }
    return { selector: selectorOf(el), relX, relY };
  };
  const base = (e) => ({ x: e.clientX, y: e.clientY, vw: innerWidth, vh: innerHeight });
  for (const t of ['mousedown', 'mouseup']) {
    addEventListener(t, (e) => send({ type: t, button: e.button, ...base(e), ...anchorOf(e) }), true);
  }
  let wheelAt = 0;
  addEventListener('wheel', (e) => {
    const now = Date.now();
    if (now - wheelAt < 50) return;
    wheelAt = now;
    send({ type: 'wheel', deltaX: e.deltaX, deltaY: e.deltaY, ...base(e) });
  }, { capture: true, passive: true });
  let scrollAt = 0;
  addEventListener('scroll', () => {
    const now = Date.now();
    if (now - scrollAt < 100) return;
    scrollAt = now;
    send({ type: 'scroll', scrollX: scrollX, scrollY: scrollY,
           docW: document.documentElement.scrollWidth,
           docH: document.documentElement.scrollHeight });
  }, { capture: true, passive: true });
  addEventListener('input', (e) => {
    const el = e.target;
    const value = ('value' in el) ? el.value : el.innerText;
    send({ type: 'input', value: String(value ?? ''), selector: selectorOf(el) });
  }, true);
  addEventListener('keydown', (e) => {
    if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) return;
    send({ type: 'keydown', key: e.key, code: e.code,
           modifiers: (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0) });
  }, true);
})();
"#;

fn capture_script(http_port: u16) -> String {
    CAPTURE_SCRIPT_TEMPLATE.replace("__FP_PORT__", &http_port.to_string())
}

/// Deduplicates events arriving over both capture channels. Keyed by
/// per-document id + sequence so a fresh page (seq restarting at 1) is
/// not mistaken for duplicates of the previous page.
#[derive(Default)]
struct EventDeduper {
    seen: HashSet<String>,
}

impl EventDeduper {
    /// Returns true if the event is new and should be dispatched.
    /// Events without doc/seq (e.g. navigation) always pass.
    fn accept(&mut self, event: &Value) -> bool {
        let (Some(doc), Some(seq)) = (
            event.get("doc").and_then(|v| v.as_str()),
            event.get("seq").and_then(|v| v.as_u64()),
        ) else {
            return true;
        };
        if self.seen.len() > 8192 {
            // Duplicates arrive near-simultaneously on both channels;
            // dropping old keys cannot resurrect a real duplicate.
            self.seen.clear();
        }
        self.seen.insert(format!("{doc}:{seq}"))
    }
}

const MAX_EVENT_BODY: usize = 64 * 1024;

/// Parse an HTTP request head. Returns (method, path, content_length,
/// header_len) or None if incomplete/invalid.
fn parse_http_head(buf: &[u8]) -> Option<(String, String, usize, usize)> {
    let text = std::str::from_utf8(buf).ok()?;
    let head_end = text.find("\r\n\r\n")? + 4;
    let mut lines = text[..head_end].lines();
    let mut parts = lines.next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok()?;
            }
        }
    }
    Some((method, path, content_length, head_end))
}

const CORS_HEADERS: &str = "Access-Control-Allow-Origin: *\r\n\
    Access-Control-Allow-Methods: POST, OPTIONS\r\n\
    Access-Control-Allow-Headers: Content-Type\r\n\
    Access-Control-Allow-Private-Network: true\r\n";

async fn handle_event_conn(
    mut stream: tokio::net::TcpStream,
    tx: mpsc::Sender<Value>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head = loop {
        if let Some(h) = parse_http_head(&buf) {
            break h;
        }
        if buf.len() > 16 * 1024 {
            return;
        }
        match tokio::time::timeout(
            std::time::Duration::from_secs(5),
            stream.read(&mut chunk),
        )
        .await
        {
            Ok(Ok(0)) | Err(_) => return,
            Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
            Ok(Err(_)) => return,
        }
    };
    let (method, path, content_length, head_len) = head;
    let respond = |status: &str| {
        format!(
            "HTTP/1.1 {status}\r\n{CORS_HEADERS}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        )
    };
    if method == "OPTIONS" {
        let _ = stream.write_all(respond("204 No Content").as_bytes()).await;
        return;
    }
    if method != "POST" || path != "/event" || content_length > MAX_EVENT_BODY {
        let _ = stream.write_all(respond("404 Not Found").as_bytes()).await;
        return;
    }
    while buf.len() < head_len + content_length {
        match tokio::time::timeout(
            std::time::Duration::from_secs(5),
            stream.read(&mut chunk),
        )
        .await
        {
            Ok(Ok(0)) | Err(_) => return,
            Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
            Ok(Err(_)) => return,
        }
    }
    let body = &buf[head_len..head_len + content_length];
    if let Ok(event) = serde_json::from_slice::<Value>(body) {
        let _ = tx.try_send(event);
    }
    let _ = stream.write_all(respond("200 OK").as_bytes()).await;
}

/// Loopback-only HTTP receiver for captured master events. Returns the
/// bound port; the accept loop runs as a task the session aborts on stop.
async fn start_event_server(
    tx: mpsc::Sender<Value>,
    tasks: &mut Vec<JoinHandle<()>>,
) -> Result<u16, String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("事件接收端启动失败: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    tasks.push(tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let tx = tx.clone();
                    tokio::spawn(handle_event_conn(stream, tx));
                }
                Err(_) => break,
            }
        }
    }));
    Ok(port)
}

pub struct CdpClient {
    next_id: AtomicU64,
    writer: tokio::sync::Mutex<
        futures_util::stream::SplitSink<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
            Message,
        >,
    >,
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    events: broadcast::Sender<(String, Value)>,
}

impl CdpClient {
    async fn connect(port: u16) -> Result<Arc<CdpClient>, String> {
        // Poll /json/list until a page target appears.
        let http = reqwest::Client::new();
        let mut ws_url: Option<String> = None;
        for _ in 0..100 {
            if let Ok(resp) = http
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .send()
                .await
            {
                if let Ok(targets) = resp.json::<Value>().await {
                    if let Some(arr) = targets.as_array() {
                        for t in arr {
                            if t.get("type").and_then(|v| v.as_str()) == Some("page") {
                                ws_url = t
                                    .get("webSocketDebuggerUrl")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                if ws_url.is_some() {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if ws_url.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let ws_url = ws_url.ok_or_else(|| format!("无法连接调试端口 {port}（浏览器未就绪）"))?;
        let (ws, _) = tokio_tungstenite::connect_async(&ws_url)
            .await
            .map_err(|e| format!("CDP WebSocket 连接失败: {e}"))?;
        let (writer, mut reader) = ws.split();
        let (events, _) = broadcast::channel(256);
        let client = Arc::new(CdpClient {
            next_id: AtomicU64::new(1),
            writer: tokio::sync::Mutex::new(writer),
            pending: Mutex::new(HashMap::new()),
            events,
        });
        let weak = Arc::downgrade(&client);
        tokio::spawn(async move {
            while let Some(msg) = reader.next().await {
                let Ok(Message::Text(text)) = msg else {
                    continue;
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let Some(client) = weak.upgrade() else { break };
                if let Some(id) = v.get("id").and_then(|i| i.as_u64()) {
                    if let Some(tx) = client.pending.lock().unwrap().remove(&id) {
                        let _ = tx.send(v);
                    }
                } else if let Some(method) = v.get("method").and_then(|m| m.as_str()) {
                    let params = v.get("params").cloned().unwrap_or(Value::Null);
                    let _ = client.events.send((method.to_string(), params));
                }
            }
        });
        Ok(client)
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let payload = json!({ "id": id, "method": method, "params": params }).to_string();
        {
            let mut w = self.writer.lock().await;
            w.send(Message::Text(payload.into()))
                .await
                .map_err(|e| format!("CDP 发送失败: {e}"))?;
        }
        let resp = tokio::time::timeout(std::time::Duration::from_secs(10), rx)
            .await
            .map_err(|_| "CDP 调用超时".to_string())?
            .map_err(|_| "CDP 连接已关闭".to_string())?;
        if let Some(err) = resp.get("error") {
            return Err(format!("CDP {method} 错误: {err}"));
        }
        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn evaluate(&self, expr: &str) -> Result<Value, String> {
        let r = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }),
            )
            .await?;
        Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    async fn current_url(&self) -> Option<String> {
        self.evaluate("location.href")
            .await
            .ok()?
            .as_str()
            .map(|s| s.to_string())
    }
}

pub struct SyncSession {
    master_id: String,
    follower_ids: Vec<String>,
    paused: Arc<Mutex<HashSet<String>>>,
    diverged: Arc<Mutex<Vec<String>>>,
    events_received: Arc<AtomicU64>,
    clients: HashMap<String, Arc<CdpClient>>,
    tasks: Vec<JoinHandle<()>>,
}

impl SyncSession {
    fn status(&self) -> SyncStatus {
        SyncStatus {
            active: true,
            master_id: Some(self.master_id.clone()),
            follower_ids: self.follower_ids.clone(),
            paused_ids: self.paused.lock().unwrap().iter().cloned().collect(),
            diverged_ids: self.diverged.lock().unwrap().clone(),
            events_received: self.events_received.load(Ordering::SeqCst),
        }
    }
}

fn origin_path(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => format!(
            "{}://{}{}",
            u.scheme(),
            u.host_str().unwrap_or(""),
            u.path()
        ),
        Err(_) => url.to_string(),
    }
}

fn jitter(base_ms: u64) -> std::time::Duration {
    if base_ms == 0 {
        return std::time::Duration::ZERO;
    }
    let extra = rand::thread_rng().gen_range(0..=(base_ms / 2).max(1));
    std::time::Duration::from_millis(base_ms + extra)
}

async fn replay_to_follower(
    client: &CdpClient,
    event: &Value,
    click_delay_ms: u64,
    typing_delay_ms: u64,
) {
    let kind = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "mousedown" | "mouseup" | "wheel" => {
            tokio::time::sleep(jitter(click_delay_ms)).await;
            let (x, y) = resolve_point(client, event).await;
            let button = match event.get("button").and_then(|v| v.as_i64()).unwrap_or(0) {
                1 => "middle",
                2 => "right",
                _ => "left",
            };
            let params = if kind == "wheel" {
                json!({
                    "type": "mouseWheel", "x": x, "y": y,
                    "deltaX": event.get("deltaX").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    "deltaY": event.get("deltaY").and_then(|v| v.as_f64()).unwrap_or(0.0),
                })
            } else {
                json!({
                    "type": if kind == "mousedown" { "mousePressed" } else { "mouseReleased" },
                    "x": x, "y": y, "button": button, "clickCount": 1,
                })
            };
            let _ = client.call("Input.dispatchMouseEvent", params).await;
        }
        "scroll" => {
            let sx = event.get("scrollX").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let sy = event.get("scrollY").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let dw = event
                .get("docW")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0)
                .max(1.0);
            let dh = event
                .get("docH")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0)
                .max(1.0);
            let expr = format!(
                "window.scrollTo({} * document.documentElement.scrollWidth, {} * document.documentElement.scrollHeight)",
                sx / dw,
                sy / dh
            );
            let _ = client.evaluate(&expr).await;
        }
        "input" => {
            tokio::time::sleep(jitter(typing_delay_ms)).await;
            let value = event.get("value").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(selector) = event.get("selector").and_then(|v| v.as_str()) {
                let sel = serde_json::to_string(selector).unwrap();
                let expr = format!(
                    "(() => {{ const el = document.querySelector({sel}); if (!el) return false; \
                     el.focus(); if (el.select) el.select(); \
                     else {{ const s = getSelection(); s.selectAllChildren(el); }} return true; }})()"
                );
                let _ = client.evaluate(&expr).await;
            }
            let _ = client
                .call("Input.insertText", json!({ "text": value }))
                .await;
        }
        "keydown" => {
            let key = event.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let code = event.get("code").and_then(|v| v.as_str()).unwrap_or("");
            let modifiers = event.get("modifiers").and_then(|v| v.as_i64()).unwrap_or(0);
            for t in ["keyDown", "keyUp"] {
                let _ = client
                    .call(
                        "Input.dispatchKeyEvent",
                        json!({ "type": t, "key": key, "code": code, "modifiers": modifiers }),
                    )
                    .await;
            }
        }
        "navigate" => {
            if let Some(url) = event.get("url").and_then(|v| v.as_str()) {
                // Give click-replay a chance to land on the same page first.
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                let current = client.current_url().await.unwrap_or_default();
                if origin_path(&current) != origin_path(url) {
                    let _ = client.call("Page.navigate", json!({ "url": url })).await;
                }
            }
        }
        _ => {}
    }
}

/// Element-anchor first, viewport-scaled coordinates as fallback.
async fn resolve_point(client: &CdpClient, event: &Value) -> (f64, f64) {
    if let Some(selector) = event.get("selector").and_then(|v| v.as_str()) {
        let sel = serde_json::to_string(selector).unwrap();
        let rel_x = event.get("relX").and_then(|v| v.as_f64()).unwrap_or(0.5);
        let rel_y = event.get("relY").and_then(|v| v.as_f64()).unwrap_or(0.5);
        let expr = format!(
            "(() => {{ const el = document.querySelector({sel}); if (!el) return null; \
             el.scrollIntoView({{block:'center', inline:'center'}}); \
             const r = el.getBoundingClientRect(); \
             return [r.left + {rel_x} * r.width, r.top + {rel_y} * r.height]; }})()"
        );
        if let Ok(v) = client.evaluate(&expr).await {
            if let Some(arr) = v.as_array() {
                if arr.len() == 2 {
                    return (
                        arr[0].as_f64().unwrap_or(0.0),
                        arr[1].as_f64().unwrap_or(0.0),
                    );
                }
            }
        }
    }
    let x = event.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let y = event.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let vw = event
        .get("vw")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .max(1.0);
    let vh = event
        .get("vh")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .max(1.0);
    if let Ok(v) = client.evaluate("[innerWidth, innerHeight]").await {
        if let Some(arr) = v.as_array() {
            if arr.len() == 2 {
                let fw = arr[0].as_f64().unwrap_or(vw);
                let fh = arr[1].as_f64().unwrap_or(vh);
                return (x * fw / vw, y * fh / vh);
            }
        }
    }
    (x, y)
}

impl AppCore {
    pub fn sync_status(&self) -> SyncStatus {
        match &*self.sync_session.lock().unwrap() {
            Some(s) => s.status(),
            None => SyncStatus::default(),
        }
    }

    pub fn sync_start(
        &self,
        master_id: String,
        follower_ids: Vec<String>,
        window_width: u32,
        window_height: u32,
        click_delay_ms: u64,
        typing_delay_ms: u64,
    ) -> Result<SyncStatus, String> {
        if follower_ids.is_empty() {
            return Err("至少选择一个从窗口".to_string());
        }
        self.sync_stop();
        let all: Vec<String> = std::iter::once(master_id.clone())
            .chain(follower_ids.iter().cloned())
            .collect();
        // Restart each environment with a debugging port + uniform tiled size.
        let cols = (all.len() as f64).sqrt().ceil() as u32;
        let mut ports: HashMap<String, u16> = HashMap::new();
        for (i, env_id) in all.iter().enumerate() {
            if self.is_running(env_id) {
                self.stop_environment(env_id)?;
            }
            let port = crate::singbox::pick_free_port()?;
            let placement = WindowPlacement {
                width: window_width,
                height: window_height,
                x: (i as u32 % cols) as i32 * window_width as i32,
                y: (i as u32 / cols) as i32 * window_height as i32,
            };
            self.runtime.block_on(self.launch_with_opts(
                env_id,
                LaunchOpts {
                    debug_port: Some(port),
                    window: Some(placement),
                },
            ))?;
            ports.insert(env_id.clone(), port);
        }

        let session = self.runtime.block_on(async {
            let mut clients: HashMap<String, Arc<CdpClient>> = HashMap::new();
            for env_id in &all {
                let client = CdpClient::connect(ports[env_id]).await?;
                client.call("Page.enable", json!({})).await?;
                client.call("Runtime.enable", json!({})).await?;
                clients.insert(env_id.clone(), client);
            }
            let paused: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
            let diverged: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let events_received = Arc::new(AtomicU64::new(0));
            let mut tasks: Vec<JoinHandle<()>> = Vec::new();

            // Unified captured-event channel: HTTP receiver (primary) and
            // CDP binding (fallback) both feed the dispatcher below.
            let (event_tx, mut event_rx) = mpsc::channel::<Value>(1024);
            let http_port = start_event_server(event_tx.clone(), &mut tasks).await?;

            // Master capture injection.
            let master = clients[&master_id].clone();
            let _ = master
                .call("Runtime.addBinding", json!({ "name": "__fpSync" }))
                .await;
            let script = capture_script(http_port);
            master
                .call(
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({ "source": script }),
                )
                .await?;
            let _ = master.evaluate(&script).await;

            // Per-follower serialized replay workers.
            let mut senders: HashMap<String, mpsc::Sender<Value>> = HashMap::new();
            for fid in &follower_ids {
                let (tx, mut rx) = mpsc::channel::<Value>(512);
                senders.insert(fid.clone(), tx);
                let client = clients[fid].clone();
                let paused_c = paused.clone();
                let fid_c = fid.clone();
                tasks.push(tokio::spawn(async move {
                    while let Some(event) = rx.recv().await {
                        if paused_c.lock().unwrap().contains(&fid_c) {
                            continue;
                        }
                        replay_to_follower(&client, &event, click_delay_ms, typing_delay_ms).await;
                    }
                }));
            }

            // Dispatcher: dedupe dual-channel events, count captured
            // events, fan out to follower replay workers.
            let senders_c = senders.clone();
            let counter = events_received.clone();
            tasks.push(tokio::spawn(async move {
                let mut deduper = EventDeduper::default();
                while let Some(event) = event_rx.recv().await {
                    if !deduper.accept(&event) {
                        continue;
                    }
                    if event.get("seq").is_some() {
                        counter.fetch_add(1, Ordering::SeqCst);
                    }
                    for tx in senders_c.values() {
                        let _ = tx.try_send(event.clone());
                    }
                }
            }));

            // CDP-side pump: binding fallback + navigation events.
            let mut master_events = master.events.subscribe();
            let event_tx_c = event_tx.clone();
            tasks.push(tokio::spawn(async move {
                loop {
                    match master_events.recv().await {
                        Ok((method, params)) => {
                            let event: Option<Value> = match method.as_str() {
                                "Runtime.bindingCalled" => params
                                    .get("payload")
                                    .and_then(|p| p.as_str())
                                    .and_then(|s| serde_json::from_str(s).ok()),
                                "Page.frameNavigated" => {
                                    let frame = params.get("frame").cloned().unwrap_or(Value::Null);
                                    if frame.get("parentId").is_none() {
                                        frame
                                            .get("url")
                                            .and_then(|u| u.as_str())
                                            .filter(|u| {
                                                !u.starts_with("about:")
                                                    && !u.starts_with("chrome://")
                                            })
                                            .map(|u| json!({ "type": "navigate", "url": u }))
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            };
                            if let Some(event) = event {
                                let _ = event_tx_c.try_send(event);
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            }));

            // Divergence watcher.
            let clients_c = clients.clone();
            let master_c = master_id.clone();
            let followers_c = follower_ids.clone();
            let diverged_c = diverged.clone();
            tasks.push(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let Some(master_client) = clients_c.get(&master_c) else {
                        break;
                    };
                    let Some(master_url) = master_client.current_url().await else {
                        continue;
                    };
                    let mut div = Vec::new();
                    for fid in &followers_c {
                        if let Some(c) = clients_c.get(fid) {
                            if let Some(u) = c.current_url().await {
                                if origin_path(&u) != origin_path(&master_url) {
                                    div.push(fid.clone());
                                }
                            }
                        }
                    }
                    *diverged_c.lock().unwrap() = div;
                }
            }));

            Ok::<SyncSession, String>(SyncSession {
                master_id: master_id.clone(),
                follower_ids: follower_ids.clone(),
                paused,
                diverged,
                events_received,
                clients,
                tasks,
            })
        })?;

        let status = session.status();
        *self.sync_session.lock().unwrap() = Some(session);
        Ok(status)
    }

    pub fn sync_stop(&self) {
        if let Some(session) = self.sync_session.lock().unwrap().take() {
            for t in &session.tasks {
                t.abort();
            }
        }
    }

    pub fn sync_set_paused(&self, env_id: &str, paused: bool) -> Result<SyncStatus, String> {
        let guard = self.sync_session.lock().unwrap();
        let session = guard.as_ref().ok_or("同步未启动")?;
        let mut set = session.paused.lock().unwrap();
        if paused {
            set.insert(env_id.to_string());
        } else {
            set.remove(env_id);
        }
        drop(set);
        Ok(session.status())
    }

    fn sync_clients_in_order(&self) -> Result<Vec<Arc<CdpClient>>, String> {
        let guard = self.sync_session.lock().unwrap();
        let session = guard.as_ref().ok_or("同步未启动")?;
        let mut out = Vec::new();
        if let Some(c) = session.clients.get(&session.master_id) {
            out.push(c.clone());
        }
        for fid in &session.follower_ids {
            if let Some(c) = session.clients.get(fid) {
                out.push(c.clone());
            }
        }
        Ok(out)
    }

    pub fn sync_align(&self) -> Result<(), String> {
        let (master, followers) = {
            let guard = self.sync_session.lock().unwrap();
            let session = guard.as_ref().ok_or("同步未启动")?;
            let master = session.clients.get(&session.master_id).cloned();
            let followers: Vec<Arc<CdpClient>> = session
                .follower_ids
                .iter()
                .filter_map(|id| session.clients.get(id).cloned())
                .collect();
            (master, followers)
        };
        let master = master.ok_or("主窗口未连接")?;
        self.runtime.block_on(async {
            let url = master
                .current_url()
                .await
                .ok_or_else(|| "无法读取主窗口 URL".to_string())?;
            for f in &followers {
                let _ = f.call("Page.navigate", json!({ "url": url })).await;
            }
            Ok(())
        })
    }

    pub fn sync_open_url(&self, url: String) -> Result<(), String> {
        let clients = self.sync_clients_in_order()?;
        self.runtime.block_on(async {
            for c in &clients {
                let _ = c.call("Page.navigate", json!({ "url": url })).await;
            }
        });
        Ok(())
    }

    pub fn sync_designated_text(&self, lines: Vec<String>, random: bool) -> Result<(), String> {
        let lines: Vec<String> = lines.into_iter().filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            return Err("差异文本为空".to_string());
        }
        let clients = self.sync_clients_in_order()?;
        let mut assigned = lines.clone();
        if random {
            assigned.shuffle(&mut rand::thread_rng());
        }
        self.runtime.block_on(async {
            for (i, c) in clients.iter().enumerate() {
                let text = &assigned[i % assigned.len()];
                let _ = c.call("Input.insertText", json!({ "text": text })).await;
            }
        });
        Ok(())
    }

    pub fn sync_random_number(&self, min: i64, max: i64) -> Result<(), String> {
        if max < min {
            return Err("随机数范围无效".to_string());
        }
        let clients = self.sync_clients_in_order()?;
        self.runtime.block_on(async {
            for c in &clients {
                let n = rand::thread_rng().gen_range(min..=max);
                let _ = c
                    .call("Input.insertText", json!({ "text": n.to_string() }))
                    .await;
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduper_drops_dual_channel_duplicates() {
        let mut d = EventDeduper::default();
        let e = json!({ "type": "mousedown", "doc": "a", "seq": 1 });
        assert!(d.accept(&e));
        assert!(!d.accept(&e)); // same event via second channel
        assert!(d.accept(&json!({ "type": "mouseup", "doc": "a", "seq": 2 })));
        // New page: seq restarts but doc differs, must not be dropped.
        assert!(d.accept(&json!({ "type": "mousedown", "doc": "b", "seq": 1 })));
        // Navigation events carry no seq and always pass.
        assert!(d.accept(&json!({ "type": "navigate", "url": "https://x" })));
    }

    #[test]
    fn http_head_parsing() {
        let req = b"POST /event HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Type: text/plain\r\nContent-Length: 16\r\n\r\n{\"type\":\"wheel\"}";
        let (method, path, len, head_len) = parse_http_head(req).unwrap();
        assert_eq!(method, "POST");
        assert_eq!(path, "/event");
        assert_eq!(len, 16);
        assert_eq!(&req[head_len..head_len + len], b"{\"type\":\"wheel\"}");
        assert!(parse_http_head(b"POST /event HTTP/1.1\r\n").is_none());
        let (m, _, _, _) =
            parse_http_head(b"OPTIONS /event HTTP/1.1\r\nOrigin: https://x\r\n\r\n").unwrap();
        assert_eq!(m, "OPTIONS");
    }

    #[test]
    fn capture_script_embeds_port() {
        let s = capture_script(45678);
        assert!(s.contains("http://127.0.0.1:45678/event"));
        assert!(!s.contains("__FP_PORT__"));
    }
}
