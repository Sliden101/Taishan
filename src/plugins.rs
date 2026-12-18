//! Native source plugins: a repository manifest points at one executable per platform. Taishan
//! downloads it, marks it executable, and talks to it with one JSON request per process.
//!
//! A plugin is ordinary Rust (or any language) as long as it implements the stdin/stdout protocol
//! in `taishan-plugin-api`. The process boundary keeps a bad source from taking down the reader and
//! means there is no Rust ABI to stabilize.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Command, Stdio};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

#[cfg(not(target_arch = "wasm32"))]
use crate::store::Profile;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::{Request, Response};
use url::Url;

pub const ABI_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub abi: u32,
    #[serde(default)]
    pub binary: Option<String>,
    #[serde(default)]
    pub binaries: BTreeMap<String, String>,
    /// Browser target ABI. Native ignores it.
    #[serde(default)]
    pub wasm_abi: u32,
    /// Browser artifact URL. Native ignores it.
    #[serde(default)]
    pub wasm: Option<String>,
    /// Hosts a browser plugin may request through the fetch proxy.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Optional SHA-256 of the downloaded executable or wasm module, lowercase hex.
    #[serde(default)]
    pub sha256: Option<String>,
}

impl PluginMeta {
    pub fn binary_url(&self) -> Option<&str> {
        if let Some(binary) = self.binary.as_deref().filter(|b| !b.is_empty()) {
            return Some(binary);
        }
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let short = arch_alias(arch);
        for key in [
            format!("{os}-{arch}"),
            format!("{os}-{short}"),
            format!("{os}/{arch}"),
            format!("{os}/{short}"),
        ] {
            if let Some(url) = self.binaries.get(&key) {
                return Some(url);
            }
        }
        None
    }
}

