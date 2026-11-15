//! Publication pipeline for the curated source index.
//!
//! The input is a curated list of source links plus editorial fields. The generator fetches each
//! linked manifest, checks its plugin ID, ABI, and platform binaries, and writes deterministic
//! pretty and compact JSON. The validator re-checks an existing index before deployment.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::plugins::{
    ABI_VERSION, PluginMeta, fetch_bytes, fetch_text, parse_manifest, parse_source_link,
    validate_hosts, validate_id,
};
use crate::source_index::{DEFAULT_INDEX_URL, SCHEMA, SourceIndex};

pub const REQUIRED_PLATFORMS: [&str; 3] = ["linux-x86_64", "macos-aarch64", "windows-x86_64"];
const HEADERS: &str = "/sources.json
  Content-Type: application/json; charset=utf-8
  Cache-Control: public, max-age=300

/sources.min.json
  Content-Type: application/json; charset=utf-8
  Cache-Control: public, max-age=300
";

#[derive(Debug, Deserialize)]
pub struct CuratedInput {
    pub schema: String,
    pub updated_at: String,
    pub sources: Vec<CuratedSource>,
}

#[derive(Debug, Deserialize)]
pub struct CuratedSource {
    pub id: String,
    pub link: String,
    #[serde(default)]
    pub name: String,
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
    #[serde(default = "default_status")]
    pub status: String,
}

fn default_status() -> String {
    "active".into()
}

#[derive(Debug, Serialize)]
struct OutputIndex {
    schema: &'static str,
    updated_at: String,
    sources: Vec<OutputEntry>,
}

#[derive(Debug, Serialize)]
struct OutputEntry {
    id: String,
    name: String,
    link: String,
    site: String,
    lang: String,
    lang_label: String,
    description: String,
    tags: Vec<String>,
    version: String,
    platforms: Vec<String>,
    targets: Vec<String>,
    status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub sources: usize,
}

/// Builds and validates an official index. Every source link must be HTTPS and every linked
/// manifest must publish binaries for all supported platforms.
pub fn build(input_path: &Path, out_dir: &Path) -> Result<Summary, String> {
    let body = fs::read_to_string(input_path)
        .map_err(|e| format!("Could not read {}: {e}", input_path.display()))?;
    let input: CuratedInput = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid curated input {}: {e}", input_path.display()))?;
    if input.schema != SCHEMA {
        return Err(format!(
            "Unsupported curated input schema {:?}; expected {SCHEMA}",
            input.schema
        ));
    }
    let updated_at = input.updated_at.trim().to_string();
    if updated_at.is_empty() {
        return Err("The curated input is missing updated_at.".into());
    }

    let mut ids = BTreeSet::new();
    let mut links = BTreeSet::new();
    let mut entries = Vec::with_capacity(input.sources.len());
    for source in input.sources {
        let entry = build_entry(source)?;
        if !links.insert(entry.link.clone()) {
            return Err(format!("Duplicate source link for {:?}.", entry.id));
        }
        if !ids.insert(entry.id.clone()) {
            return Err(format!("Duplicate source id {:?}.", entry.id));
        }
        entries.push(entry);
    }
    let index = OutputIndex {
        schema: SCHEMA,
        updated_at,
        sources: entries,
    };
    write_output(out_dir, &index)?;
    Ok(Summary {
        sources: index.sources.len(),
    })
}

fn build_entry(source: CuratedSource) -> Result<OutputEntry, String> {
    validate_id(&source.id)?;
    let link = parse_source_link(&source.link)
        .map_err(|e| format!("Source {} has an invalid link: {e}", source.id))?;
    if link.id != source.id {
        return Err(format!(
            "Source {} links to a different plugin id {:?}.",
            source.id, link.id
        ));
    }
    validate_official_manifest_url(&link.manifest)?;
    let manifest = fetch_text(&link.manifest).map_err(|e| format!("Source {}: {e}", source.id))?;
    let plugins = parse_manifest(&manifest).map_err(|e| format!("Source {}: {e}", source.id))?;
    let meta = plugins
        .into_iter()
        .find(|plugin| plugin.id == source.id)
        .ok_or_else(|| format!("Source {} is not in its manifest.", source.id))?;
    let platforms = validate_meta(&source.id, &meta)?;
    let web = validate_wasm_meta(&source.id, &meta)?;
    if web {
        validate_wasm_artifact(&source.id, &meta)?;
    }
    let mut targets = vec!["native".to_string()];
    if web {
        targets.push("web".to_string());
    }
    let status = normalize_status(&source.status)?;

    let name = choose(source.name, &meta.name);
    if name.is_empty() {
        return Err(format!("Source {} has no name.", source.id));
    }
    let site = choose(source.site, &meta.site);
    let lang = choose(source.lang, &meta.lang);
    let mut lang_label = choose(source.lang_label, &lang);
    if lang_label.is_empty() {
        lang_label = lang.clone();
    }
    let tags = source
        .tags
        .into_iter()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    Ok(OutputEntry {
        id: source.id,
        name,
        link: format!("{}#{}", link.manifest, link.id),
        site,
        lang,
        lang_label,
        description: source.description.trim().to_string(),
        tags,
        version: meta.version,
        platforms,
        targets,
        status,
    })
}

