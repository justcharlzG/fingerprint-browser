//! Local no-auth proxy listener (HTTP CONNECT + SOCKS5 inbound) forwarding
//! to an upstream socks5/http proxy with optional credentials.
//! Fail-closed: any upstream error drops the connection; never direct.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::io;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[derive(Debug, Clone)]
pub enum Upstream {
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
    },
    Http {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
    },
}

pub struct BridgeHandle {
    pub port: u16,
    task: JoinHandle<()>,
}

impl BridgeHandle {
    pub fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for BridgeHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn start_bridge(upstream: Upstream) -> Result<BridgeHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let task = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let up = upstream.clone();
                    tokio::spawn(async move {
                        let _ = handle_conn(stream, up).await;
                    });
                }
                Err(_) => break,
            }
        }
    });
    Ok(BridgeHandle { port, task })
}

async fn handle_conn(mut client: TcpStream, upstream: Upstream) -> io::Result<()> {
    let mut peek = [0u8; 1];
    let n = client.peek(&mut peek).await?;
    if n == 0 {
        return Ok(());
    }
    if peek[0] == 0x05 {
        handle_socks5_inbound(&mut client, &upstream).await
    } else {
        handle_http_inbound(&mut client, &upstream).await
    }
}

async fn relay(a: &mut TcpStream, b: &mut TcpStream) -> io::Result<()> {
    tokio::io::copy_bidirectional(a, b).await?;
    Ok(())
}

/// Connect to target through the upstream proxy; returns a stream already
/// tunnelled to target (for HTTP upstream this issues CONNECT).
async fn connect_via_upstream(
    upstream: &Upstream,
    target_host: &str,
    target_port: u16,
) -> io::Result<TcpStream> {
    match upstream {
        Upstream::Socks5 {
            host,
            port,
            username,
            password,
        } => {
            let mut s = TcpStream::connect((host.as_str(), *port)).await?;
            socks5_handshake(&mut s, username.as_deref(), password.as_deref()).await?;
            socks5_connect(&mut s, target_host, target_port).await?;
            Ok(s)
        }
        Upstream::Http {
            host,
            port,
            username,
            password,
        } => {
            let mut s = TcpStream::connect((host.as_str(), *port)).await?;
            let authority = format!("{target_host}:{target_port}");
            let mut req = format!(
                "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: keep-alive\r\n"
            );
            if let Some(u) = username {
                let cred = format!("{}:{}", u, password.as_deref().unwrap_or(""));
                req.push_str(&format!(
                    "Proxy-Authorization: Basic {}\r\n",
                    STANDARD.encode(cred)
                ));
            }
            req.push_str("\r\n");
            s.write_all(req.as_bytes()).await?;
            let head = read_http_head(&mut s).await?;
            let status = head.lines().next().unwrap_or("");
            if !status.contains(" 200") {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionRefused,
                    format!("upstream CONNECT failed: {status}"),
                ));
            }
            Ok(s)
        }
    }
}

async fn socks5_handshake(
    s: &mut TcpStream,
    username: Option<&str>,
    password: Option<&str>,
) -> io::Result<()> {
    if username.is_some() {
        s.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        s.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut resp = [0u8; 2];
    s.read_exact(&mut resp).await?;
    if resp[0] != 0x05 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad socks5 version",
        ));
    }
    match resp[1] {
        0x00 => Ok(()),
        0x02 => {
            let u = username.unwrap_or("");
            let p = password.unwrap_or("");
            let mut buf = vec![0x01, u.len() as u8];
            buf.extend_from_slice(u.as_bytes());
            buf.push(p.len() as u8);
            buf.extend_from_slice(p.as_bytes());
            s.write_all(&buf).await?;
            let mut r = [0u8; 2];
            s.read_exact(&mut r).await?;
            if r[1] != 0x00 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "socks5 auth failed",
                ));
            }
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "socks5 no acceptable auth",
        )),
    }
}