/// Older manifests spell the architecture as `x64`/`arm64`. Validation and runtime resolve
/// platform keys through this one mapping.
pub(crate) fn arch_alias(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginTarget {
    #[default]
    Native,
    Web,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PluginVersion {
    pub version: String,
    #[serde(default)]
    pub target: PluginTarget,
    #[serde(default)]
    pub wasm: Option<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InstalledPlugin {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub abi: u32,
    /// Kept for diagnostics; the host can always derive the executable path from the ID.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub target: PluginTarget,
    #[serde(default)]
    pub wasm: Option<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    /// The build this source replaced on its last update, available for one-step rollback.
    #[serde(default)]
    pub previous: Option<PluginVersion>,
    /// Recently installed version labels, newest last.
    #[serde(default)]
    pub history: Vec<String>,
}

impl InstalledPlugin {
    pub fn from_meta(meta: &PluginMeta, path: PathBuf) -> InstalledPlugin {
        InstalledPlugin {
            id: meta.id.clone(),
            name: meta.name.clone(),
            site: meta.site.clone(),
            lang: meta.lang.clone(),
            version: meta.version.clone(),
            abi: meta.abi,
            path: path.to_string_lossy().into_owned(),
            target: PluginTarget::Native,
            wasm: None,
            hosts: Vec::new(),
            previous: None,
            history: Vec::new(),
        }
    }
}

/// Versions are dot-separated numeric segments. A missing segment is zero, so `1.2` and
/// `1.2.0` compare equal. A candidate that cannot be parsed is never considered newer; an
/// installed version that cannot be parsed is treated as older than any valid candidate.
pub(crate) fn version_is_newer(candidate: &str, installed: &str) -> bool {
    let Some(candidate) = version_parts(candidate) else {
        return false;
    };
    let installed_text = installed.trim();
    let installed = match version_parts(installed) {
        Some(version) => version,
        None if installed_text.is_empty() => Vec::new(),
        None => return true,
    };
    let len = candidate.len().max(installed.len());
    for index in 0..len {
        let left = candidate.get(index).copied().unwrap_or(0);
        let right = installed.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

fn version_parts(version: &str) -> Option<Vec<u64>> {
    let version = version.trim();
    if version.is_empty() {
        return None;
    }
    version
        .split('.')
        .map(|part| part.trim().parse::<u64>().ok())
        .collect()
}

/// A shareable install link: a repository manifest plus the source ID inside it.
///
/// Accepted forms:
/// - `https://host/plugins.min.json#source-id`
/// - `https://host/plugins.min.json?source=source-id`
/// - `taishan://install?url=https%3A%2F%2Fhost%2Fplugins.min.json&id=source-id`
///
/// The manifest fragment and the `source`/`id`/`plugin` query key are stripped before fetching.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceLink {
    pub manifest: String,
    pub id: String,
}

pub fn parse_source_link(input: &str) -> Result<SourceLink, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Paste a source link first.".into());
    }
    let parsed = Url::parse(input).map_err(|_| {
        "A source link looks like https://example.com/plugins.min.json#source-id.".to_string()
    })?;
    match parsed.scheme() {
        "taishan" => {
            if !matches!(parsed.host_str(), Some("install" | "source")) {
                return Err(
                    "Taishan source links use taishan://install or taishan://source.".into(),
                );
            }
            let mut manifest = None;
            let mut id = None;
            for (key, value) in parsed.query_pairs() {
                match key.as_ref() {
                    "url" | "repo" | "manifest" => manifest = Some(value.into_owned()),
                    "id" | "source" | "plugin" => id = Some(value.into_owned()),
                    _ => {}
                }
            }
            let manifest = manifest.ok_or("The link is missing its repository manifest URL.")?;
            let id = id.ok_or("The link is missing its source ID.")?;
            let manifest = normalize_manifest_url(&manifest)?;
            validate_id(&id)?;
            Ok(SourceLink { manifest, id })
        }
        "http" | "https" | "file" => {
            let mut id = parsed
                .fragment()
                .map(str::to_string)
                .filter(|s| !s.is_empty());
            let mut manifest = parsed.clone();
            manifest.set_fragment(None);
            let mut keep = Vec::new();
            for (key, value) in parsed.query_pairs() {
                if matches!(key.as_ref(), "source" | "id" | "plugin") {
                    if id.is_none() {
                        id = Some(value.into_owned());
                    }
                } else {
                    keep.push((key.into_owned(), value.into_owned()));
                }
            }
            if keep.is_empty() {
                manifest.set_query(None);
            } else {
                manifest.query_pairs_mut().clear().extend_pairs(keep);
            }
            let id = id.ok_or("The link needs a source ID after # or ?source=.")?;
            validate_id(&id)?;
            Ok(SourceLink {
                manifest: manifest.to_string(),
                id,
            })
        }
        _ => Err("Source links use http://, https://, file:// or taishan://.".into()),
    }
}

fn normalize_manifest_url(input: &str) -> Result<String, String> {
    let mut url =
        Url::parse(input).map_err(|_| "The repository manifest URL is invalid.".to_string())?;
    if !matches!(url.scheme(), "http" | "https" | "file") {
        return Err("The repository manifest must use http://, https:// or file://.".into());
    }
    url.set_fragment(None);
    Ok(url.to_string())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ManifestResult {
    pub plugins: Vec<PluginMeta>,
    pub errors: Vec<String>,
    /// Repositories that answered with a parseable manifest, including empty ones.
    pub fetched: usize,
    /// The repository that supplied the winning entry for each plugin ID.
    pub origins: BTreeMap<String, String>,
}

#[cfg(not(target_arch = "wasm32"))]
pub struct PluginHost {
    dir: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl PluginHost {
    pub fn new(dir: impl Into<PathBuf>) -> PluginHost {
        PluginHost { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_session(&self, _base: &str, _token: Option<&str>) {}

    pub fn set_installed(&self, _plugins: &[InstalledPlugin]) {}

    pub fn plugin_path(&self, id: &str) -> PathBuf {
        self.dir
            .join(id)
            .join(format!("plugin{}", std::env::consts::EXE_SUFFIX))
    }

    /// Downloads the manifest from one or more repository URLs. `file://` and plain paths are
    /// accepted too, which keeps the tests and local plugin development offline.
    pub fn fetch_manifests(&self, urls: &[String]) -> ManifestResult {
        let mut result = ManifestResult::default();
        let mut seen = BTreeMap::<String, PluginMeta>::new();
        for url in urls {
            match fetch_text(url) {
                Ok(body) => match parse_manifest(&body) {
                    Ok(plugins) => {
                        result.fetched += 1;
                        for plugin in plugins {
                            if plugin.abi == 0 || plugin.abi == ABI_VERSION {
                                result.origins.insert(plugin.id.clone(), url.clone());
                                seen.insert(plugin.id.clone(), plugin);
                            } else {
                                result.errors.push(format!(
                                    "{}: plugin {} needs ABI {}, Taishan speaks {ABI_VERSION}",
                                    plugin.name, plugin.id, plugin.abi
                                ));
                            }
                        }
                    }
                    Err(e) => result.errors.push(format!("{url}: {e}")),
                },
                Err(e) => result.errors.push(format!("{url}: {e}")),
            }
        }
        result.plugins = seen.into_values().collect();
        result
    }

    /// Downloads a plugin executable and installs it under `<data>/plugins/<id>/plugin`.
    pub fn install(&self, meta: &PluginMeta) -> Result<InstalledPlugin, String> {
        validate_id(&meta.id)?;
        if meta.abi != 0 && meta.abi != ABI_VERSION {
            return Err(format!(
                "{} needs plugin ABI {}, Taishan speaks {ABI_VERSION}",
                meta.name, meta.abi
            ));
        }
        let url = meta
            .binary_url()
            .ok_or_else(|| format!("{} has no binary for this platform", meta.name))?;
        let bytes = fetch_bytes(url)?;
        if bytes.is_empty() {
            return Err(format!("{} downloaded an empty binary", meta.name));
        }
        verify_artifact(meta, &bytes)?;
        self.install_bytes(meta, &bytes)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn install_bytes(
        &self,
        meta: &PluginMeta,
        bytes: &[u8],
    ) -> Result<InstalledPlugin, String> {
        validate_id(&meta.id)?;
        if bytes.is_empty() {
            return Err(format!("{} downloaded an empty binary", meta.name));
        }
        let dir = self.dir.join(&meta.id);
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        let path = self.plugin_path(&meta.id);
        let staged = dir.join(format!(".plugin.{}.tmp", std::process::id()));
        let result = (|| -> Result<(), String> {
            fs::write(&staged, bytes)
                .map_err(|e| format!("Could not write {}: {e}", staged.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("Could not make {} executable: {e}", staged.display()))?;
            }
            replace_file(&staged, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&staged);
        }
        result?;
        Ok(InstalledPlugin::from_meta(meta, path))
    }

    /// Install an update while keeping the current executable available for rollback.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn install_upgraded(&self, meta: &PluginMeta) -> Result<InstalledPlugin, String> {
        let live = self.plugin_path(&meta.id);
        if live.is_file() {
            let dir = self.dir.join(&meta.id);
            let previous = dir.join("plugin.previous");
            fs::copy(&live, &previous)
                .map_err(|e| format!("Could not keep the previous build: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&previous, fs::Permissions::from_mode(0o755));
            }
        }
        self.install(meta)
    }

    /// Restore the executable saved by `install_upgraded`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_previous(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        let dir = self.dir.join(id);
        let previous = dir.join("plugin.previous");
        if !previous.is_file() {
            return Err("No previous build is available for this source.".into());
        }
        let live = self.plugin_path(id);
        let staged = dir.join(format!(".plugin.{}.rollback", std::process::id()));
        fs::copy(&previous, &staged)
            .map_err(|e| format!("Could not stage the previous build: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
        }
        replace_file(&staged, &live)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        let dir = self.dir.join(id);
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .map_err(|e| format!("Could not remove {}: {e}", dir.display()))?;
        }
        Ok(())
    }

    /// Runs one request in a fresh plugin process. Plugins are trusted code; the process boundary
    /// is for isolation and a clean ABI, not a sandbox.
    pub fn call(&self, id: &str, request: &Request) -> Result<Value, String> {
        validate_id(id)?;
        let path = self.plugin_path(id);
        if !path.is_file() {
            return Err(format!("Source {id} is not installed"));
        }
        let payload = serde_json::to_vec(request)
            .map_err(|e| format!("Could not encode plugin request: {e}"))?;
        let mut child = Command::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", path.display()))?;
        if let Some(stdin) = child.stdin.as_mut() {
            stdin
                .write_all(&payload)
                .map_err(|e| format!("Could not send the plugin request: {e}"))?;
        }
        drop(child.stdin.take());
        // Drain both pipes while the plugin runs: a long chapter can exceed the pipe buffer.
        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let stdout_thread = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = stdout_pipe.as_mut() {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        });
        let stderr_thread = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = stderr_pipe.as_mut() {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        });
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() > Duration::from_secs(25) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Plugin {id} timed out"));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => return Err(format!("Plugin {id} did not finish: {e}")),
            }
        }
        let _ = child.wait();
        let stdout =
            String::from_utf8_lossy(&stdout_thread.join().unwrap_or_default()).into_owned();
        let stderr =
            String::from_utf8_lossy(&stderr_thread.join().unwrap_or_default()).into_owned();
        let response: Response = serde_json::from_str(stdout.trim()).map_err(|e| {
            let detail = stderr.trim();
            if detail.is_empty() {
                format!("Plugin {id} returned an invalid response: {e}")
            } else {
                format!("Plugin {id} returned an invalid response: {e} ({detail})")
            }
        })?;
        if !response.ok {
            return Err(response
                .error
                .unwrap_or_else(|| format!("Plugin {id} failed")));
        }
        Ok(response.data)
    }
}

#[cfg(not(target_arch = "wasm32"))]
const BUNDLED_MANIFEST: &str = include_str!("../plugin-repo/plugins.min.json");

/// Offer the release archive's sibling `sources/` executables to a fresh profile. The archive
/// carries the native plugin binaries; the embedded manifest supplies their display metadata.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn seed_bundled_sources_for_profile(
    profile: &mut Profile,
    host: &PluginHost,
) -> (bool, Option<String>) {
    let Some(sources_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join("sources")))
    else {
        return (false, None);
    };
    seed_bundled_sources(profile, host, &sources_dir)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn seed_bundled_sources(
    profile: &mut Profile,
    host: &PluginHost,
    sources_dir: &Path,
) -> (bool, Option<String>) {
    if profile.bundled_sources_seeded || !sources_dir.is_dir() {
        return (false, None);
    }
    let manifest = match parse_manifest(BUNDLED_MANIFEST) {
        Ok(manifest) => manifest,
        Err(error) => {
            return (
                false,
                Some(format!("Bundled source manifest is invalid: {error}")),
            );
        }
    };
    let mut installed = profile.sources.installed().to_vec();
    let mut changed = false;
    let mut errors = Vec::new();
    for meta in manifest {
        let existing = installed.iter().position(|plugin| plugin.id == meta.id);
        if existing.is_some_and(|_| host.plugin_path(&meta.id).is_file()) {
            continue;
        }
        let Some(url) = meta.binary_url() else {
            continue;
        };
        let Some(file_name) = url.rsplit('/').next().filter(|name| !name.is_empty()) else {
            continue;
        };
        let path = sources_dir.join(format!("{file_name}{}", std::env::consts::EXE_SUFFIX));
        let bytes = match fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            _ => continue,
        };
        match host.install_bytes(&meta, &bytes) {
            Ok(plugin) => {
                if let Some(index) = existing {
                    installed.remove(index);
                }
                installed.push(plugin);
                changed = true;
            }
            Err(error) => errors.push(format!("{}: {error}", meta.name)),
        }
    }
    if changed {
        profile.sources.replace_installed(installed);
    }
    let seeded = errors.is_empty();
    if seeded {
        profile.bundled_sources_seeded = true;
    }
    let notice = if seeded {
        None
    } else {
        Some(format!(
            "Could not install bundled sources: {}",
            errors.join(" · ")
        ))
    };
    (changed || seeded, notice)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn replace_file(staged: &Path, live: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        fs::rename(staged, live).map_err(|e| format!("Could not replace {}: {e}", live.display()))
    }
    #[cfg(not(unix))]
    {
        let backup = live.with_extension("old");
        let had_live = live.exists();
        if had_live {
            let _ = fs::remove_file(&backup);
            fs::rename(live, &backup)
                .map_err(|e| format!("Could not move {} aside: {e}", live.display()))?;
        }
        match fs::rename(staged, live) {
            Ok(()) => {
                if had_live {
                    let _ = fs::remove_file(&backup);
                }
                Ok(())
            }
            Err(e) => {
                if had_live {
                    let _ = fs::remove_file(live);
                    let _ = fs::rename(&backup, live);
                }
                Err(format!("Could not replace {}: {e}", live.display()))
            }
        }
    }
}

/// Verify an artifact against the manifest's optional SHA-256.
pub(crate) fn verify_artifact(meta: &PluginMeta, bytes: &[u8]) -> Result<(), String> {
    let Some(expected) = meta.sha256.as_deref() else {
        return Ok(());
    };
    let expected = expected.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("{} has an invalid SHA-256", meta.name));
    }
    use sha2::{Digest, Sha256};
    let actual = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual != expected {
        return Err(format!(
            "{} failed its SHA-256 check (expected {expected}, got {actual})",
            meta.name
        ));
    }
    Ok(())
}

