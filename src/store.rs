//! Local-first persistence. Everything Taishan knows lives in one JSON file in the app's data
//! folder, so the reader keeps working with the sync server down and picks up where it left off.

use std::cell::Cell;
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize};

use crate::net::DEFAULT_SYNC_URL;
use crate::reader_prefs::ReaderPrefs;
use crate::reading::{Progress, ReadChapters};
use crate::shelf::Shelf;
use crate::source_catalog::SourceCatalog;

pub const APP_ID: &str = "dev.taishan.reader";
pub const PROFILE_FILE: &str = "profile.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryView {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySort {
    #[default]
    Added,
    Title,
    Unread,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryFilter {
    #[default]
    All,
    Unread,
    Reading,
    Finished,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Light,
    #[default]
    Dark,
}

impl ThemeMode {
    pub fn resolve(self, system_dark: bool) -> bool {
        match self {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceSort {
    #[default]
    Source,
    Title,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceFilter {
    #[default]
    All,
    InLibrary,
    NotInLibrary,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourcePrefs {
    #[serde(default)]
    pub latest: bool,
    #[serde(default)]
    pub sort: SourceSort,
    #[serde(default)]
    pub filter: SourceFilter,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceChapterRef {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub page: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceRef {
    pub key: String,
    pub plugin_id: String,
    pub path: String,
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub chapters: Vec<SourceChapterRef>,
    /// Chapter indices the reader has opened. Local to this device, like the cached chapter list.
    #[serde(default)]
    pub read_chapters: ReadChapters,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub total_pages: u32,
    #[serde(default)]
    pub updated_at: u64,
    /// Number of chapters the source last reported. The chapter list itself stays local; this is
    /// enough to render the shelf badge and to sync a useful card before the source is refreshed.
    #[serde(default)]
    pub chapter_count: usize,
    /// Explicit shelf membership. Older profiles omit this field, so cached source refs from
    /// before this build load as not in the library.
    #[serde(default)]
    pub in_library: bool,
    #[serde(default)]
    pub added_at: u64,
    /// Last explicit add or remove. Zero on profiles written before shelf sync existed.
    #[serde(default)]
    pub library_updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default = "default_server")]
    pub server: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default = "default_dark")]
    pub dark: bool,
    /// Whether the reader has chosen a theme. Before the first choice, Taishan starts dark.
    #[serde(default)]
    pub theme_set: bool,
    /// Missing on profiles written before theme modes existed; `theme_set`/`dark` migrate it.
    #[serde(default)]
    pub theme_mode: Option<ThemeMode>,
    #[serde(default = "default_font_scale", deserialize_with = "load_font_scale")]
    pub font_scale: f32,
    /// Device-local reading preferences. Missing on profiles written before typography controls
    /// existed, so it loads as the standard page.
    #[serde(default)]
    pub reader_prefs: ReaderPrefs,
    #[serde(default)]
    pub progress: BTreeMap<String, Progress>,
    #[serde(default)]
    pub last_sync_at: Option<u64>,
    #[serde(default)]
    pub last_sync_device: Option<String>,
    #[serde(default, flatten)]
    pub(crate) sources: SourceCatalog,
    #[serde(default, flatten)]
    pub(crate) shelf: Shelf,
    #[serde(default)]
    pub source_prefs: BTreeMap<String, SourcePrefs>,
    /// Whether the release-archive `sources/` directory has been offered to this profile.
    /// Seeding runs once so a source the user later removes is not reinstalled.
    #[serde(default)]
    pub bundled_sources_seeded: bool,
    #[serde(default)]
    schema: u32,
}

fn default_server() -> String {
    crate::net::default_sync_url()
}

fn default_font_scale() -> f32 {
    1.0
}

/// Text size is persisted as a percentage but clamped to the reader's usable range. A wrong JSON
/// type falls back to the default rather than making the whole profile unreadable.
fn load_font_scale<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_f64()
        .filter(|value| value.is_finite())
        .map_or_else(default_font_scale, |value| value as f32)
        .clamp(0.85, 1.45))
}

fn default_dark() -> bool {
    true
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            username: None,
            token: None,
            server: default_server(),
            device_id: String::new(),
            device_name: String::new(),
            dark: true,
            theme_set: false,
            theme_mode: None,
            font_scale: 1.0,
            reader_prefs: ReaderPrefs::default(),
            progress: BTreeMap::new(),
            last_sync_at: None,
            last_sync_device: None,
            sources: SourceCatalog::default(),
            shelf: Shelf::default(),
            source_prefs: BTreeMap::new(),
            bundled_sources_seeded: false,
            schema: 0,
        }
    }
}