async fn socks5_connect(s: &mut TcpStream, host: &str, port: u16) -> io::Result<()> {
    let mut buf = vec![0x05, 0x01, 0x00];
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        buf.push(0x01);
        buf.extend_from_slice(&ip.octets());
    } else if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        buf.push(0x04);
        buf.extend_from_slice(&ip.octets());
    } else {
        buf.push(0x03);
        buf.push(host.len() as u8);
        buf.extend_from_slice(host.as_bytes());
    }
    buf.extend_from_slice(&port.to_be_bytes());
    s.write_all(&buf).await?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await?;
    if head[1] != 0x00 {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            format!("socks5 connect rejected: {}", head[1]),
        ));
    }
    // Skip bound address.
    match head[3] {
        0x01 => {
            let mut b = [0u8; 6];
            s.read_exact(&mut b).await?;
        }
        0x03 => {
            let mut l = [0u8; 1];
            s.read_exact(&mut l).await?;
            let mut b = vec![0u8; l[0] as usize + 2];
            s.read_exact(&mut b).await?;
        }
        0x04 => {
            let mut b = [0u8; 18];
            s.read_exact(&mut b).await?;
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "bad socks5 atyp",
            ))
        }
    }
    Ok(())
}

async fn handle_socks5_inbound(client: &mut TcpStream, upstream: &Upstream) -> io::Result<()> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    client.write_all(&[0x05, 0x00]).await?; // no-auth

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[1] != 0x01 {
        // Only CONNECT supported.
        client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await?;
        return Ok(());
    }
    let host = match req[3] {
        0x01 => {
            let mut b = [0u8; 4];
            client.read_exact(&mut b).await?;
            std::net::Ipv4Addr::from(b).to_string()
        }
        0x03 => {
            let mut l = [0u8; 1];
            client.read_exact(&mut l).await?;
            let mut b = vec![0u8; l[0] as usize];
            client.read_exact(&mut b).await?;
            String::from_utf8_lossy(&b).to_string()
        }
        0x04 => {
            let mut b = [0u8; 16];
            client.read_exact(&mut b).await?;
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => return Ok(()),
    };
    let mut pb = [0u8; 2];
    client.read_exact(&mut pb).await?;
    let port = u16::from_be_bytes(pb);

    match connect_via_upstream(upstream, &host, port).await {
        Ok(mut remote) => {
            client
                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            relay(client, &mut remote).await
        }
        Err(_) => {
            let _ = client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            Ok(())
        }
    }
}

async fn read_http_head(s: &mut TcpStream) -> io::Result<String> {
    let mut buf = Vec::with_capacity(4096);
    let mut byte = [0u8; 1];
    while buf.len() < 65536 {
        let n = s.read(&mut byte).await?;
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

async fn handle_http_inbound(client: &mut TcpStream, upstream: &Upstream) -> io::Result<()> {
    let head = read_http_head(client).await?;
    let first = head.lines().next().unwrap_or("").to_string();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = split_host_port(&target, 443);
        match connect_via_upstream(upstream, &host, port).await {
            Ok(mut remote) => {
                client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await?;
                relay(client, &mut remote).await
            }
            Err(_) => {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                Ok(())
            }
        }
    } else {
        // Absolute-form plain HTTP request.
        let url = url::Url::parse(&target)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad request target"))?;
        let host = url.host_str().unwrap_or("").to_string();
        let port = url.port_or_known_default().unwrap_or(80);
        let mut remote = match connect_via_upstream(upstream, &host, port).await {
            Ok(r) => r,
            Err(_) => {
                let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                return Ok(());
            }
        };
        // Rewrite to origin-form, strip proxy headers.
        let path = if url.path().is_empty() {
            "/"
        } else {
            url.path()
        };
        let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        let mut out = format!("{method} {path}{query} HTTP/1.1\r\n");
        for line in head.lines().skip(1) {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("proxy-connection:") || lower.starts_with("proxy-authorization:") {
                continue;
            }
            if !line.is_empty() {
                out.push_str(line);
                out.push_str("\r\n");
            }
        }
        out.push_str("\r\n");
        remote.write_all(out.as_bytes()).await?;
        relay(client, &mut remote).await
    }
}

pub fn split_host_port(s: &str, default_port: u16) -> (String, u16) {
    if let Some(rest) = s.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let host = &rest[..end];
            let port = rest[end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .unwrap_or(default_port);
            return (host.to_string(), port);
        }
    }
    match s.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(default_port)),
        None => (s.to_string(), default_port),
    }
}
