//! The sync protocol and its HTTP client. Taishan talks to `taishan-sync`, a self-hosted server
//! that keeps one progress row and one shelf row per novel per account. `ureq` handles both local
//! HTTP servers and HTTPS deployments such as Cloudflare Workers.

#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};

use crate::reading::{MAX_CHAPTER, Place};
#[cfg(not(target_arch = "wasm32"))]
use crate::store::{hex, unhex};

pub const DEFAULT_SYNC_URL: &str = "https://taishan-sync.barei.cc";

pub fn default_sync_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web_config::sync_url().unwrap_or_else(|| DEFAULT_SYNC_URL.to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("TAISHAN_SYNC_URL").unwrap_or_else(|_| DEFAULT_SYNC_URL.to_string())
    }
}

pub const KDF_ID: &str = "argon2id-v1";
#[cfg(not(target_arch = "wasm32"))]
const KDF_MEMORY_KIB: u32 = 64 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const KDF_ITERATIONS: u32 = 3;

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

impl ProgressRow {
    pub fn of(novel_id: &str, device: &str, place: Place) -> Self {
        Self {
            novel_id: novel_id.to_string(),
            chapter: place.chapter(),
            offset: place.offset(),
            updated_at: place.stamp(),
            device: device.to_string(),
        }
    }

    /// Validate and convert a wire row. Invalid rows are ignored by the merge, never clamped into
    /// a misleading place.
    pub fn place(&self) -> Option<Place> {
        if self.novel_id.is_empty() || self.chapter > MAX_CHAPTER || !self.offset.is_finite() {
            return None;
        }
        Some(Place::new(self.chapter, self.offset, self.updated_at))
    }
}

