//! The sync protocol and its tiny HTTP client. Taishan talks to `taishan-sync`, a self-hosted server
//! that keeps one progress row per novel per account. The client is deliberately dependency-free
//! (std TCP) so the reader still builds anywhere a Rune window does.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const DEFAULT_SYNC_URL: &str = "http://127.0.0.1:8787";

/// The reading position one device has for one novel. `updated_at` is Unix milliseconds; the
/// newest update wins when two devices disagree.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProgressRow {
    pub novel_id: String,
    pub chapter: usize,
    /// Fraction of the chapter scrolled, 0.0..=1.0.
    pub offset: f32,
    pub updated_at: u64,
    #[serde(default)]
    pub device: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthRequest {
    pub username: String,
    pub password: String,
    pub device: String,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncRequest {
    pub device: String,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncReply {
    pub username: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
    #[serde(default)]
    pub synced_at: u64,
}

#[derive(Deserialize)]
struct ErrorReply {
    error: String,
}

/// One account's view of the sync server.
#[derive(Clone, Debug)]
pub struct Api {
    pub base: String,
    pub token: Option<String>,
}

impl Api {
    pub fn new(base: impl Into<String>, token: Option<String>) -> Self {
        Self {
            base: normalize_base(&base.into()),
            token,
        }
    }

    pub fn register(
        &self,
        username: &str,
        password: &str,
        device: &str,
        progress: Vec<ProgressRow>,
    ) -> Result<SyncReply, String> {
        self.auth("/api/register", username, password, device, progress)
    }

    pub fn login(
        &self,
        username: &str,
        password: &str,
        device: &str,
        progress: Vec<ProgressRow>,
    ) -> Result<SyncReply, String> {
        self.auth("/api/login", username, password, device, progress)
    }

    fn auth(
        &self,
        path: &str,
        username: &str,
        password: &str,
        device: &str,
        progress: Vec<ProgressRow>,
    ) -> Result<SyncReply, String> {
        let body = AuthRequest {
            username: username.trim().to_string(),
            password: password.to_string(),
            device: device.to_string(),
            progress,
        };
        self.post(path, &body, None)
    }

    pub fn sync(&self, device: &str, progress: Vec<ProgressRow>) -> Result<SyncReply, String> {
        let token = self.token.as_deref().ok_or("Not signed in")?;
        let body = SyncRequest {
            device: device.to_string(),
            progress,
        };
        self.post("/api/sync", &body, Some(token))
    }

    fn post<B: Serialize, R: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> Result<R, String> {
        let payload =
            serde_json::to_vec(body).map_err(|e| format!("Could not encode the request: {e}"))?;
        let (status, bytes) = http_post(&self.base, path, &payload, token)?;
        if !(200..300).contains(&status) {
            let message = serde_json::from_slice::<ErrorReply>(&bytes)
                .map(|e| e.error)
                .unwrap_or_else(|_| format!("The sync server answered {status}"));
            return Err(message);
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("The sync server sent an unreadable answer: {e}"))
    }
}

pub fn normalize_base(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        DEFAULT_SYNC_URL.to_string()
    } else if base.starts_with("http://") || base.starts_with("https://") {
        base.to_string()
    } else {
        format!("http://{base}")
    }
}

fn split_base(base: &str) -> Result<(String, u16, String), String> {
    let rest = base
        .strip_prefix("http://")
        .ok_or("Taishan syncs over plain HTTP; use an http:// address")?;
    let (authority, prefix) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err("The sync server address has no host".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && !p.contains(']') => (
            h.to_string(),
            p.parse::<u16>()
                .map_err(|_| "The sync server port is not a number")?,
        ),
        _ => (authority.to_string(), 80),
    };
    Ok((host, port, prefix.to_string()))
}

/// A blocking POST. Runs on a `Latest` worker, never the UI thread.
fn http_post(
    base: &str,
    path: &str,
    body: &[u8],
    token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let (host, port, prefix) = split_base(base)?;
    let addr = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Could not resolve {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("Could not resolve {host}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4))
        .map_err(|e| format!("Could not reach {host}:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));

    let mut head = format!(
        "POST {prefix}{path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(token) = token {
        head.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .map_err(|e| format!("Could not send the request: {e}"))?;
    stream
        .write_all(body)
        .map_err(|e| format!("Could not send the request: {e}"))?;

    let mut response = Vec::with_capacity(1024);
    stream
        .read_to_end(&mut response)
        .map_err(|e| format!("Could not read the answer: {e}"))?;
    parse_response(&response)
}

fn parse_response(response: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("The sync server sent no complete HTTP answer")?;
    let head = std::str::from_utf8(&response[..split])
        .map_err(|_| "The sync server sent invalid headers")?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("The sync server sent no status")?;
    let mut body = response[split + 4..].to_vec();
    let mut length = None;
    let mut chunked = false;
    for line in head.lines().skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim();
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse::<usize>().ok();
            } else if name.eq_ignore_ascii_case("transfer-encoding")
                && value.eq_ignore_ascii_case("chunked")
            {
                chunked = true;
            }
        }
    }
    if chunked {
        body = decode_chunked(&body)?;
    } else if let Some(length) = length {
        if body.len() >= length {
            body.truncate(length);
        }
    }
    Ok((status, body))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Truncated chunked answer")?;
        let size = std::str::from_utf8(&body[..line_end])
            .map_err(|_| "Invalid chunk size")?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| "Invalid chunk size")?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if body.len() < size + 2 {
            return Err("Truncated chunked answer".into());
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_server_addresses() {
        assert_eq!(normalize_base(" 127.0.0.1:8787/ "), "http://127.0.0.1:8787");
        assert_eq!(
            normalize_base("https://example.com/"),
            "https://example.com"
        );
        assert_eq!(
            split_base("http://localhost:9000/api").unwrap(),
            ("localhost".into(), 9000, "/api".into())
        );
    }

    #[test]
    fn parses_content_length_and_chunked_answers() {
        let (status, body) =
            parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap();
        assert_eq!((status, body.as_slice()), (200, b"{}".as_slice()));
        let (status, body) = parse_response(
            b"HTTP/1.1 401 Unauthorized\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!((status, body), (401, b"{}".to_vec()));
    }
}