impl Profile {
    fn ensure_identity(&mut self) -> bool {
        let mut changed = false;
        if self.device_id.is_empty() {
            self.device_id = random_hex(8);
            changed = true;
        }
        if self.device_name.is_empty() {
            self.device_name = device_name();
            changed = true;
        }
        let font_scale = if self.font_scale.is_finite() {
            self.font_scale.clamp(0.85, 1.45)
        } else {
            default_font_scale()
        };
        if !self.font_scale.is_finite() || (font_scale - self.font_scale).abs() > 0.000_1 {
            self.font_scale = font_scale;
            changed = true;
        }
        if self.server.trim().is_empty() {
            self.server = DEFAULT_SYNC_URL.to_string();
            changed = true;
        }
        if self.theme_mode.is_none() {
            self.theme_mode = Some(if self.theme_set && !self.dark {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            });
            changed = true;
        }
        changed
    }

    /// Repair a loaded profile in one pass. Returns whether the persisted form changed.
    fn repair(&mut self) -> bool {
        let mut changed = self.remove_seeded_data();
        if !self.theme_set && !self.dark {
            self.dark = true;
            changed = true;
        }
        changed |= self.ensure_identity();
        changed |= self.shelf.repair();
        if self.schema < SCHEMA_VERSION {
            self.schema = SCHEMA_VERSION;
            changed = true;
        }
        changed
    }

    pub fn theme_mode(&self) -> ThemeMode {
        self.theme_mode.unwrap_or(if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        })
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = Some(mode);
        self.theme_set = true;
        self.dark = mode.resolve(self.dark);
    }

    pub fn signed_in(&self) -> bool {
        self.username.is_some() && self.token.is_some()
    }

    /// Idempotent legacy cleanup: removes the old bundled catalogue, demo source and
    /// screenshot-session data left by earlier builds. Safe to run on every load; returns whether
    /// anything changed so the caller can persist immediately.
    pub fn remove_seeded_data(&mut self) -> bool {
        let mut changed = false;
        for id in ["lantern", "signal", "tea"] {
            changed |= self.progress.remove(id).is_some();
        }
        let progress = self.progress.len();
        self.progress
            .retain(|id, _| !id.starts_with("demo@") && !id.starts_with("demo-"));
        changed |= progress != self.progress.len();

        let refs = self.source_refs.len();
        self.source_refs
            .retain(|_, value| value.plugin_id != "demo" && !value.key.starts_with("demo@"));
        changed |= refs != self.source_refs.len();

        changed |= self.sources.forget_seeded();

        if self.token.as_deref() == Some("demo-token") {
            self.username = None;
            self.token = None;
            self.last_sync_at = None;
            self.last_sync_device = None;
            changed = true;
        }
        changed
    }
}

impl std::ops::Deref for Profile {
    type Target = Shelf;

    fn deref(&self) -> &Shelf {
        &self.shelf
    }
}

impl std::ops::DerefMut for Profile {
    fn deref_mut(&mut self) -> &mut Shelf {
        &mut self.shelf
    }
}

pub struct Loaded {
    pub profile: Profile,
    pub notice: Option<String>,
}

pub struct Store {
    dir: PathBuf,
    refuse_save: Cell<bool>,
}

impl Store {
    /// `TAISHAN_DATA_DIR` wins. Headless renders get a throwaway profile so a screenshot or
    /// script can never overwrite a real account, token or reading position.
    pub fn from_env() -> Store {
        #[cfg(target_arch = "wasm32")]
        {
            return Self {
                dir: PathBuf::from("browser"),
                refuse_save: Cell::new(false),
            };
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(dir) = std::env::var_os("TAISHAN_DATA_DIR") {
                return Self {
                    dir: PathBuf::from(dir),
                    refuse_save: Cell::new(false),
                };
            }
            if headless() {
                return Self {
                    dir: std::env::temp_dir()
                        .join(format!("{APP_ID}-headless-{}", std::process::id())),
                    refuse_save: Cell::new(false),
                };
            }
            let dir = rune::dirs::AppDirs::new(APP_ID)
                .map(|d| d.data().to_path_buf())
                .unwrap_or_else(|| std::env::temp_dir().join(APP_ID));
            Self {
                dir,
                refuse_save: Cell::new(false),
            }
        }
    }