fn choose(curated: String, manifest: &str) -> String {
    let curated = curated.trim();
    if curated.is_empty() {
        manifest.trim().to_string()
    } else {
        curated.to_string()
    }
}

fn normalize_status(status: &str) -> Result<String, String> {
    let status = status.trim().to_ascii_lowercase();
    match status.as_str() {
        "" | "active" => Ok("active".into()),
        "deprecated" => Ok("deprecated".into()),
        "broken" => Ok("broken".into()),
        other => Err(format!("Unknown source status {other:?}.")),
    }
}

fn validate_wasm_meta(id: &str, meta: &PluginMeta) -> Result<bool, String> {
    let Some(url) = meta.wasm.as_deref().filter(|url| !url.trim().is_empty()) else {
        return Ok(false);
    };
    if meta.wasm_abi != taishan_plugin_api::WASM_ABI_VERSION {
        return Err(format!(
            "Source {id} needs browser ABI {}, expected 1.",
            meta.wasm_abi
        ));
    }
    validate_official_manifest_url(url)?;
    validate_hosts(&meta.hosts).map_err(|error| format!("Source {id}: {error}"))?;
    Ok(true)
}

fn validate_wasm_artifact(id: &str, meta: &PluginMeta) -> Result<(), String> {
    let url = meta
        .wasm
        .as_deref()
        .ok_or_else(|| format!("Source {id} has no web artifact."))?;
    let bytes = fetch_bytes(url).map_err(|error| format!("Source {id}: {error}"))?;
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
        return Err(format!("Source {id} has an invalid web artifact."));
    }
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(format!("Source {id} web artifact is too large."));
    }
    Ok(())
}

fn validate_meta(id: &str, meta: &PluginMeta) -> Result<Vec<String>, String> {
    if meta.id != id {
        return Err(format!(
            "Manifest returned source {:?}, expected {id:?}.",
            meta.id
        ));
    }
    if meta.abi != ABI_VERSION {
        return Err(format!(
            "Source {id} needs plugin ABI {}, expected {ABI_VERSION}.",
            meta.abi
        ));
    }
    if meta.binaries.is_empty() {
        return Err(format!(
            "Source {id} has no platform binaries; official sources need {}.",
            REQUIRED_PLATFORMS.join(", ")
        ));
    }
    for platform in REQUIRED_PLATFORMS {
        let url = binary_for(meta, platform).ok_or_else(|| {
            format!(
                "Source {id} is missing a binary for {platform}; official sources need {}.",
                REQUIRED_PLATFORMS.join(", ")
            )
        })?;
        validate_binary_url(id, platform, url)?;
    }
    Ok(REQUIRED_PLATFORMS.iter().map(|p| p.to_string()).collect())
}

fn binary_for<'a>(meta: &'a PluginMeta, platform: &str) -> Option<&'a str> {
    let alias = match platform {
        "linux-x86_64" => Some("linux-x64"),
        "macos-aarch64" => Some("macos-arm64"),
        "windows-x86_64" => Some("windows-x64"),
        _ => None,
    };
    meta.binaries
        .get(platform)
        .or_else(|| alias.and_then(|alias| meta.binaries.get(alias)))
        .map(String::as_str)
        .filter(|url| !url.trim().is_empty())
}

fn validate_binary_url(id: &str, platform: &str, url: &str) -> Result<(), String> {
    let parsed = Url::parse(url)
        .map_err(|_| format!("Source {id} has an invalid {platform} binary URL."))?;
    if parsed.scheme() != "https" {
        return Err(format!(
            "Source {id} has a non-HTTPS {platform} binary URL."
        ));
    }
    reject_local_host(id, &parsed, "binary")?;
    Ok(())
}

fn validate_official_manifest_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|_| "The source manifest URL is invalid.".to_string())?;
    if parsed.scheme() != "https" {
        return Err("Official source links must use HTTPS.".into());
    }
    reject_local_host("source", &parsed, "manifest")?;
    Ok(())
}

fn reject_local_host(id: &str, url: &Url, kind: &str) -> Result<(), String> {
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || host == "::1"
    {
        return Err(format!(
            "Source {id} has a local {kind} URL; official sources must be public."
        ));
    }
    Ok(())
}

/// Validates an existing generated index, including the linked manifests and binaries.
pub fn check(index_path: &Path) -> Result<Summary, String> {
    let body = fs::read_to_string(index_path)
        .map_err(|e| format!("Could not read {}: {e}", index_path.display()))?;
    check_body(&body)
}

/// Fetches the deployed index and runs the same validation as `check`.
pub fn smoke(url: &str) -> Result<Summary, String> {
    let body = fetch_text(url).map_err(|e| format!("Could not fetch {url}: {e}"))?;
    check_body(&body)
}

