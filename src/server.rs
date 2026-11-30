//! `taishan-sync`: the small self-hosted server behind Taishan's cross-device shelf and progress.
//! Accounts, bearer sessions, last-write-wins progress rows, and shelf rows, stored in one JSON
//! file.
//!
//! It is intentionally small: plain HTTP (put it behind a reverse proxy), accounts verified by a
//! client-derived Argon2id verifier, and bearer tokens stored only as SHA-256 hashes.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::net::{
    AuthRequest, KDF_ID, LibraryRow, ProgressRow, SaltRequest, SyncReply, SyncRequest,
};
use crate::store::{hex, now_ms, try_random_hex};

const MAX_BODY: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct User {
    salt: String,
    #[serde(default = "default_kdf")]
    kdf: String,
    verifier_hash: String,
    #[serde(default)]
    progress: BTreeMap<String, ProgressRow>,
    #[serde(default)]
    library: BTreeMap<String, LibraryRow>,
}

fn default_kdf() -> String {
    KDF_ID.to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Db {
    #[serde(default)]
    users: BTreeMap<String, User>,
    /// Hash of the bearer token -> username. Tokens themselves are never stored.
    #[serde(default)]
    sessions: BTreeMap<String, String>,
    /// Token hash -> Unix seconds after which the session is refused. Sessions written before
    /// expiries existed have no entry and stay valid.
    #[serde(default)]
    session_expiry: BTreeMap<String, u64>,
}

pub struct SyncServer {
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl SyncServer {
    /// Binds first, so `127.0.0.1:0` gives a ready address for tests.
    pub fn start(addr: &str, data_path: impl Into<PathBuf>) -> Result<SyncServer, String> {
        let listener =
            TcpListener::bind(addr).map_err(|e| format!("Could not bind {addr}: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("Could not read the bound address: {e}"))?;
        let path: PathBuf = data_path.into();
        let mut loaded = load_db(&path)?;
        if strip_seeded_progress(&mut loaded) {
            save_db(&path, &loaded)?;
        }
        let db = Arc::new(Mutex::new(loaded));
        let shutdown = Arc::new(AtomicBool::new(false));
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Could not make the listener non-blocking: {e}"))?;

        let flag = shutdown.clone();
        // Deliberately simple for an experimental self-hosted server: one OS thread per
        // connection and one global `Mutex<Db>`, so every request serializes on the lock and a
        // slow client ties up a thread. Run it behind a reverse proxy, not on untrusted networks.
        let join = thread::Builder::new()
            .name("taishan-sync".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let db = db.clone();
                            let path = path.clone();
                            let _ = thread::Builder::new()
                                .name("taishan-sync-conn".into())
                                .spawn(move || handle_connection(stream, db, path));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(15))
                        }
                        Err(e) => {
                            eprintln!("taishan-sync: accept failed: {e}");
                            break;
                        }
                    }
                }
            })
            .map_err(|e| format!("Could not start the sync thread: {e}"))?;

        Ok(SyncServer {
            addr,
            shutdown,
            join: Some(join),
        })
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn stop(mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for SyncServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn load_db(path: &PathBuf) -> Result<Db, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("{} is not valid sync data: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Db::default()),
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

fn strip_seeded_progress(db: &mut Db) -> bool {
    let mut changed = false;
    for user in db.users.values_mut() {
        for id in ["lantern", "signal", "tea"] {
            changed |= user.progress.remove(id).is_some();
        }
        let before = user.progress.len();
        user.progress
            .retain(|id, _| !id.starts_with("demo@") && !id.starts_with("demo-"));
        changed |= before != user.progress.len();
        let before = user.library.len();
        user.library
            .retain(|key, _| !key.starts_with("demo@") && !key.starts_with("demo-"));
        changed |= before != user.library.len();
    }
    changed
}

fn save_db(path: &PathBuf, db: &Db) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes =
        serde_json::to_vec_pretty(db).map_err(|e| format!("Could not encode sync data: {e}"))?;
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|_| format!("Could not replace {}: {e}", path.display()))?;
    }
    Ok(())
}

fn verifier_hash(verifier: &str) -> String {
    hex(&Sha256::digest(verifier.as_bytes()))
}