pub fn validate_hosts(hosts: &[String]) -> Result<(), String> {
    if hosts.is_empty() {
        return Err("A web source needs at least one declared host".into());
    }
    for host in hosts {
        let host = host.trim();
        if host.is_empty()
            || host.contains("://")
            || host.contains('/')
            || host.contains(':')
            || host == "*"
            || host.parse::<std::net::IpAddr>().is_ok()
            || host == "localhost"
            || host.ends_with(".localhost")
        {
            return Err(format!("Invalid source host {host:?}"));
        }
        if let Some(suffix) = host.strip_prefix("*.") {
            if suffix.is_empty() || suffix.contains('*') {
                return Err(format!("Invalid source host {host:?}"));
            }
        } else if host.contains('*') {
            return Err(format!("Invalid source host {host:?}"));
        }
    }
    Ok(())
}

pub(crate) fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("Invalid plugin id {id:?}"));
    }
    Ok(())
}

pub fn parse_manifest(body: &str) -> Result<Vec<PluginMeta>, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("Invalid manifest: {e}"))?;
    let list = if value.is_array() {
        value
    } else {
        value
            .get("plugins")
            .cloned()
            .ok_or("Manifest has no plugin list")?
    };
    serde_json::from_value(list).map_err(|e| format!("Invalid plugin entry: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_text(url: &str) -> Result<String, String> {
    if let Some(path) = local_path(url) {
        return fs::read_to_string(&path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()));
    }
    let response = agent()
        .get(url)
        .call()
        .map_err(|e| format!("Could not fetch {url}: {e}"))?;
    response
        .into_string()
        .map_err(|e| format!("Could not read {url}: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    if let Some(path) = local_path(url) {
        return fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()));
    }
    let response = agent()
        .get(url)
        .call()
        .map_err(|e| format!("Could not fetch {url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {url}: {e}"))?;
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn local_path(url: &str) -> Option<PathBuf> {
    if let Some(path) = url.strip_prefix("file://") {
        return Some(PathBuf::from(path));
    }
    if !url.contains("://") && Path::new(url).is_file() {
        return Some(PathBuf::from(url));
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent("Taishan/0.1 (+native source plugins)")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_accepts_an_array_or_a_plugins_object() {
        let array = r#"[{"id":"a","name":"A","abi":1,"binary":"file:///tmp/a"}]"#;
        assert_eq!(parse_manifest(array).unwrap()[0].id, "a");
        let object = r#"{"plugins":[{"id":"b","name":"B","abi":1}]}"#;
        assert_eq!(parse_manifest(object).unwrap()[0].id, "b");
    }

    #[test]
    fn platform_binary_selection_handles_short_arch_names() {
        let meta = PluginMeta {
            id: "x".into(),
            name: "X".into(),
            site: String::new(),
            lang: String::new(),
            version: String::new(),
            abi: 1,
            binary: None,
            binaries: BTreeMap::from([(
                format!("{}-x64", std::env::consts::OS),
                "https://example.com/x".into(),
            )]),
            wasm_abi: 0,
            wasm: None,
            hosts: Vec::new(),
            sha256: None,
        };
        if std::env::consts::ARCH == "x86_64" {
            assert_eq!(meta.binary_url(), Some("https://example.com/x"));
        }
    }

    #[test]
    fn source_links_carry_a_manifest_and_source_id() {
        assert_eq!(
            parse_source_link("https://example.com/plugins.min.json#asura").unwrap(),
            SourceLink {
                manifest: "https://example.com/plugins.min.json".into(),
                id: "asura".into(),
            }
        );
        assert_eq!(
            parse_source_link("https://example.com/plugins.min.json?source=asura").unwrap(),
            SourceLink {
                manifest: "https://example.com/plugins.min.json".into(),
                id: "asura".into(),
            }
        );
        assert_eq!(
            parse_source_link("https://example.com/plugins.min.json?token=x&source=asura").unwrap(),
            SourceLink {
                manifest: "https://example.com/plugins.min.json?token=x".into(),
                id: "asura".into(),
            }
        );
        assert_eq!(
            parse_source_link(
                "taishan://install?url=https%3A%2F%2Fexample.com%2Fplugins.min.json&id=asura"
            )
            .unwrap(),
            SourceLink {
                manifest: "https://example.com/plugins.min.json".into(),
                id: "asura".into(),
            }
        );
    }

    #[test]
    fn source_links_reject_missing_ids_and_unsafe_ids() {
        assert!(parse_source_link("https://example.com/plugins.min.json").is_err());
        assert!(parse_source_link("https://example.com/plugins.min.json#../evil").is_err());
        assert!(parse_source_link("javascript:alert(1)").is_err());
    }

    #[test]
    fn plugin_ids_cannot_escape_the_plugins_folder() {
        assert!(validate_id("../evil").is_err());
        assert!(validate_id("good_source").is_ok());
    }
}

#[cfg(target_arch = "wasm32")]
pub use crate::web_plugins::{PluginHost, fetch_bytes, fetch_text};