fn check_body(body: &str) -> Result<Summary, String> {
    let index = SourceIndex::parse(body)?;
    for entry in &index.sources {
        validate_official_manifest_url(&entry.link.manifest)?;
        let manifest =
            fetch_text(&entry.link.manifest).map_err(|e| format!("Source {}: {e}", entry.id))?;
        let plugins = parse_manifest(&manifest).map_err(|e| format!("Source {}: {e}", entry.id))?;
        let meta = plugins
            .into_iter()
            .find(|plugin| plugin.id == entry.id)
            .ok_or_else(|| format!("Source {} is not in its manifest.", entry.id))?;
        let platforms = validate_meta(&entry.id, &meta)?;
        let web = validate_wasm_meta(&entry.id, &meta)?;
        if web {
            validate_wasm_artifact(&entry.id, &meta)?;
        }
        if entry.targets.iter().any(|target| target == "web") && !web {
            return Err(format!(
                "Source {} is marked web but its manifest has no web build.",
                entry.id
            ));
        }
        if !entry.version.is_empty() && entry.version != meta.version {
            return Err(format!(
                "Source {} has version {}, but its manifest has {}.",
                entry.id, entry.version, meta.version
            ));
        }
        if entry.platforms != platforms {
            return Err(format!(
                "Source {} platform snapshot does not match its manifest.",
                entry.id
            ));
        }
    }
    Ok(Summary {
        sources: index.sources.len(),
    })
}

/// The production URL used by the deployment smoke check.
pub fn production_url() -> &'static str {
    DEFAULT_INDEX_URL
}

fn write_output(out_dir: &Path, index: &OutputIndex) -> Result<(), String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Could not create {}: {e}", out_dir.display()))?;
    let pretty = serde_json::to_string_pretty(index)
        .map_err(|e| format!("Could not encode sources.json: {e}"))?;
    let compact = serde_json::to_string(index)
        .map_err(|e| format!("Could not encode sources.min.json: {e}"))?;
    fs::write(out_dir.join("sources.json"), format!("{pretty}\n"))
        .map_err(|e| format!("Could not write sources.json: {e}"))?;
    fs::write(out_dir.join("sources.min.json"), format!("{compact}\n"))
        .map_err(|e| format!("Could not write sources.min.json: {e}"))?;
    fs::write(out_dir.join("_headers"), HEADERS)
        .map_err(|e| format!("Could not write _headers: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn meta() -> PluginMeta {
        PluginMeta {
            id: "fixture".into(),
            name: "Fixture".into(),
            site: "https://example.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: ABI_VERSION,
            binary: None,
            binaries: BTreeMap::from([
                ("linux-x86_64".into(), "https://example.com/linux".into()),
                ("macos-aarch64".into(), "https://example.com/mac".into()),
                (
                    "windows-x86_64".into(),
                    "https://example.com/windows".into(),
                ),
            ]),
            wasm_abi: 0,
            wasm: None,
            hosts: Vec::new(),
            sha256: None,
        }
    }

    #[test]
    fn official_links_must_be_https_and_public() {
        assert!(validate_official_manifest_url("https://example.com/plugins.min.json").is_ok());
        assert!(validate_official_manifest_url("http://example.com/plugins.min.json").is_err());
        assert!(validate_official_manifest_url("file:///tmp/plugins.min.json").is_err());
        assert!(validate_official_manifest_url("https://localhost/plugins.min.json").is_err());
        assert!(validate_official_manifest_url("https://127.0.0.1/plugins.min.json").is_err());
    }

    #[test]
    fn web_target_requires_abi_hosts_and_https() {
        let mut meta = meta();
        meta.wasm_abi = 1;
        meta.wasm = Some("https://example.com/source.wasm".into());
        meta.hosts = vec!["example.com".into(), "*.example.com".into()];
        assert!(validate_wasm_meta("fixture", &meta).unwrap());

        let mut bad = meta.clone();
        bad.wasm_abi = 2;
        assert!(validate_wasm_meta("fixture", &bad).is_err());

        let mut local = meta.clone();
        local.wasm = Some("https://localhost/source.wasm".into());
        assert!(validate_wasm_meta("fixture", &local).is_err());

        let mut no_hosts = meta;
        no_hosts.hosts.clear();
        assert!(validate_wasm_meta("fixture", &no_hosts).is_err());
    }

    #[test]
    fn official_sources_need_all_supported_platforms() {
        let meta = meta();
        assert_eq!(validate_meta("fixture", &meta).unwrap(), REQUIRED_PLATFORMS);

        let mut missing = meta.clone();
        missing.binaries.remove("macos-aarch64");
        assert!(validate_meta("fixture", &missing).is_err());

        let mut local = meta;
        local
            .binaries
            .insert("linux-x86_64".into(), "http://127.0.0.1/plugin".into());
        assert!(validate_meta("fixture", &local).is_err());
    }
}