fn valid_hex(value: &str, bytes: usize) -> bool {
    value.len() == bytes * 2 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn token_hash(token: &str) -> String {
    hex(&Sha256::digest(
        format!("taishan-sync-token:{token}").as_bytes(),
    ))
}

/// How long a freshly issued bearer session stays usable.
const SESSION_TTL_SECS: u64 = 30 * 24 * 60 * 60;

fn session_now() -> u64 {
    now_ms() / 1_000
}

/// Drop sessions whose expiry has passed from both maps. A session with no expiry entry predates
/// expiries and is grandfathered, so it stays valid.
fn prune_sessions(db: &mut Db, now: u64) {
    let expired: Vec<String> = db
        .session_expiry
        .iter()
        .filter(|(_, expiry)| **expiry <= now)
        .map(|(hash, _)| hash.clone())
        .collect();
    for hash in &expired {
        db.sessions.remove(hash);
        db.session_expiry.remove(hash);
    }
}

/// Record a fresh bearer session for `username`, valid for `SESSION_TTL_SECS` from `now`.
fn start_session(db: &mut Db, username: &str, token: &str, now: u64) {
    let hash = token_hash(token);
    db.sessions.insert(hash.clone(), username.to_string());
    db.session_expiry.insert(hash, now + SESSION_TTL_SECS);
}

/// Resolve the request's bearer token to a live session as `(token hash, username)`. A missing,
/// unknown or expired token is `None` without saying which. An expired session is revoked here
/// and persisted, so a stale token cannot keep occupying the file.
fn live_session(db: &mut Db, req: &Request, path: &PathBuf) -> Option<(String, String)> {
    let hash = token_hash(bearer(req)?);
    if let Some(expiry) = db.session_expiry.get(&hash).copied()
        && expiry <= session_now()
    {
        db.sessions.remove(&hash);
        db.session_expiry.remove(&hash);
        if let Err(e) = save_db(path, db) {
            eprintln!("taishan-sync: {e}");
        }
        return None;
    }
    db.sessions
        .get(&hash)
        .cloned()
        .map(|username| (hash, username))
}

struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            return Err("empty request".into());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_BODY + 64 * 1024 {
            return Err("request too large".into());
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = i;
            break;
        }
    }
    let head = std::str::from_utf8(&buf[..header_end]).map_err(|_| "headers are not UTF-8")?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or("no request line")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("no method")?.to_string();
    let target = parts.next().ok_or("no path")?.to_string();
    let path = target.split('?').next().unwrap_or(&target).to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return Err("request body too large".into());
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < length {
        let n = stream
            .read(&mut chunk)
            .map_err(|e| format!("read body: {e}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() > MAX_BODY {
            return Err("request body too large".into());
        }
    }
    body.truncate(length);
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

/// Browser origins allowed to call this server, from `TAISHAN_SYNC_ORIGINS`
/// (comma separated, trimmed, empty entries ignored). Empty means no browser
/// origin is accepted: no CORS headers are emitted and the server stays
/// same-origin only. Read once per process.
fn allowed_origins() -> &'static [String] {
    static ORIGINS: LazyLock<Vec<String>> = LazyLock::new(|| {
        std::env::var("TAISHAN_SYNC_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_string)
            .collect()
    });
    ORIGINS.as_slice()
}

/// The CORS decision for one response. `origin` is `Some` only when the request
/// carried an `Origin` that exactly matches the allowlist.
#[derive(Default)]
struct Cors {
    origin: Option<String>,
}

impl Cors {
    /// No CORS headers; used when the request could not be read.
    fn none() -> Cors {
        Cors::default()
    }

    fn for_request(req: &Request) -> Cors {
        let origin = req
            .headers
            .get("origin")
            .filter(|origin| {
                allowed_origins()
                    .iter()
                    .any(|allowed| allowed.as_str() == origin.as_str())
            })
            .cloned();
        Cors { origin }
    }

    fn headers(&self) -> String {
        match &self.origin {
            Some(origin) => format!(
                "Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\nAccess-Control-Allow-Methods: GET,POST,DELETE,OPTIONS\r\nAccess-Control-Allow-Headers: Authorization,Content-Type\r\nAccess-Control-Max-Age: 86400\r\n"
            ),
            None => String::new(),
        }
    }
}

fn respond(stream: &mut TcpStream, cors: &Cors, status: u16, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n{}\r\n",
        body.len(),
        cors.headers()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn json_response(stream: &mut TcpStream, cors: &Cors, status: u16, value: &impl Serialize) {
    let body =
        serde_json::to_vec(value).unwrap_or_else(|_| br#"{"error":"encoding failed"}"#.to_vec());
    respond(stream, cors, status, &body);
}

fn error(stream: &mut TcpStream, cors: &Cors, status: u16, message: impl Into<String>) {
    json_response(
        stream,
        cors,
        status,
        &serde_json::json!({ "error": message.into() }),
    );
}

fn bearer(req: &Request) -> Option<&str> {
    req.headers.get("authorization")?.strip_prefix("Bearer ")
}

fn clean_rows(rows: Vec<ProgressRow>) -> Vec<ProgressRow> {
    rows.into_iter()
        .filter(|r| {
            !r.novel_id.is_empty()
                && r.novel_id.len() <= 80
                && r.chapter <= crate::reading::MAX_CHAPTER
                && r.offset.is_finite()
        })
        .map(|mut r| {
            r.offset = r.offset.clamp(0.0, 1.0);
            if r.updated_at == 0 {
                r.updated_at = now_ms();
            }
            r
        })
        .take(1_000)
        .collect()
}

fn merge(user: &mut User, rows: Vec<ProgressRow>, device: &str) {
    for mut row in clean_rows(rows) {
        let newer = user.progress.get(&row.novel_id).is_none_or(|old| {
            row.place()
                .zip(old.place())
                .is_some_and(|(incoming, current)| incoming.later_than(current))
        });
        if newer {
            row.device = device.chars().take(80).collect();
            user.progress.insert(row.novel_id.clone(), row);
        }
    }
}

fn clean_library_rows(rows: Vec<LibraryRow>) -> Vec<LibraryRow> {
    rows.into_iter()
        .filter_map(|mut row| {
            if row.key.is_empty()
                || row.key.len() > 80
                || row.plugin_id.is_empty()
                || row.plugin_id.len() > 64
                || row.path.len() > 2_048
            {
                return None;
            }
            row.title = row.title.trim().chars().take(300).collect();
            if row.title.is_empty() {
                return None;
            }
            row.author = row
                .author
                .map(|author| author.trim().chars().take(200).collect::<String>())
                .filter(|author: &String| !author.is_empty());
            row.cover = row
                .cover
                .map(|cover| cover.trim().chars().take(1_024).collect::<String>())
                .filter(|cover: &String| !cover.is_empty());
            row.chapter_count = row.chapter_count.min(100_000);
            if row.updated_at == 0 {
                row.updated_at = now_ms();
            }
            if row.in_library && row.library_updated_at == 0 {
                row.library_updated_at = row.updated_at;
            }
            if row.in_library && row.added_at == 0 {
                row.added_at = row.library_updated_at.max(row.updated_at);
            }
            if !row.in_library && row.library_updated_at == 0 {
                return None;
            }
            Some(row)
        })
        .take(1_000)
        .collect()
}

fn merge_library(user: &mut User, rows: Vec<LibraryRow>) {
    for row in clean_library_rows(rows) {
        let key = row.key.clone();
        match user.library.get_mut(&key) {
            Some(old) => {
                if row.updated_at > old.updated_at {
                    old.plugin_id = row.plugin_id;
                    old.path = row.path;
                    old.title = row.title;
                    old.author = row.author;
                    old.cover = row.cover;
                    old.chapter_count = row.chapter_count;
                    old.updated_at = row.updated_at;
                }
                if row.library_updated_at > old.library_updated_at {
                    old.in_library = row.in_library;
                    old.added_at = row.added_at;
                    old.library_updated_at = row.library_updated_at;
                }
            }
            None => {
                user.library.insert(key, row);
            }
        }
    }
}

fn rows(user: &User) -> Vec<ProgressRow> {
    user.progress.values().cloned().collect()
}

fn library_rows(user: &User) -> Vec<LibraryRow> {
    user.library.values().cloned().collect()
}

fn reply(username: &str, user: &User, token: Option<String>) -> SyncReply {
    SyncReply {
        username: username.to_string(),
        token,
        progress: rows(user),
        library: library_rows(user),
        synced_at: now_ms(),
    }
}

fn delete_account(
    stream: &mut TcpStream,
    cors: &Cors,
    req: &Request,
    db: &Arc<Mutex<Db>>,
    path: &PathBuf,
) {
    let mut guard = match db.lock() {
        Ok(g) => g,
        Err(_) => return error(stream, cors, 500, "Sync storage is unavailable"),
    };
    let Some((_, username)) = live_session(&mut guard, req, path) else {
        return error(stream, cors, 401, "Sign in to delete an account");
    };
    guard.users.remove(&username);
    let revoked: Vec<String> = guard
        .sessions
        .iter()
        .filter(|(_, owner)| owner.as_str() == username.as_str())
        .map(|(hash, _)| hash.clone())
        .collect();
    for hash in revoked {
        guard.sessions.remove(&hash);
        guard.session_expiry.remove(&hash);
    }
    if let Err(e) = save_db(path, &guard) {
        eprintln!("taishan-sync: {e}");
        return error(stream, cors, 500, "Could not delete the account");
    }
    json_response(stream, cors, 200, &serde_json::json!({ "ok": true }));
}

fn handle_connection(mut stream: TcpStream, db: Arc<Mutex<Db>>, path: PathBuf) {
    let req = match read_request(&mut stream) {
        Ok(req) => req,
        Err(e) => {
            error(&mut stream, &Cors::none(), 400, e);
            return;
        }
    };
    // Native clients send no `Origin` and are unaffected: they simply get no CORS
    // headers. Requests are never rejected for a missing or unlisted origin.
    let cors = Cors::for_request(&req);

    if req.method == "OPTIONS" {
        respond(&mut stream, &cors, 204, &[]);
        return;
    }

    if req.method == "GET" && req.path == "/api/health" {
        json_response(
            &mut stream,
            &cors,
            200,
            &serde_json::json!({ "ok": true, "service": "taishan-sync" }),
        );
        return;
    }

    if req.method == "DELETE" && req.path == "/api/account" {
        delete_account(&mut stream, &cors, &req, &db, &path);
        return;
    }

    let body = match req.method.as_str() {
        "POST" => req.body.clone(),
        _ => {
            error(&mut stream, &cors, 405, "Use POST for this endpoint");
            return;
        }
    };

    match req.path.as_str() {
        "/api/salt" => {
            let salt: SaltRequest = match serde_json::from_slice(&body) {
                Ok(s) => s,
                Err(e) => return error(&mut stream, &cors, 400, format!("Invalid request: {e}")),
            };
            let username = salt.username.trim().to_ascii_lowercase();
            let guard = match db.lock() {
                Ok(g) => g,
                Err(_) => return error(&mut stream, &cors, 500, "Sync storage is unavailable"),
            };
            let (value, kdf) = match guard.users.get(&username) {
                Some(user) => (user.salt.clone(), user.kdf.clone()),
                None => match try_random_hex(16) {
                    Ok(salt) => (salt, KDF_ID.to_string()),
                    Err(e) => {
                        eprintln!("taishan-sync: {e}");
                        return error(&mut stream, &cors, 500, "System entropy is unavailable");
                    }
                },
            };
            json_response(
                &mut stream,
                &cors,
                200,
                &serde_json::json!({ "salt": value, "kdf": kdf }),
            );
        }
        "/api/register" => {
            let auth: AuthRequest = match serde_json::from_slice(&body) {
                Ok(a) => a,
                Err(e) => return error(&mut stream, &cors, 400, format!("Invalid request: {e}")),
            };
            let username = auth.username.trim().to_ascii_lowercase();
            if !(3..=32).contains(&username.len())
                || !username
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return error(
                    &mut stream,
                    &cors,
                    400,
                    "Username must be 3–32 letters, digits, _ or -",
                );
            }
            let Some(salt) = auth.salt.as_deref() else {
                return error(&mut stream, &cors, 400, "Missing password salt");
            };
            if !valid_hex(salt, 16) || !valid_hex(&auth.verifier, 32) {
                return error(&mut stream, &cors, 400, "Invalid password proof");
            }
            let mut guard = match db.lock() {
                Ok(g) => g,
                Err(_) => return error(&mut stream, &cors, 500, "Sync storage is unavailable"),
            };
            let now = session_now();
            prune_sessions(&mut guard, now);
            if guard.users.contains_key(&username) {
                return error(&mut stream, &cors, 409, "That username is taken");
            }
            let mut user = User {
                salt: salt.to_string(),
                kdf: KDF_ID.to_string(),
                verifier_hash: verifier_hash(&auth.verifier),
                progress: BTreeMap::new(),
                library: BTreeMap::new(),
            };
            merge(&mut user, auth.progress, &auth.device);
            merge_library(&mut user, auth.library);
            let token = match try_random_hex(32) {
                Ok(token) => token,
                Err(e) => {
                    eprintln!("taishan-sync: {e}");
                    return error(&mut stream, &cors, 500, "System entropy is unavailable");
                }
            };
            guard.users.insert(username.clone(), user);
            start_session(&mut guard, &username, &token, now);
            let user = guard.users.get(&username).cloned().unwrap_or_default();
            if let Err(e) = save_db(&path, &guard) {
                eprintln!("taishan-sync: {e}");
                return error(&mut stream, &cors, 500, "Could not save the new account");
            }
            let reply = reply(&username, &user, Some(token));
            json_response(&mut stream, &cors, 201, &reply);
        }
        "/api/login" => {
            let auth: AuthRequest = match serde_json::from_slice(&body) {
                Ok(a) => a,
                Err(e) => return error(&mut stream, &cors, 400, format!("Invalid request: {e}")),
            };
            let username = auth.username.trim().to_ascii_lowercase();
            let mut guard = match db.lock() {
                Ok(g) => g,
                Err(_) => return error(&mut stream, &cors, 500, "Sync storage is unavailable"),
            };
            let now = session_now();
            prune_sessions(&mut guard, now);
            let Some(existing) = guard.users.get(&username).cloned() else {
                return error(&mut stream, &cors, 401, "Incorrect username or password");
            };
            if existing.kdf != KDF_ID || !valid_hex(&auth.verifier, 32) {
                return error(&mut stream, &cors, 401, "Incorrect username or password");
            }
            let candidate = verifier_hash(&auth.verifier);
            if !same(&candidate, &existing.verifier_hash) {
                return error(&mut stream, &cors, 401, "Incorrect username or password");
            }
            let token = match try_random_hex(32) {
                Ok(token) => token,
                Err(e) => {
                    eprintln!("taishan-sync: {e}");
                    return error(&mut stream, &cors, 500, "System entropy is unavailable");
                }
            };
            let Some(user) = guard.users.get_mut(&username) else {
                return error(&mut stream, &cors, 500, "Account disappeared");
            };
            merge(user, auth.progress, &auth.device);
            merge_library(user, auth.library);
            let user = user.clone();
            start_session(&mut guard, &username, &token, now);
            if let Err(e) = save_db(&path, &guard) {
                eprintln!("taishan-sync: {e}");
                return error(&mut stream, &cors, 500, "Could not save the session");
            }
            let reply = reply(&username, &user, Some(token));
            json_response(&mut stream, &cors, 200, &reply);
        }
        "/api/sync" => {
            if bearer(&req).is_none() {
                return error(&mut stream, &cors, 401, "Sign in to sync");
            }
            let sync: SyncRequest = match serde_json::from_slice(&body) {
                Ok(s) => s,
                Err(e) => return error(&mut stream, &cors, 400, format!("Invalid request: {e}")),
            };
            let mut guard = match db.lock() {
                Ok(g) => g,
                Err(_) => return error(&mut stream, &cors, 500, "Sync storage is unavailable"),
            };
            let Some((_, username)) = live_session(&mut guard, &req, &path) else {
                return error(
                    &mut stream,
                    &cors,
                    401,
                    "This session has expired; sign in again",
                );
            };
            let Some(user) = guard.users.get_mut(&username) else {
                return error(&mut stream, &cors, 401, "This account no longer exists");
            };
            merge(user, sync.progress, &sync.device);
            merge_library(user, sync.library);
            let user = user.clone();
            if let Err(e) = save_db(&path, &guard) {
                eprintln!("taishan-sync: {e}");
                return error(&mut stream, &cors, 500, "Sync data was not saved");
            }
            let reply = reply(&username, &user, None);
            json_response(&mut stream, &cors, 200, &reply);
        }
        "/api/logout" => {
            // Signing out is never an error, and an unknown or already revoked token is not worth
            // distinguishing: the answer is the same either way.
            if let Ok(mut guard) = db.lock()
                && let Some(hash) = bearer(&req).map(token_hash)
            {
                let revoked = guard.sessions.remove(&hash).is_some();
                let expired = guard.session_expiry.remove(&hash).is_some();
                if (revoked || expired)
                    && let Err(e) = save_db(&path, &guard)
                {
                    eprintln!("taishan-sync: {e}");
                }
            }
            json_response(&mut stream, &cors, 200, &serde_json::json!({ "ok": true }));
        }
        _ => error(&mut stream, &cors, 404, "No such endpoint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Api;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("taishan-sync-test-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        dir.join("sync.json")
    }

    #[test]
    fn accounts_sync_both_ways_and_last_write_wins() {
        let path = temp_path("roundtrip");
        let server = SyncServer::start("127.0.0.1:0", path.clone()).expect("server");
        let base = server.url();

        let alice = Api::new(&base, None);
        let first = alice
            .register(
                "alice",
                "correct horse",
                "laptop",
                vec![ProgressRow {
                    novel_id: "fixture-a".into(),
                    chapter: 2,
                    offset: 0.4,
                    updated_at: 1000,
                    device: String::new(),
                }],
                vec![],
            )
            .expect("register");
        assert_eq!(first.progress.len(), 1);
        let token = first.token.expect("token");
        let laptop = Api::new(&base, Some(token.clone()));

        let second = laptop
            .sync(
                "laptop",
                vec![ProgressRow {
                    novel_id: "fixture-a".into(),
                    chapter: 3,
                    offset: 0.1,
                    updated_at: 3000,
                    device: String::new(),
                }],
                vec![],
            )
            .expect("sync");
        assert_eq!(second.progress[0].chapter, 3);
        assert_eq!(second.progress[0].device, "laptop");

        // A second device's older row loses; its newer row for another novel lands.
        let phone = Api::new(&base, Some(token.clone()));
        let phone_reply = phone
            .login(
                "alice",
                "correct horse",
                "phone",
                vec![
                    ProgressRow {
                        novel_id: "fixture-a".into(),
                        chapter: 1,
                        offset: 0.0,
                        updated_at: 500,
                        device: String::new(),
                    },
                    ProgressRow {
                        novel_id: "fixture-b".into(),
                        chapter: 1,
                        offset: 0.25,
                        updated_at: 4000,
                        device: String::new(),
                    },
                ],
                vec![],
            )
            .expect("login");
        let lantern = phone_reply
            .progress
            .iter()
            .find(|r| r.novel_id == "fixture-a")
            .expect("fixture-a");
        assert_eq!(
            lantern.chapter, 3,
            "the older position never overwrites the newer one"
        );
        assert_eq!(lantern.device, "laptop");
        let signal = phone_reply
            .progress
            .iter()
            .find(|r| r.novel_id == "fixture-b")
            .expect("fixture-b");
        assert_eq!(signal.device, "phone");

        assert_eq!(
            phone
                .login("alice", "wrong password", "x", vec![], vec![])
                .unwrap_err(),
            "Incorrect username or password"
        );
        let anonymous = Api::new(&base, None);
        assert_eq!(
            anonymous.sync("x", vec![], vec![]).unwrap_err(),
            "Not signed in"
        );

        let persisted: Db = serde_json::from_slice(&fs::read(&path).expect("saved")).expect("json");
        assert!(persisted.users.contains_key("alice"));
        assert_eq!(persisted.users["alice"].progress.len(), 2);
        drop(server);

        // Accounts and sessions survive a restart.
        let server = SyncServer::start("127.0.0.1:0", path.clone()).expect("restart");
        let resumed = Api::new(server.url(), Some(token));
        let again = resumed
            .sync("laptop", vec![], vec![])
            .expect("old token still valid");
        assert_eq!(again.username, "alice");
        assert_eq!(again.progress.len(), 2);
        drop(resumed);
        drop(server);
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn equal_stamps_keep_the_furthest_place() {
        let mut user = User::default();
        merge(
            &mut user,
            vec![ProgressRow {
                novel_id: "fixture".into(),
                chapter: 2,
                offset: 0.5,
                updated_at: 10,
                device: String::new(),
            }],
            "laptop",
        );
        merge(
            &mut user,
            vec![ProgressRow {
                novel_id: "fixture".into(),
                chapter: 3,
                offset: 0.0,
                updated_at: 10,
                device: String::new(),
            }],
            "phone",
        );
        assert_eq!(user.progress["fixture"].chapter, 3);
        assert_eq!(user.progress["fixture"].device, "phone");

        merge(
            &mut user,
            vec![ProgressRow {
                novel_id: "fixture".into(),
                chapter: 2,
                offset: 0.9,
                updated_at: 10,
                device: String::new(),
            }],
            "tablet",
        );
        assert_eq!(
            user.progress["fixture"].chapter, 3,
            "an equal stamp never rolls a further place back"
        );
        assert_eq!(user.progress["fixture"].device, "phone");
    }

    #[test]
    fn shelf_membership_and_metadata_merge_independently() {
        let path = temp_path("library");
        let server = SyncServer::start("127.0.0.1:0", path.clone()).expect("server");
        let base = server.url();
        let laptop = Api::new(&base, None);
        let first = laptop
            .register(
                "shelf",
                "correct horse",
                "laptop",
                vec![],
                vec![LibraryRow {
                    key: "fixture@one".into(),
                    plugin_id: "fixture".into(),
                    path: "/one".into(),
                    title: "Old title".into(),
                    author: None,
                    cover: None,
                    chapter_count: 10,
                    added_at: 1000,
                    updated_at: 1000,
                    in_library: true,
                    library_updated_at: 1000,
                }],
            )
            .expect("register");
        let token = first.token.expect("token");

        // A newer title on the phone wins even though its membership view is older.
        let phone = Api::new(&base, Some(token.clone()));
        let merged = phone
            .login(
                "shelf",
                "correct horse",
                "phone",
                vec![],
                vec![
                    LibraryRow {
                        key: "fixture@one".into(),
                        plugin_id: "fixture".into(),
                        path: "/one".into(),
                        title: "New title".into(),
                        author: Some("Ada".into()),
                        cover: Some("https://cdn.example.com/one.webp".into()),
                        chapter_count: 12,
                        added_at: 1000,
                        updated_at: 2000,
                        in_library: false,
                        library_updated_at: 500,
                    },
                    LibraryRow {
                        key: "fixture@two".into(),
                        plugin_id: "fixture".into(),
                        path: "/two".into(),
                        title: "Second".into(),
                        author: None,
                        cover: None,
                        chapter_count: 2,
                        added_at: 3000,
                        updated_at: 3000,
                        in_library: true,
                        library_updated_at: 3000,
                    },
                ],
            )
            .expect("login");
        let one = merged
            .library
            .iter()
            .find(|row| row.key == "fixture@one")
            .expect("fixture@one");
        assert!(one.in_library, "older membership does not remove the story");
        assert_eq!(one.title, "New title");
        assert_eq!(one.chapter_count, 12);
        assert_eq!(merged.library.len(), 2);

        // Removing on the laptop keeps the phone's newer metadata.
        let laptop = Api::new(&base, Some(token.clone()));
        let removed = laptop
            .sync(
                "laptop",
                vec![],
                vec![LibraryRow {
                    key: "fixture@one".into(),
                    plugin_id: "fixture".into(),
                    path: "/one".into(),
                    title: "Old title".into(),
                    author: None,
                    cover: None,
                    chapter_count: 10,
                    added_at: 1000,
                    updated_at: 1000,
                    in_library: false,
                    library_updated_at: 4000,
                }],
            )
            .expect("remove");
        let one = removed
            .library
            .iter()
            .find(|row| row.key == "fixture@one")
            .expect("fixture@one");
        assert!(!one.in_library, "the newer removal wins");
        assert_eq!(
            one.title, "New title",
            "metadata still follows its own clock"
        );

        // A tombstone survives a restart and reaches the other device.
        drop(server);
        let server = SyncServer::start("127.0.0.1:0", path.clone()).expect("restart");
        let phone = Api::new(server.url(), Some(token));
        let again = phone.sync("phone", vec![], vec![]).expect("sync");
        let one = again
            .library
            .iter()
            .find(|row| row.key == "fixture@one")
            .expect("fixture@one");
        assert!(!one.in_library);
        drop(phone);
        drop(server);
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