/// One shelf entry. Metadata and membership carry separate timestamps so a device that removes a
/// story does not also roll back a newer title or cover from another device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryRow {
    pub key: String,
    pub plugin_id: String,
    pub path: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub chapter_count: usize,
    #[serde(default)]
    pub added_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub in_library: bool,
    /// Timestamp of the last add or remove. Zero means the row predates shelf sync.
    #[serde(default)]
    pub library_updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthRequest {
    pub username: String,
    pub verifier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salt: Option<String>,
    pub device: String,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
    #[serde(default)]
    pub library: Vec<LibraryRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SaltRequest {
    pub username: String,
}

#[derive(Clone, Debug, Deserialize)]
struct SaltReply {
    salt: String,
    kdf: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncRequest {
    pub device: String,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
    #[serde(default)]
    pub library: Vec<LibraryRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncReply {
    pub username: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
    #[serde(default)]
    pub library: Vec<LibraryRow>,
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
        library: Vec<LibraryRow>,
    ) -> Result<SyncReply, String> {
        let salt = self.salt(username)?;
        let verifier = derive_verifier(password, &salt.salt)?;
        self.auth(
            "/api/register",
            username,
            &verifier,
            Some(&salt.salt),
            device,
            progress,
            library,
        )
    }

    pub fn login(
        &self,
        username: &str,
        password: &str,
        device: &str,
        progress: Vec<ProgressRow>,
        library: Vec<LibraryRow>,
    ) -> Result<SyncReply, String> {
        let salt = self.salt(username)?;
        let verifier = derive_verifier(password, &salt.salt)?;
        self.auth(
            "/api/login",
            username,
            &verifier,
            None,
            device,
            progress,
            library,
        )
    }

    fn salt(&self, username: &str) -> Result<SaltReply, String> {
        let reply: SaltReply = self.post(
            "/api/salt",
            &SaltRequest {
                username: username.trim().to_string(),
            },
            None,
        )?;
        if reply.kdf != KDF_ID {
            return Err("This account uses an unsupported password format".into());
        }
        Ok(reply)
    }

    #[allow(clippy::too_many_arguments)]
    fn auth(
        &self,
        path: &str,
        username: &str,
        verifier: &str,
        salt: Option<&str>,
        device: &str,
        progress: Vec<ProgressRow>,
        library: Vec<LibraryRow>,
    ) -> Result<SyncReply, String> {
        let body = AuthRequest {
            username: username.trim().to_string(),
            verifier: verifier.to_string(),
            salt: salt.map(str::to_string),
            device: device.to_string(),
            progress,
            library,
        };
        self.post(path, &body, None)
    }

    pub fn sync(
        &self,
        device: &str,
        progress: Vec<ProgressRow>,
        library: Vec<LibraryRow>,
    ) -> Result<SyncReply, String> {
        let token = self.token.as_deref().ok_or("Not signed in")?;
        let body = SyncRequest {
            device: device.to_string(),
            progress,
            library,
        };
        self.post("/api/sync", &body, Some(token))
    }

    /// End the session for `token`. The acknowledgement body is not needed, so any 2xx is enough;
    /// a stale or already-revoked token still counts as success.
    pub fn logout(&self, token: &str) -> Result<(), String> {
        self.call("POST", "/api/logout", Some(token))
    }

    /// Delete the account behind `token` and every session and sync row it owns.
    pub fn delete_account(&self, token: &str) -> Result<(), String> {
        self.call("DELETE", "/api/account", Some(token))
    }

    fn post<B: Serialize, R: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> Result<R, String> {
        let payload =
            serde_json::to_vec(body).map_err(|e| format!("Could not encode the request: {e}"))?;
        let (status, bytes) =
            http_request(&self.base, "POST", path, Some(payload.as_slice()), token)?;
        if !(200..300).contains(&status) {
            return Err(error_message(status, &bytes));
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("The sync server sent an unreadable answer: {e}"))
    }

    /// A request whose success carries nothing this client needs.
    fn call(&self, method: &str, path: &str, token: Option<&str>) -> Result<(), String> {
        let (status, bytes) = http_request(&self.base, method, path, None, token)?;
        if !(200..300).contains(&status) {
            return Err(error_message(status, &bytes));
        }
        Ok(())
    }
}

fn error_message(status: u16, bytes: &[u8]) -> String {
    serde_json::from_slice::<ErrorReply>(bytes)
        .map(|e| e.error)
        .unwrap_or_else(|_| format!("The sync server answered {status}"))
}

#[cfg(target_arch = "wasm32")]
fn derive_verifier(password: &str, salt_hex: &str) -> Result<String, String> {
    crate::web_kdf::derive_verifier(password, salt_hex)
}

#[cfg(not(target_arch = "wasm32"))]
fn derive_verifier(password: &str, salt_hex: &str) -> Result<String, String> {
    let salt = unhex(salt_hex).ok_or("The sync server sent an invalid salt")?;
    if salt.len() != 16 {
        return Err("The sync server sent an invalid salt".into());
    }
    let params = Params::new(KDF_MEMORY_KIB, KDF_ITERATIONS, 1, Some(32))
        .map_err(|e| format!("Invalid Argon2 parameters: {e}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut verifier = [0u8; 32];
    argon
        .hash_password_into(password.as_bytes(), &salt, &mut verifier)
        .map_err(|e| format!("Could not derive the account key: {e}"))?;
    Ok(hex(&verifier))
}

pub fn normalize_base(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        default_sync_url()
    } else if base.starts_with("http://") || base.starts_with("https://") {
        base.to_string()
    } else {
        format!("http://{base}")
    }
}

/// A blocking HTTP request. Runs on a `Latest` worker, never the UI thread.
#[cfg(not(target_arch = "wasm32"))]
fn http_request(
    base: &str,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let url = format!("{base}{path}");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent("Taishan/0.1")
        .build();
    let mut request = agent.request(method, &url);
    if body.is_some() {
        request = request.set("Content-Type", "application/json");
    }
    if let Some(token) = token {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let sent = match body {
        Some(body) => request.send_bytes(body),
        None => request.call(),
    };
    let response = match sent {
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

#[cfg(target_arch = "wasm32")]
fn http_request(
    base: &str,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    token: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    use wasm_bindgen::{JsCast, JsValue};

    let url = format!("{base}{path}");
    let window = web_sys::window().ok_or("Browser window is unavailable")?;
    let headers = web_sys::Headers::new().map_err(|_| "Could not create request headers")?;
    if body.is_some() {
        headers
            .set("Content-Type", "application/json")
            .map_err(|_| "Could not set the request content type")?;
    }
    if let Some(token) = token {
        headers
            .set("Authorization", &format!("Bearer {token}"))
            .map_err(|_| "Could not set the session header")?;
    }
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_headers(&headers);
    if let Some(body) = body {
        init.set_body(&JsValue::from_str(
            std::str::from_utf8(body).map_err(|e| format!("Could not encode the request: {e}"))?,
        ));
    }
    let promise = window.fetch_with_str_and_init(&url, &init);
    let response_value = crate::task_wait(&promise)?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|_| "The sync server returned an invalid response".to_string())?;
    let status = response.status();
    let buffer_promise = response
        .array_buffer()
        .map_err(|_| "Could not read the sync answer".to_string())?;
    let buffer = crate::task_wait(&buffer_promise)?;
    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
    Ok((status, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_the_hosted_sync() {
        assert_eq!(DEFAULT_SYNC_URL, "https://taishan-sync.barei.cc");
    }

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