    pub fn at(dir: impl AsRef<Path>) -> Store {
        Self {
            dir: dir.as_ref().to_path_buf(),
            refuse_save: Cell::new(false),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(PROFILE_FILE)
    }

    /// Reads the profile. A missing file is a fresh device; an unreadable one is moved aside
    /// rather than overwritten, so a bad write never silently eats someone's reading history.
    pub fn load(&self) -> Loaded {
        #[cfg(target_arch = "wasm32")]
        {
            let Some(storage) = browser_storage() else {
                return self.finish(
                    Profile::default(),
                    Some("Browser storage is unavailable".into()),
                );
            };
            return match storage.get_item(PROFILE_KEY) {
                Ok(Some(text)) => match serde_json::from_str::<Profile>(&text) {
                    Ok(profile) => self.finish(profile, None),
                    Err(e) => {
                        let aside = format!("{PROFILE_KEY}.corrupt.{}", now_ms());
                        let _ = storage.set_item(&aside, &text);
                        self.finish(
                            Profile::default(),
                            Some(format!(
                                "Stored settings were unreadable ({e}); keeping a copy in {aside}"
                            )),
                        )
                    }
                },
                Ok(None) => self.finish(Profile::default(), None),
                Err(_) => self.finish(
                    Profile::default(),
                    Some("Could not read browser settings".into()),
                ),
            };
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.path();
            match fs::read(&path) {
                Ok(bytes) => match serde_json::from_slice::<Profile>(&bytes) {
                    Ok(profile) => self.finish(profile, None),
                    Err(e) => {
                        let aside = path.with_extension(format!("corrupt-{}", now_ms()));
                        let _ = fs::rename(&path, &aside);
                        self.finish(
                            Profile::default(),
                            Some(format!(
                                "Stored settings were unreadable ({e}); keeping a copy at {}",
                                aside.display()
                            )),
                        )
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    self.finish(Profile::default(), None)
                }
                Err(e) => self.finish(
                    Profile::default(),
                    Some(format!("Could not read {}: {e}", path.display())),
                ),
            }
        }
    }

    fn finish(&self, mut profile: Profile, notice: Option<String>) -> Loaded {
        if profile.schema > SCHEMA_VERSION {
            self.refuse_save.set(true);
            return Loaded {
                profile,
                notice: Some(
                    "This profile was written by a newer Taishan build; it will not be overwritten."
                        .into(),
                ),
            };
        }
        if profile.repair()
            && let Err(e) = self.save(&profile)
        {
            // A failed migration save would otherwise be invisible: the profile is usable for
            // this run but the next launch would repair it again from the old file.
            let notice = match notice {
                Some(existing) => format!("{existing} Could not save upgraded settings: {e}"),
                None => format!("Could not save upgraded settings: {e}"),
            };
            return Loaded {
                profile,
                notice: Some(notice),
            };
        }
        Loaded { profile, notice }
    }

    pub fn save(&self, profile: &Profile) -> Result<(), String> {
        if self.refuse_save.get() {
            return Err(
                "This profile was written by a newer Taishan build; it will not be overwritten."
                    .into(),
            );
        }
        let bytes = serde_json::to_vec_pretty(profile)
            .map_err(|e| format!("Could not encode settings: {e}"))?;
        #[cfg(target_arch = "wasm32")]
        {
            let Some(storage) = browser_storage() else {
                return Err("Browser storage is unavailable".into());
            };
            let text =
                String::from_utf8(bytes).map_err(|e| format!("Could not encode settings: {e}"))?;
            storage
                .set_item(PROFILE_KEY, &text)
                .map_err(|_| "Could not write browser settings".to_string())?;
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            fs::create_dir_all(&self.dir)
                .map_err(|e| format!("Could not create {}: {e}", self.dir.display()))?;
            let path = self.path();
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, bytes)
                .map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
            if let Err(e) = fs::rename(&tmp, &path) {
                let _ = fs::remove_file(&path);
                fs::rename(&tmp, &path)
                    .map_err(|_| format!("Could not replace {}: {e}", path.display()))?;
            }
            Ok(())
        }
    }
}

pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }
}

/// Cryptographic randomness, or an error explaining why it is unavailable.
///
/// Auth material (salts, bearer tokens) must use this: [`random_hex`]'s fallback is only safe for
/// non-secret local identifiers such as a device id.
pub fn try_random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("System entropy is unavailable: {e}"))?;
    Ok(hex(&buf))
}

pub fn random_hex(bytes: usize) -> String {
    if let Ok(value) = try_random_hex(bytes) {
        return value;
    }
    // A machine without an entropy source can still get a stable-enough id for local files.
    // Never use this fallback for secrets: use [`try_random_hex`] instead.
    let mut seed = format!(
        "{}-{}-{}",
        now_ms(),
        std::process::id(),
        std::thread::current().name().unwrap_or("main")
    );
    for _ in 0..bytes {
        seed = blake3::hash(seed.as_bytes()).to_hex().to_string();
    }
    seed[..bytes * 2].to_string()
}

pub fn unhex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(value.len() / 2);
    for i in (0..value.len()).step_by(2) {
        out.push(u8::from_str_radix(&value[i..i + 2], 16).ok()?);
    }
    Some(out)
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0xf) as usize] as char);
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn headless() -> bool {
    std::env::args().skip(1).any(|arg| {
        matches!(
            arg.as_str(),
            "--scene" | "--snap" | "--tree" | "--script" | "--list-scenes"
        )
    })
}

fn device_name() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        return "This device".to_string();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("TAISHAN_DEVICE_NAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("HOSTNAME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                std::env::var("COMPUTERNAME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "This device".to_string())
    }
}

#[cfg(target_arch = "wasm32")]
const PROFILE_KEY: &str = "taishan.profile.v1";

#[cfg(target_arch = "wasm32")]
fn browser_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}
