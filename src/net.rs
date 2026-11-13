//! The sync protocol and its HTTP client. Taishan talks to `taishan-sync`, a self-hosted server
//! that keeps one progress row per novel per account. `ureq` handles both local HTTP servers and
//! HTTPS deployments such as Cloudflare Workers.

use std::io::Read;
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

/// A blocking POST. Runs on a `Latest` worker, never the UI thread.
fn http_post(
    base: &str,
    path: &str,
    body: &[u8],
    token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let url = format!("{base}{path}");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent("Taishan/0.1")
        .build();
    let mut request = agent.post(&url).set("Content-Type", "application/json");
    if let Some(token) = token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let response = match request.send_bytes(body) {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            let mut bytes = Vec::new();
            response
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|e| format!("Could not read the answer: {e}"))?;
            return Ok((status, bytes));
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(format!("Could not reach {url}: {error}"));
        }
    };
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read the answer: {e}"))?;
    Ok((status, bytes))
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
            normalize_base("https://taishan-sync.example.workers.dev"),
            "https://taishan-sync.example.workers.dev"
        );
    }
}
