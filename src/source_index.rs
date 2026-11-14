//! The curated source index: a versioned discovery document, separate from repository manifests
//! and from the installed-source catalog.
//!
//! The index is untrusted input. Parsing validates the schema, plugin IDs, source links, and
//! duplicates before anything is cached or shown. It never supplies binary URLs and it never
//! participates in update decisions.

use std::collections::BTreeSet;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::plugins::{SourceLink, parse_source_link, validate_id};

pub const SCHEMA: &str = "taishan.sources.v1";
pub const DEFAULT_INDEX_URL: &str = "https://taishan-sources.pages.dev/sources.min.json";
pub const INDEX_FILE: &str = "source-index.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndexStatus {
    Active,
    Deprecated,
    Broken,
}

impl IndexStatus {
    fn parse(value: &str) -> IndexStatus {
        match value.trim().to_ascii_lowercase().as_str() {
            "active" => IndexStatus::Active,
            "deprecated" => IndexStatus::Deprecated,
            _ => IndexStatus::Broken,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IndexStatus::Active => "Active",
            IndexStatus::Deprecated => "Deprecated",
            IndexStatus::Broken => "Unavailable",
        }
    }

    pub fn installable(self) -> bool {
        matches!(self, IndexStatus::Active | IndexStatus::Deprecated)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub link: SourceLink,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub lang_label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub targets: Vec<String>,
    pub status: IndexStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceIndex {
    pub schema: String,
    pub updated_at: String,
    pub sources: Vec<IndexEntry>,
}

#[derive(Deserialize)]
struct RawIndex {
    schema: Option<String>,
    updated_at: Option<String>,
    sources: Option<Vec<RawEntry>>,
}

#[derive(Deserialize)]
struct RawEntry {
    id: Option<String>,
    name: Option<String>,
    link: Option<String>,
    #[serde(default)]
    site: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    lang_label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    status: Option<String>,
}

impl SourceIndex {
    /// Parses and validates a complete index. Any invalid entry rejects the whole document.
    pub fn parse(body: &str) -> Result<SourceIndex, String> {
        let raw: RawIndex =
            serde_json::from_str(body).map_err(|e| format!("Invalid curated index: {e}"))?;
        let schema = raw.schema.unwrap_or_default();
        if schema != SCHEMA {
            return Err(format!(
                "Unsupported curated index schema {schema:?}; expected {SCHEMA}"
            ));
        }
        let updated_at = raw.updated_at.unwrap_or_default().trim().to_string();
        if updated_at.is_empty() {
            return Err("The curated index is missing updated_at.".into());
        }
        let raw_sources = raw
            .sources
            .ok_or_else(|| "The curated index is missing its source list.".to_string())?;
        if raw_sources.len() > 10_000 {
            return Err("The curated index has too many sources.".into());
        }

        let mut ids = BTreeSet::new();
        let mut links = BTreeSet::new();
        let mut sources = Vec::with_capacity(raw_sources.len());
        for (index, raw) in raw_sources.into_iter().enumerate() {
            let entry = parse_entry(raw, index)?;
            let link_key = format!("{}#{}", entry.link.manifest, entry.link.id);
            if !links.insert(link_key) {
                return Err(format!(
                    "Duplicate source link for {:?} in the curated index.",
                    entry.id
                ));
            }
            if !ids.insert(entry.id.clone()) {
                return Err(format!(
                    "Duplicate source id {:?} in the curated index.",
                    entry.id
                ));
            }
            sources.push(entry);
        }
        Ok(SourceIndex {
            schema,
            updated_at,
            sources,
        })
    }

    pub fn entry(&self, id: &str) -> Option<&IndexEntry> {
        self.sources.iter().find(|entry| entry.id == id)
    }
}

fn parse_entry(raw: RawEntry, index: usize) -> Result<IndexEntry, String> {
    let id = raw.id.unwrap_or_default().trim().to_string();
    validate_id(&id).map_err(|e| format!("Curated index entry {index}: {e}"))?;
    let name = raw.name.unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return Err(format!("Curated index entry {id} is missing its name."));
    }
    let link_text = raw.link.unwrap_or_default().trim().to_string();
    if link_text.is_empty() {
        return Err(format!(
            "Curated index entry {id} is missing its source link."
        ));
    }
    let link = parse_source_link(&link_text)
        .map_err(|e| format!("Curated index entry {id} has an invalid source link: {e}"))?;
    if link.id != id {
        return Err(format!(
            "Curated index entry {id} links to source {:?}.",
            link.id
        ));
    }
    let lang = raw.lang.trim().to_string();
    let mut lang_label = raw.lang_label.trim().to_string();
    if lang_label.is_empty() {
        lang_label = lang.clone();
    }
    let tags = raw
        .tags
        .into_iter()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty())
        .collect();
    let platforms = raw
        .platforms
        .into_iter()
        .map(|platform| platform.trim().to_string())
        .filter(|platform| !platform.is_empty())
        .collect();
    let targets = raw
        .targets
        .into_iter()
        .map(|target| target.trim().to_ascii_lowercase())
        .filter(|target| !target.is_empty())
        .collect();
    let status = raw
        .status
        .as_deref()
        .ok_or_else(|| format!("Curated index entry {id} is missing its status."))?;
    let status = IndexStatus::parse(status);
    Ok(IndexEntry {
        id,
        name,
        link,
        site: raw.site.trim().to_string(),
        lang,
        lang_label,
        description: raw.description.trim().to_string(),
        tags,
        version: raw.version.trim().to_string(),
        platforms,
        targets,
        status,
    })
}

pub fn configured_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web_config::index_url().unwrap_or_else(|| DEFAULT_INDEX_URL.to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("TAISHAN_INDEX_URL")
            .ok()
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| DEFAULT_INDEX_URL.to_string())
    }
}

pub fn fetch(url: &str) -> Result<SourceIndex, String> {
    validate_url(url)?;
    let body = crate::plugins::fetch_text(url)?;
    SourceIndex::parse(&body)
}

fn validate_url(url: &str) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if url.starts_with("file://") || (!url.contains("://") && Path::new(url).is_file()) {
        return Ok(());
    }
    let parsed = Url::parse(url).map_err(|_| "The curated index URL is invalid.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        #[cfg(target_arch = "wasm32")]
        return Err("The curated index URL must use http:// or https://.".into());
        #[cfg(not(target_arch = "wasm32"))]
        return Err("The curated index URL must use http://, https:// or file://.".into());
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct StoredIndex {
    fetched_at: u64,
    #[serde(default)]
    url: String,
    index: SourceIndex,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_cache(path: &Path) -> Option<(SourceIndex, u64, String)> {
    let bytes = fs::read(path).ok()?;
    let stored: StoredIndex = serde_json::from_slice(&bytes).ok()?;
    Some((stored.index, stored.fetched_at, stored.url))
}

#[cfg(target_arch = "wasm32")]
pub fn load_cache(_path: &Path) -> Option<(SourceIndex, u64, String)> {
    let storage = browser_storage()?;
    let text = storage.get_item(INDEX_CACHE_KEY).ok().flatten()?;
    let stored: StoredIndex = serde_json::from_str(&text).ok()?;
    Some((stored.index, stored.fetched_at, stored.url))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_cache(
    path: &Path,
    index: &SourceIndex,
    fetched_at: u64,
    url: &str,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(&StoredIndex {
        fetched_at,
        url: url.to_string(),
        index: index.clone(),
    })
    .map_err(|e| format!("Could not encode the curated index cache: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    crate::plugins::replace_file(&tmp, path)
}

#[cfg(target_arch = "wasm32")]
pub fn save_cache(
    _path: &Path,
    index: &SourceIndex,
    fetched_at: u64,
    url: &str,
) -> Result<(), String> {
    let storage = browser_storage().ok_or("Browser storage is unavailable")?;
    let text = serde_json::to_string(&StoredIndex {
        fetched_at,
        url: url.to_string(),
        index: index.clone(),
    })
    .map_err(|e| format!("Could not encode the curated index cache: {e}"))?;
    storage
        .set_item(INDEX_CACHE_KEY, &text)
        .map_err(|_| "Could not write the curated index cache".to_string())
}

#[cfg(target_arch = "wasm32")]
const INDEX_CACHE_KEY: &str = "taishan.index.v1";

#[cfg(target_arch = "wasm32")]
fn browser_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}
