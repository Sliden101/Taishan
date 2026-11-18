//! Taishan: a web-serial reader with accounts and cross-device shelf and progress, drawn with
//! Rune.
//!
//! Local-first: reading position, shelf, and preferences live in one JSON file and work offline.
//! Signing in adds `taishan-sync` (`src/server.rs`), which merges progress rows and shelf rows
//! last-write-wins, so another device has the same stories and the same place in them.

#[cfg(not(target_arch = "wasm32"))]
pub mod catalog;
mod covers;
pub mod net;
pub mod plugins;
mod prelude;
mod progress;
mod screens;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
pub mod source_index;
pub mod store;
mod ui;
#[cfg(target_arch = "wasm32")]
mod web_config;
#[cfg(target_arch = "wasm32")]
mod web_kdf;
#[cfg(target_arch = "wasm32")]
mod web_plugins;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use rune::{
    AppSpec, Cx, El, Key, KeyEvent, Latest, Live, ScrollPos, TextEdit, Tx, WheelEvent, col,
};

use serde_json::Value;
use taishan_plugin_api::{
    ChapterItem, NovelItem, Request as PluginRequest, SourceNovel, SourcePage,
};

use crate::covers::CoverCache;
use crate::net::{Api, LibraryRow, ProgressRow, SyncReply, normalize_base};
use crate::plugins::{
    InstalledPlugin, ManifestResult, PluginHost, PluginMeta, PluginTarget, PluginVersion,
    SourceLink, parse_source_link, version_is_newer,
};
use crate::progress::ago;
use crate::screens::{auth_screen, shell, source_reader};
use crate::source_index::SourceIndex;
use crate::store::{Profile, Progress, SourceChapterRef, SourceRef, Store, ThemeMode, now_ms};
use crate::ui::paint;

/// A wasm heap above this is under pressure: shed caches before the hard ceiling fails the tab.
const WASM_SOFT_LIMIT_BYTES: usize = 128 * 1024 * 1024;

fn over_memory_soft_limit(bytes: usize) -> bool {
    bytes > WASM_SOFT_LIMIT_BYTES
}

/// Covers are the first cache to shed, but never the shelf's visible covers. A `Library` frame
/// keeps them; elsewhere a 16 MiB growth step earns one shed, not a wipe on every poll.
fn should_shed_covers(bytes: usize, last_shed: usize, screen: Screen) -> bool {
    screen != Screen::Library && bytes > last_shed.saturating_add(16 * 1024 * 1024)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Auth,
    Library,
    Account,
    Settings,
    Discover,
    SourceBrowse,
    SourceNovel,
    SourceReader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    SignIn,
    Create,
}

#[derive(Clone, Debug)]
pub enum SyncState {
    Local,
    SigningIn,
    Syncing,
    Synced { at: u64 },
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Auth,
    Sync,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PluginPending {
    Manifest,
    SourceLink,
    Install,
    Update,
    Popular,
    Search,
    Novel,
    Page,
    Chapter,
}

struct PluginEvent {
    tag: PluginPending,
    result: Result<Value, String>,
}

#[derive(Clone, Default)]
struct CuratedInstallSnapshot {
    repositories: Vec<String>,
    plugin_catalog: Vec<PluginMeta>,
    plugin_origins: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
struct SourceNovelView {
    meta: SourceNovel,
    chapters: Vec<ChapterItem>,
    page: u32,
    total_pages: u32,
    key: String,
    /// The source this view came from. Kept next to the story so cover loading does not depend on
    /// `source.plugin` still being set when the screen is built.
    plugin_id: String,
}

#[derive(Clone, Debug)]
struct SourceReaderView {
    key: String,
    novel_title: String,
    chapter_index: usize,
    chapter_title: String,
    /// The chapter's normalized text, stored once. `ranges` are its paragraphs.
    text: String,
    ranges: Vec<std::ops::Range<usize>>,
}

impl SourceReaderView {
    fn from_text(
        key: String,
        novel_title: String,
        chapter_index: usize,
        chapter_title: String,
        text: &str,
    ) -> Self {
        let mut reader = Self {
            key,
            novel_title,
            chapter_index,
            chapter_title,
            text: String::new(),
            ranges: Vec::new(),
        };
        reader.set_text(text);
        reader
    }

    fn set_text(&mut self, text: &str) {
        self.text.clear();
        self.ranges.clear();
        for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            let start = self.text.len();
            self.text.push_str(paragraph);
            self.ranges.push(start..self.text.len());
        }
    }

    fn set_paragraphs(&mut self, paragraphs: Vec<String>) {
        let text = paragraphs.join("\n\n");
        self.set_text(&text);
    }

    fn paragraph_count(&self) -> usize {
        self.ranges.len()
    }

    fn paragraph(&self, index: usize) -> &str {
        self.ranges
            .get(index)
            .and_then(|range| self.text.get(range.clone()))
            .unwrap_or("")
    }
}

#[derive(Default)]
struct SourceState {
    plugin: Option<InstalledPlugin>,
    browse: Vec<NovelItem>,
    query: TextEdit,
    chapter_query: TextEdit,
    page: u32,
    latest: bool,
    loading: bool,
    error: Option<String>,
    novel: Option<SourceNovelView>,
    reader: Option<SourceReaderView>,
    pending_chapter: Option<usize>,
    pending_page: Option<u32>,
    origin: Option<Screen>,
}

struct AuthForm {
    username: TextEdit,
    password: TextEdit,
    server: TextEdit,
    error: Option<String>,
}

impl AuthForm {
    fn new(server: &str) -> Self {
        Self {
            username: TextEdit::new(""),
            password: TextEdit::new("").secure(),
            server: TextEdit::new(server),
            error: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct ScrollKinetics {
    key: String,
    offset: f32,
    max: f32,
    velocity: f32,
    last_wheel: f64,
    coasting: bool,
}

impl ScrollKinetics {
    fn track(&mut self, key: &str, at: ScrollPos) {
        // A new screen's viewport owns the motion; never carry a coast into it.
        if !self.key.is_empty() && self.key != key {
            self.coasting = false;
            self.velocity = 0.0;
        }
        self.key = key.to_string();
        self.offset = at.offset[1];
        self.max = at.max[1];
    }

    fn stop(&mut self) {
        self.coasting = false;
        self.velocity = 0.0;
    }
}

pub struct State {
    pub screen: Screen,
    pub profile: Profile,
    pub auth_mode: AuthMode,
    auth: AuthForm,
    auth_advanced: bool,
    store: Store,
    sync: Latest<Result<SyncReply, String>>,
    pending: Option<Pending>,
    pub sync_state: SyncState,
    pub notice: Option<String>,
    scroll_frac: Rc<Cell<f32>>,
    scroll: Rc<RefCell<ScrollKinetics>>,
    want_y: Rc<Cell<Option<f32>>>,
    restore: Rc<Cell<Option<f32>>>,
    reader_restoring: Rc<Cell<bool>>,
    reader_chrome_hidden: Rc<Cell<bool>>,
    reader_last_offset: Rc<Cell<f32>>,
    reader_visible_start: Rc<Cell<usize>>,
    reader_anchor_target: Rc<Cell<Option<usize>>>,
    reader_last_scroll: Rc<Cell<f64>>,
    reader_save_now: Rc<Cell<bool>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    memory_shed_bytes: usize,
    progress: Live<f32>,
    last_saved_frac: f32,
    plugin_host: PluginHost,
    plugin_catalog: Vec<PluginMeta>,
    plugin_origins: BTreeMap<String, String>,
    plugin_job: Latest<PluginEvent>,
    update_job: Latest<PluginEvent>,
    link_job: Latest<PluginEvent>,
    source_index: Option<SourceIndex>,
    source_index_fetched_at: u64,
    source_index_fetched_url: String,
    source_index_loading: bool,
    source_index_error: Option<String>,
    source_index_url: String,
    source_index_path: PathBuf,
    source_index_job: Latest<Result<SourceIndex, String>>,
    plugin_pending: Option<PluginPending>,
    updating: Option<String>,
    pending_source_link: Option<SourceLink>,
    curated_install: Option<CuratedInstallSnapshot>,
    discover_repo: TextEdit,
    discover_link: TextEdit,
    library_query: TextEdit,
    covers: RefCell<CoverCache>,
    source: SourceState,
}

impl State {
    pub fn new(store: Store, server: Option<String>) -> State {
        let (mut profile, warning) = store.load();
        let theme_mode_missing = profile.theme_mode.is_none();
        profile.ensure_identity();
        let removed_seeded = profile.remove_seeded_data();
        let mut dirty = removed_seeded || theme_mode_missing;
        // Older profiles predate shelf sync and the cached chapter count. Give existing members a
        // stable membership timestamp (old enough to lose to a later remote removal) and derive
        // the count from whatever chapter list is already cached.
        for reference in profile.source_refs.values_mut() {
            if reference.chapter_count == 0 && !reference.chapters.is_empty() {
                reference.chapter_count = reference.chapters.len();
                dirty = true;
            }
            if reference.in_library && reference.library_updated_at == 0 {
                reference.library_updated_at = reference.added_at.max(reference.updated_at).max(1);
                dirty = true;
            }
        }
        // Read state is local and newer than the progress row. Seed it from an older profile's
        // last-read chapter so unread badges do not jump when this build first opens the shelf.
        let progress = profile.progress.clone();
        for reference in profile.source_refs.values_mut() {
            if reference.read_chapters.is_empty()
                && let Some(progress) = progress.get(&reference.key)
            {
                let total = reference.chapter_count.max(reference.chapters.len()).max(1);
                reference
                    .read_chapters
                    .extend(0..=progress.chapter.min(total - 1));
                dirty = true;
            }
        }
        if dirty {
            let _ = store.save(&profile);
        }
        if let Some(server) = server {
            profile.server = server;
        }
        if !profile.theme_set {
            profile.dark = true;
        }
        // Drop cover values that could never render (relative paths, `data:` badges, placeholders)
        // so an imported or older profile cannot pin a broken cover forever.
        for reference in profile.source_refs.values_mut() {
            reference.cover = crate::covers::sanitize_cover(reference.cover.as_deref());
        }
        let auth = AuthForm::new(&profile.server);
        let sync_state = if profile.signed_in() {
            SyncState::Syncing
        } else {
            SyncState::Local
        };
        // The shelf is the front door. Signing in is an upgrade, not a gate.
        let screen = Screen::Library;
        let plugin_host = PluginHost::new(store_plugins_dir(&store));
        if removed_seeded {
            let _ = plugin_host.remove("demo");
        }
        let source_index_path = store.dir().join(source_index::INDEX_FILE);
        let (source_index, source_index_fetched_at, source_index_fetched_url) =
            source_index::load_cache(&source_index_path).map_or_else(
                || (None, 0, String::new()),
                |(index, fetched_at, url)| (Some(index), fetched_at, url),
            );
        let source_index_url = source_index::configured_url();
        let state = State {
            screen,
            profile,
            auth_mode: AuthMode::SignIn,
            auth,
            auth_advanced: false,
            store,
            sync: Latest::default(),
            pending: None,
            sync_state,
            notice: warning,
            scroll_frac: Rc::new(Cell::new(0.0)),
            scroll: Rc::new(RefCell::new(ScrollKinetics::default())),
            want_y: Rc::new(Cell::new(None)),
            restore: Rc::new(Cell::new(None)),
            reader_restoring: Rc::new(Cell::new(false)),
            reader_chrome_hidden: Rc::new(Cell::new(false)),
            reader_last_offset: Rc::new(Cell::new(0.0)),
            reader_visible_start: Rc::new(Cell::new(0)),
            reader_anchor_target: Rc::new(Cell::new(None)),
            reader_last_scroll: Rc::new(Cell::new(0.0)),
            reader_save_now: Rc::new(Cell::new(false)),
            memory_shed_bytes: 0,
            progress: Live::new(0.0),
            last_saved_frac: -1.0,
            plugin_host,
            plugin_catalog: Vec::new(),
            plugin_origins: BTreeMap::new(),
            plugin_job: Latest::default(),
            update_job: Latest::default(),
            link_job: Latest::default(),
            source_index,
            source_index_fetched_at,
            source_index_fetched_url,
            source_index_loading: false,
            source_index_error: None,
            source_index_url,
            source_index_path,
            source_index_job: Latest::default(),
            plugin_pending: None,
            updating: None,
            pending_source_link: None,
            curated_install: None,
            discover_repo: TextEdit::new(""),
            discover_link: TextEdit::new(""),
            library_query: TextEdit::new(""),
            covers: RefCell::new(CoverCache::default()),
            source: SourceState {
                page: 1,
                ..SourceState::default()
            },
        };
        state.plugin_host.set_installed(&state.profile.plugins);
        state
            .plugin_host
            .set_session(&state.profile.server, state.profile.token.as_deref());
        state
    }

    /// Point-precise wheel scrolling with a short native-feeling coast after the gesture stops.
    /// Rune already coasts on macOS through the system's momentum events and applies notched
    /// mouse-wheel steps 1:1 everywhere else. Supplying momentum for those steps made one notch
    /// travel much farther than the platform's own scroll, so the app only synthesizes a coast
    /// for small, precise trackpad deltas off macOS. Browser wheel events are pixel-precise even
    /// for a notched mouse, so a large precise delta is treated as a notch too.
    fn kinetic_wheel(&mut self, key: &str, ev: WheelEvent, tx: &mut Tx) -> bool {
        let notched = !ev.precise || ev.dy.abs() >= 40.0;
        if cfg!(target_os = "macos")
            || ev.momentum
            || notched
            || ev.dy == 0.0
            || !ev.dy.is_finite()
            || ev.mods.cmd
            || ev.mods.ctrl
            || ev.mods.alt
            || ev.mods.shift
            || ev.dx.abs() > ev.dy.abs()
        {
            return false;
        }
        let now = now_ms() as f64;
        let mut k = self.scroll.borrow_mut();
        if k.key != key {
            k.stop();
            k.key = key.to_string();
            k.last_wheel = 0.0;
        }
        let dt = ((now - k.last_wheel) / 1_000.0).clamp(0.004, 0.05) as f32;
        let cap = 2_400.0;
        let delta = -ev.dy;
        let velocity = (delta / dt).clamp(-cap, cap);
        if k.last_wheel == 0.0 || (k.velocity != 0.0 && k.velocity.signum() != velocity.signum()) {
            k.velocity = velocity;
        } else {
            k.velocity = (k.velocity * 0.45 + velocity * 0.55).clamp(-cap, cap);
        }
        k.last_wheel = now;
        let max = if k.max > 0.0 { k.max } else { f32::MAX };
        let next = (k.offset + delta).clamp(0.0, max);
        k.offset = next;
        k.coasting = true;
        tx.scroll_to_instant(key, 0.0, next);
        tx.wake_after(Duration::from_millis(8));
        true
    }

    fn scroll_reader(&mut self, delta: f32, tx: &mut Tx) {
        if self.screen != Screen::SourceReader {
            return;
        }
        let Some(reader) = self.source.reader.as_ref() else {
            return;
        };
        let key = format!("source-reader-scroll-{}", reader.chapter_index);
        let mut k = self.scroll.borrow_mut();
        k.stop();
        if k.key != key {
            k.key = key.clone();
            k.offset = 0.0;
            k.max = 0.0;
        }
        if k.max <= 0.0 {
            k.offset = 0.0;
            return;
        }
        let next = (k.offset + delta).clamp(0.0, k.max);
        k.offset = next;
        tx.live_only();
        tx.scroll_to_instant(key, 0.0, next);
    }

    fn tick_kinetic(&mut self, tx: &mut Tx) {
        let mut k = self.scroll.borrow_mut();
        if !k.coasting || k.key.is_empty() {
            return;
        }
        if now_ms() as f64 - k.last_wheel < 55.0 {
            tx.wake_after(Duration::from_millis(8));
            return;
        }
        k.velocity *= 0.92;
        if k.velocity.abs() < 14.0 {
            k.stop();
            return;
        }
        let max = if k.max > 0.0 { k.max } else { f32::MAX };
        let next = (k.offset + k.velocity * 0.016).clamp(0.0, max);
        let at_end = (next <= 0.0 && k.velocity < 0.0) || (next >= max && k.velocity > 0.0);
        if at_end || (next - k.offset).abs() < 0.05 {
            k.stop();
            return;
        }
        k.offset = next;
        tx.scroll_to_instant(&k.key, 0.0, next);
        tx.wake_after(Duration::from_millis(16));
    }

    fn persist(&mut self) {
        if let Err(e) = self.store.save(&self.profile) {
            self.notice = Some(e);
        }
        self.plugin_host.set_installed(&self.profile.plugins);
        self.plugin_host
            .set_session(&self.profile.server, self.profile.token.as_deref());
    }

    fn outgoing_rows(&self) -> Vec<ProgressRow> {
        self.profile
            .progress
            .iter()
            .map(|(id, p)| ProgressRow {
                novel_id: id.clone(),
                chapter: p.chapter,
                offset: p.offset,
                updated_at: p.updated_at,
                device: self.profile.device_name.clone(),
            })
            .collect()
    }

    fn outgoing_library(&self) -> Vec<LibraryRow> {
        self.profile
            .source_refs
            .values()
            .filter(|reference| reference.in_library || reference.library_updated_at > 0)
            .map(|reference| LibraryRow {
                key: reference.key.clone(),
                plugin_id: reference.plugin_id.clone(),
                path: reference.path.clone(),
                title: reference.title.clone(),
                author: reference.author.clone(),
                cover: reference.cover.clone(),
                chapter_count: reference.chapter_count.max(reference.chapters.len()),
                added_at: reference.added_at,
                updated_at: reference.updated_at,
                in_library: reference.in_library,
                library_updated_at: reference.library_updated_at,
            })
            .collect()
    }

    fn set_progress(&mut self, novel: &str, chapter: usize, offset: f32) {
        let stamp = now_ms().max(self.profile.progress.get(novel).map_or(0, |p| p.updated_at) + 1);
        let anchor = self
            .source
            .reader
            .as_ref()
            .filter(|reader| reader.key == novel && reader.chapter_index == chapter)
            .map(|_| self.reader_visible_start.get());
        self.profile.progress.insert(
            novel.to_string(),
            Progress {
                chapter,
                offset: offset.clamp(0.0, 1.0),
                updated_at: stamp,
                paragraph: anchor,
                paragraph_offset: anchor.map(|_| 0.0),
            },
        );
    }

    fn merge_remote(&mut self, rows: Vec<ProgressRow>) {
        for row in rows {
            if row.novel_id.is_empty() || row.chapter > 100_000 || !row.offset.is_finite() {
                continue;
            }
            let current = self
                .profile
                .progress
                .get(&row.novel_id)
                .cloned()
                .unwrap_or_default();
            if row.updated_at >= current.updated_at {
                self.profile.progress.insert(
                    row.novel_id.clone(),
                    Progress {
                        chapter: row.chapter,
                        offset: row.offset.clamp(0.0, 1.0),
                        updated_at: row.updated_at,
                        paragraph: None,
                        paragraph_offset: None,
                    },
                );
            }
            self.profile.last_sync_device = Some(row.device);
        }
    }

    fn merge_remote_library(&mut self, rows: Vec<LibraryRow>) {
        for row in rows {
            if row.key.is_empty()
                || row.plugin_id.is_empty()
                || row.path.len() > 2_048
                || row.title.chars().count() > 300
                || row.updated_at == 0
            {
                continue;
            }
            let incoming = SourceRef {
                key: row.key.clone(),
                plugin_id: row.plugin_id,
                path: row.path,
                title: row.title,
                author: row.author,
                cover: crate::covers::sanitize_cover(row.cover.as_deref()),
                chapters: Vec::new(),
                read_chapters: BTreeSet::new(),
                page: "1".into(),
                total_pages: 1,
                updated_at: row.updated_at,
                chapter_count: row.chapter_count.min(100_000),
                in_library: row.in_library,
                added_at: row.added_at,
                library_updated_at: row.library_updated_at,
            };
            match self.profile.source_refs.get_mut(&incoming.key) {
                Some(local) => {
                    if incoming.updated_at > local.updated_at {
                        local.plugin_id = incoming.plugin_id;
                        local.path = incoming.path;
                        local.title = incoming.title;
                        local.author = incoming.author;
                        local.cover = incoming.cover;
                        local.updated_at = incoming.updated_at;
                        local.chapter_count = incoming.chapter_count;
                    }
                    if incoming.library_updated_at > local.library_updated_at {
                        local.in_library = incoming.in_library;
                        local.added_at = incoming.added_at;
                        local.library_updated_at = incoming.library_updated_at;
                    }
                    local.chapter_count = local.chapter_count.max(local.chapters.len());
                }
                None => {
                    self.profile
                        .source_refs
                        .insert(incoming.key.clone(), incoming);
                }
            }
        }
    }

    /// Prepare the reader for a saved place: prefer the local paragraph anchor, fall back to
    /// the sync-safe fractional offset. Returns the fractional offset.
    fn restore_reader_place(&mut self, key: &str, chapter: usize) -> f32 {
        let saved = self
            .profile
            .progress
            .get(key)
            .filter(|p| p.chapter == chapter)
            .cloned();
        let offset = saved
            .as_ref()
            .map_or(0.0, |p| p.offset.clamp(0.0, 0.96));
        let paragraph_count = self
            .source
            .reader
            .as_ref()
            .map_or(0, |reader| reader.paragraph_count());
        let anchor = saved
            .as_ref()
            .and_then(|p| p.paragraph)
            .filter(|index| *index < paragraph_count);
        self.scroll_frac.set(offset);
        self.last_saved_frac = offset;
        self.want_y.set(None);
        self.reader_anchor_target.set(anchor);
        self.reader_visible_start.set(anchor.unwrap_or(0));
        self.restore.set(if anchor.is_some() {
            None
        } else {
            (offset > 0.005).then_some(offset)
        });
        self.reader_chrome_hidden.set(false);
        self.reader_last_offset.set(0.0);
        offset
    }

    fn save_reading_place(&mut self) {
        let (key, chapter) = match self.screen {
            Screen::SourceReader => {
                let Some(reader) = self.source.reader.as_ref() else {
                    return;
                };
                (reader.key.clone(), reader.chapter_index)
            }
            _ => return,
        };
        let frac = self.scroll_frac.get().clamp(0.0, 1.0);
        let same = self
            .profile
            .progress
            .get(&key)
            .is_some_and(|p| p.chapter == chapter && (p.offset - frac).abs() < 0.002);
        if same {
            return;
        }
        self.set_progress(&key, chapter, frac);
        self.last_saved_frac = frac;
        self.persist();
    }

    /// Save the place, then drop the open chapter's text and layout state. Reopening the
    /// chapter restores from the saved place as it does after a restart.
    fn leave_reader(&mut self) {
        if self.screen != Screen::SourceReader {
            return;
        }
        self.save_reading_place();
        self.source.reader = None;
        self.reader_anchor_target.set(None);
        self.reader_visible_start.set(0);
        self.reader_restoring.set(false);
        self.reader_chrome_hidden.set(false);
        self.reader_last_offset.set(0.0);
        self.scroll.borrow_mut().stop();
        self.screen = Screen::SourceNovel;
        self.request_sync();
    }

    fn request_sync(&mut self) {
        let (Some(token), Some(_)) = (self.profile.token.clone(), self.profile.username.clone())
        else {
            self.sync_state = SyncState::Local;
            return;
        };
        let base = normalize_base(&self.profile.server);
        let rows = self.outgoing_rows();
        let library = self.outgoing_library();
        let device = self.profile.device_name.clone();
        self.pending = Some(Pending::Sync);
        self.sync_state = SyncState::Syncing;
        self.sync.request(
            (base, token, device, rows, library),
            |(base, token, device, rows, library)| {
                Api::new(base, Some(token)).sync(&device, rows, library)
            },
        );
    }

    fn request_source_index(&mut self) {
        let url = self.source_index_url.clone();
        self.source_index_loading = true;
        self.source_index_error = None;
        self.source_index_job
            .request(url, |url| source_index::fetch(&url));
    }

    fn finish_source_index(&mut self, result: Result<SourceIndex, String>) -> bool {
        self.source_index_loading = false;
        match result {
            Ok(index) => {
                let url = self.source_index_url.clone();
                let fetched_at = now_ms();
                if let Err(e) =
                    source_index::save_cache(&self.source_index_path, &index, fetched_at, &url)
                {
                    self.notice = Some(e);
                }
                self.source_index = Some(index);
                self.source_index_fetched_at = fetched_at;
                self.source_index_fetched_url = url;
                self.source_index_error = None;
            }
            Err(e) => self.source_index_error = Some(e),
        }
        true
    }

    fn abort_curated_install(&mut self) {
        let Some(snapshot) = self.curated_install.take() else {
            return;
        };
        self.profile.repositories = snapshot.repositories;
        self.plugin_catalog = snapshot.plugin_catalog;
        self.plugin_origins = snapshot.plugin_origins;
        self.persist();
    }

    fn install_curated_source(&mut self, id: &str) {
        let Some(entry) = self
            .source_index
            .as_ref()
            .and_then(|index| index.entry(id))
            .cloned()
        else {
            return;
        };
        if entry.status.installable() {
            self.curated_install = Some(CuratedInstallSnapshot {
                repositories: self.profile.repositories.clone(),
                plugin_catalog: self.plugin_catalog.clone(),
                plugin_origins: self.plugin_origins.clone(),
            });
            self.request_source_link(entry.link);
        }
    }

    fn request_manifest(&mut self) {
        if self.profile.repositories.is_empty() {
            self.plugin_catalog.clear();
            self.plugin_origins.clear();
            self.notice = Some("Add a source repository first.".into());
            return;
        }
        let dir = self.plugin_host.dir().to_path_buf();
        let urls = self.profile.repositories.clone();
        self.plugin_pending = Some(PluginPending::Manifest);
        self.plugin_job.request((dir, urls), |(dir, urls)| {
            let host = PluginHost::new(dir);
            let result = host.fetch_manifests(&urls);
            PluginEvent {
                tag: PluginPending::Manifest,
                result: serde_json::to_value(result)
                    .map_err(|e| format!("Could not encode sources: {e}")),
            }
        });
    }

    fn install_source_link(&mut self) {
        let input = self.discover_link.text.trim().to_string();
        match parse_source_link(&input) {
            Ok(link) => {
                self.discover_link.clear();
                self.request_source_link(link);
            }
            Err(e) => self.notice = Some(e),
        }
    }

    fn request_source_link(&mut self, link: SourceLink) {
        let dir = self.plugin_host.dir().to_path_buf();
        self.pending_source_link = Some(link.clone());
        self.plugin_pending = Some(PluginPending::SourceLink);
        self.notice = Some(format!("Looking for source {}…", link.id));
        self.link_job
            .request((dir, link.manifest), |(dir, manifest)| {
                let host = PluginHost::new(dir);
                PluginEvent {
                    tag: PluginPending::SourceLink,
                    result: serde_json::to_value(host.fetch_manifests(&[manifest]))
                        .map_err(|e| format!("Could not encode sources: {e}")),
                }
            });
    }

    fn request_install(&mut self, meta: PluginMeta) {
        self.request_install_job(meta, false);
    }

    fn request_update(&mut self, meta: PluginMeta) {
        if self.updating.is_some() {
            return;
        }
        self.updating = Some(meta.id.clone());
        self.request_install_job(meta, true);
    }

    fn request_install_job(&mut self, meta: PluginMeta, update: bool) {
        let dir = self.plugin_host.dir().to_path_buf();
        let name = meta.name.clone();
        let tag = if update {
            PluginPending::Update
        } else {
            PluginPending::Install
        };
        self.plugin_pending = Some(tag);
        self.notice = Some(if update {
            format!("Updating {name}…")
        } else {
            format!("Installing {name}…")
        });
        let job = if update {
            &self.update_job
        } else {
            &self.plugin_job
        };
        job.request((dir, meta, tag, update), move |(dir, meta, tag, update)| {
            let host = PluginHost::new(dir);
            let installed = if update {
                host.install_upgraded(&meta)
            } else {
                host.install(&meta)
            };
            PluginEvent {
                tag,
                result: installed
                    .map_err(|e| format!("{name}: {e}"))
                    .and_then(|plugin| {
                        serde_json::to_value(plugin)
                            .map_err(|e| format!("Could not encode source: {e}"))
                    }),
            }
        });
    }

    fn request_popular(&mut self) {
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let page = self.source.page.max(1);
        let latest = self.source.latest;
        let dir = self.plugin_host.dir().to_path_buf();
        self.source.loading = true;
        self.source.error = None;
        self.plugin_pending = Some(PluginPending::Popular);
        self.plugin_job
            .request((dir, id, page, latest), |(dir, id, page, latest)| {
                let host = PluginHost::new(dir);
                PluginEvent {
                    tag: PluginPending::Popular,
                    result: host.call(&id, &PluginRequest::Popular { page, latest }),
                }
            });
    }

    fn request_search(&mut self) {
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let query = self.source.query.text.trim().to_string();
        if query.is_empty() {
            self.source.page = 1;
            self.request_popular();
            return;
        }
        let page = self.source.page.max(1);
        let dir = self.plugin_host.dir().to_path_buf();
        self.source.loading = true;
        self.source.error = None;
        self.plugin_pending = Some(PluginPending::Search);
        self.plugin_job
            .request((dir, id, query, page), |(dir, id, query, page)| {
                let host = PluginHost::new(dir);
                PluginEvent {
                    tag: PluginPending::Search,
                    result: host.call(&id, &PluginRequest::Search { query, page }),
                }
            });
    }

    fn request_novel(&mut self, plugin_id: String, path: String) {
        let dir = self.plugin_host.dir().to_path_buf();
        self.source.loading = true;
        self.source.error = None;
        self.plugin_pending = Some(PluginPending::Novel);
        self.plugin_job
            .request((dir, plugin_id, path), |(dir, id, path)| {
                let host = PluginHost::new(dir);
                PluginEvent {
                    tag: PluginPending::Novel,
                    result: host.call(&id, &PluginRequest::Novel { path }),
                }
            });
    }

    fn request_page(&mut self, page: u32) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let id = plugin.id.clone();
        let path = novel.meta.path.clone();
        let page_id = page.to_string();
        let dir = self.plugin_host.dir().to_path_buf();
        self.source.pending_page = Some(page);
        self.source.loading = true;
        self.source.error = None;
        self.plugin_pending = Some(PluginPending::Page);
        self.plugin_job
            .request((dir, id, path, page_id), |(dir, id, path, page_id)| {
                let host = PluginHost::new(dir);
                PluginEvent {
                    tag: PluginPending::Page,
                    result: host.call(&id, &PluginRequest::Page { path, page_id }),
                }
            });
    }

    fn request_chapter(&mut self, index: usize) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let Some(chapter) = novel.chapters.get(index) else {
            return;
        };
        let id = plugin.id.clone();
        let path = chapter.path.clone();
        let dir = self.plugin_host.dir().to_path_buf();
        self.source.loading = true;
        self.source.error = None;
        self.source.pending_chapter = Some(index);
        self.plugin_pending = Some(PluginPending::Chapter);
        self.plugin_job.request((dir, id, path), |(dir, id, path)| {
            let host = PluginHost::new(dir);
            PluginEvent {
                tag: PluginPending::Chapter,
                result: host.call(&id, &PluginRequest::Chapter { path }),
            }
        });
    }

    fn finish_source_link(&mut self, result: ManifestResult, link: SourceLink) {
        if result.fetched == 0 {
            self.notice = Some(if result.errors.is_empty() {
                format!("Could not load {}", link.manifest)
            } else {
                result.errors.join(" · ")
            });
            self.abort_curated_install();
            return;
        }
        let Some(meta) = result.plugins.iter().find(|p| p.id == link.id).cloned() else {
            self.notice = Some(if result.errors.is_empty() {
                format!("Source {} is not in that repository.", link.id)
            } else {
                result.errors.join(" · ")
            });
            self.abort_curated_install();
            return;
        };
        if !self
            .profile
            .repositories
            .iter()
            .any(|r| r == &link.manifest)
        {
            self.profile.repositories.push(link.manifest.clone());
            self.persist();
        }
        let ManifestResult {
            plugins, origins, ..
        } = result;
        for plugin in plugins {
            let plugin_id = plugin.id.clone();
            let origin = origins
                .get(&plugin_id)
                .cloned()
                .unwrap_or_else(|| link.manifest.clone());
            if let Some(existing) = self
                .plugin_catalog
                .iter_mut()
                .find(|existing| existing.id == plugin.id)
            {
                *existing = plugin;
            } else {
                self.plugin_catalog.push(plugin);
            }
            self.plugin_origins.insert(plugin_id, origin);
        }
        if let Some(installed) = self
            .profile
            .plugins
            .iter()
            .find(|plugin| plugin.id == link.id)
        {
            if version_is_newer(&meta.version, &installed.version) {
                self.curated_install = None;
                self.request_update(meta);
            } else {
                self.notice = Some(format!("{} is already installed.", meta.name));
                self.curated_install = None;
            }
        } else {
            self.request_install(meta);
        }
    }

    fn finish_plugin(&mut self, event: PluginEvent) -> bool {
        match event.tag {
            PluginPending::SourceLink => {
                let link = self.pending_source_link.take();
                match (event.result, link) {
                    (Ok(value), Some(link)) => {
                        match serde_json::from_value::<ManifestResult>(value) {
                            Ok(result) => self.finish_source_link(result, link),
                            Err(e) => {
                                self.notice = Some(format!("Invalid source link answer: {e}"));
                                self.abort_curated_install();
                            }
                        }
                    }
                    (Err(e), _) => {
                        self.notice = Some(e);
                        self.abort_curated_install();
                    }
                    (Ok(_), None) => {}
                }
                true
            }
            PluginPending::Manifest => {
                if let Ok(value) = event.result {
                    if value["fetched"].as_u64().unwrap_or(0) > 0 {
                        if let Ok(plugins) =
                            serde_json::from_value::<Vec<PluginMeta>>(value["plugins"].clone())
                        {
                            self.plugin_catalog = plugins;
                        }
                        if let Ok(origins) = serde_json::from_value::<BTreeMap<String, String>>(
                            value["origins"].clone(),
                        ) {
                            self.plugin_origins = origins;
                        }
                    }
                    let errors = value["errors"]
                        .as_array()
                        .map(|list| {
                            list.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if !errors.is_empty() {
                        self.notice = Some(errors.join(" · "));
                    }
                } else if let Err(e) = event.result {
                    self.notice = Some(e);
                }
                true
            }
            PluginPending::Install | PluginPending::Update => {
                let updated = event.tag == PluginPending::Update;
                if updated {
                    self.updating = None;
                }
                match event.result.and_then(|value| {
                    serde_json::from_value::<InstalledPlugin>(value)
                        .map_err(|e| format!("Invalid installed source: {e}"))
                }) {
                    Ok(mut plugin) => {
                        if updated
                            && let Some(previous) = self
                                .profile
                                .plugins
                                .iter()
                                .find(|p| p.id == plugin.id)
                                .cloned()
                        {
                            plugin.previous = Some(PluginVersion {
                                version: previous.version.clone(),
                                target: previous.target,
                                wasm: previous.wasm.clone(),
                                hosts: previous.hosts.clone(),
                            });
                            plugin.history = previous.history;
                            plugin.history.push(previous.version);
                            if plugin.history.len() > 5 {
                                let drop = plugin.history.len() - 5;
                                plugin.history.drain(0..drop);
                            }
                        }
                        self.notice = Some(if updated {
                            format!("{} updated to {}.", plugin.name, plugin.version)
                        } else {
                            format!("{} is ready.", plugin.name)
                        });
                        self.profile.plugins.retain(|p| p.id != plugin.id);
                        self.profile.plugins.push(plugin);
                        self.curated_install = None;
                        self.persist();
                    }
                    Err(e) => {
                        self.notice = Some(e);
                        if !updated {
                            self.abort_curated_install();
                        }
                    }
                }
                true
            }
            PluginPending::Popular | PluginPending::Search => {
                self.source.loading = false;
                match event.result.and_then(|value| {
                    serde_json::from_value::<Vec<NovelItem>>(value)
                        .map_err(|e| format!("Invalid source answer: {e}"))
                }) {
                    Ok(mut novels) => {
                        for novel in &mut novels {
                            novel.cover = crate::covers::sanitize_cover(novel.cover.as_deref());
                        }
                        self.source.browse = novels;
                        self.source.error = None;
                    }
                    Err(e) => self.source.error = Some(e),
                }
                true
            }
            PluginPending::Novel => {
                self.source.loading = false;
                match event.result.and_then(|value| {
                    serde_json::from_value::<SourceNovel>(value)
                        .map_err(|e| format!("Invalid story from source: {e}"))
                }) {
                    Ok(mut meta) => {
                        meta.cover = crate::covers::sanitize_cover(meta.cover.as_deref());
                        let plugin_id = self
                            .source
                            .plugin
                            .as_ref()
                            .map(|plugin| plugin.id.clone())
                            .or_else(|| {
                                self.source
                                    .novel
                                    .as_ref()
                                    .map(|novel| novel.plugin_id.clone())
                            })
                            .unwrap_or_else(|| "source".into());
                        let key = source_key(&plugin_id, &meta.path);
                        let total_pages = meta.total_pages.max(1);
                        let chapters = meta.chapters.clone();
                        self.source.novel = Some(SourceNovelView {
                            meta,
                            chapters,
                            page: 1,
                            total_pages,
                            key,
                            plugin_id,
                        });
                        self.remember_source_ref();
                        self.screen = Screen::SourceNovel;
                    }
                    Err(e) => self.source.error = Some(e),
                }
                true
            }
            PluginPending::Page => {
                self.source.loading = false;
                match event.result.and_then(|value| {
                    serde_json::from_value::<SourcePage>(value)
                        .map_err(|e| format!("Invalid chapter page: {e}"))
                }) {
                    Ok(page) => {
                        let page_no = self.source.pending_page.take().unwrap_or(1);
                        if let Some(novel) = self.source.novel.as_mut() {
                            novel.chapters = page.chapters;
                            novel.page = page_no;
                        }
                        self.source.page = page_no;
                        self.remember_source_ref();
                    }
                    Err(e) => self.source.error = Some(e),
                }
                true
            }
            PluginPending::Chapter => {
                self.source.loading = false;
                let index = self.source.pending_chapter.take();
                match event.result.and_then(|value| {
                    serde_json::from_value::<String>(value)
                        .map_err(|e| format!("Invalid chapter from source: {e}"))
                }) {
                    Ok(text) => {
                        if let (Some(index), Some(novel)) = (index, self.source.novel.as_ref()) {
                            let chapter_title = novel.chapters.get(index).map_or_else(
                                || format!("Chapter {}", index + 1),
                                |c| c.name.clone(),
                            );
                            let key = novel.key.clone();
                            let novel_title = novel.meta.name.clone();
                            let chapter_count = novel.chapters.len().max(1);
                            self.source.reader = Some(SourceReaderView::from_text(
                                key.clone(),
                                novel_title,
                                index,
                                chapter_title,
                                &text,
                            ));
                            self.covers.borrow_mut().clear_for_reader();
                            let offset = self.restore_reader_place(&key, index);
                            self.progress
                                .set((index as f32 + offset) / chapter_count as f32);
                            self.screen = Screen::SourceReader;
                            self.set_progress(&key, index, offset);
                            self.mark_chapter_read(&key, index);
                            self.persist();
                            self.request_sync();
                        }
                    }
                    Err(e) => self.source.error = Some(e),
                }
                true
            }
        }
    }

    pub(crate) fn cover_image(
        &self,
        source: &str,
        url: Option<&str>,
        width: f32,
        scale: f32,
    ) -> Option<rune::Image> {
        let url = url?;
        self.covers.borrow_mut().image(source, url, width, scale)
    }

    fn remember_source_ref(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let existing = self.profile.source_refs.get(&novel.key).cloned();
        let mut chapters = novel
            .chapters
            .iter()
            .map(|c| SourceChapterRef {
                name: c.name.clone(),
                path: c.path.clone(),
                page: c.page.clone(),
            })
            .collect::<Vec<_>>();
        if chapters.is_empty() {
            if let Some(existing) = existing.as_ref() {
                chapters = existing.chapters.clone();
            }
        }
        // A story page can omit the cover its listing already carried. Keep the stored one instead
        // of dropping a good cover just because this call had nothing to add.
        let stored_cover = existing
            .as_ref()
            .and_then(|reference| reference.cover.clone());
        let reference = SourceRef {
            key: novel.key.clone(),
            plugin_id: plugin.id.clone(),
            path: novel.meta.path.clone(),
            title: novel.meta.name.clone(),
            author: novel.meta.author.clone(),
            cover: novel.meta.cover.clone().or(stored_cover),
            chapters,
            read_chapters: existing
                .as_ref()
                .map_or_else(BTreeSet::new, |r| r.read_chapters.clone()),
            page: novel.page.to_string(),
            total_pages: novel.total_pages,
            updated_at: now_ms(),
            chapter_count: existing
                .as_ref()
                .map_or(0, |r| r.chapter_count)
                .max(novel.chapters.len()),
            in_library: existing.as_ref().is_some_and(|r| r.in_library),
            added_at: existing.as_ref().map_or(0, |r| r.added_at),
            library_updated_at: existing.as_ref().map_or(0, |r| r.library_updated_at),
        };
        let key = reference.key.clone();
        self.profile.source_refs.insert(key.clone(), reference);
        self.persist();
        if self.profile.signed_in()
            && self
                .profile
                .source_refs
                .get(&key)
                .is_some_and(|reference| reference.in_library)
        {
            self.request_sync();
        }
    }

    fn mark_chapter_read(&mut self, key: &str, chapter: usize) -> bool {
        let Some(reference) = self.profile.source_refs.get_mut(key) else {
            return false;
        };
        let total = reference.chapter_count.max(reference.chapters.len()).max(1);
        let before = reference.read_chapters.len();
        reference
            .read_chapters
            .extend(0..=chapter.min(total.saturating_sub(1)));
        reference.read_chapters.len() != before
    }

    fn mark_all_chapters_read(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let key = novel.key.clone();
        let total = novel.chapters.len().max(1);
        if let Some(reference) = self.profile.source_refs.get_mut(&key) {
            reference.read_chapters.extend(0..total);
            reference.chapter_count = reference.chapter_count.max(total);
            self.notice = Some("Marked all chapters read.".into());
            self.persist();
        }
    }

    fn set_source_membership(
        &mut self,
        key: &str,
        plugin_id: &str,
        path: &str,
        title: &str,
        cover: Option<&str>,
        chapter_count: usize,
        in_library: bool,
    ) {
        let stamp = now_ms();
        if in_library {
            match self.profile.source_refs.get_mut(key) {
                Some(reference) => {
                    reference.in_library = true;
                    reference.library_updated_at = stamp;
                    if reference.cover.is_none() {
                        reference.cover = cover.map(str::to_string);
                    }
                    if reference.added_at == 0 {
                        reference.added_at = stamp;
                    }
                    reference.chapter_count = reference.chapter_count.max(chapter_count);
                }
                None => {
                    self.profile.source_refs.insert(
                        key.to_string(),
                        SourceRef {
                            key: key.to_string(),
                            plugin_id: plugin_id.to_string(),
                            path: path.to_string(),
                            title: title.to_string(),
                            cover: cover.map(str::to_string),
                            chapter_count,
                            in_library: true,
                            added_at: stamp,
                            updated_at: stamp,
                            library_updated_at: stamp,
                            ..SourceRef::default()
                        },
                    );
                }
            }
            self.notice = Some("Added to library.".into());
        } else if let Some(reference) = self.profile.source_refs.get_mut(key) {
            reference.in_library = false;
            reference.library_updated_at = stamp;
            self.notice = Some("Removed from library.".into());
        }
        self.persist();
        self.request_sync();
    }

    fn set_source_novel_membership(&mut self, key: &str, in_library: bool) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let plugin_id = if novel.plugin_id.is_empty() {
            self.source
                .plugin
                .as_ref()
                .map_or_else(|| "source".to_string(), |p| p.id.clone())
        } else {
            novel.plugin_id.clone()
        };
        let path = novel.meta.path.clone();
        let title = novel.meta.name.clone();
        let cover = novel.meta.cover.clone();
        let chapter_count = novel.chapters.len();
        self.set_source_membership(
            key,
            &plugin_id,
            &path,
            &title,
            cover.as_deref(),
            chapter_count,
            in_library,
        );
    }

    fn toggle_source_library(
        &mut self,
        plugin_id: &str,
        path: &str,
        title: &str,
        cover: Option<&str>,
    ) {
        let key = source_key(plugin_id, path);
        let existing = self.profile.source_refs.get(&key);
        let next = !existing.is_some_and(|r| r.in_library);
        let chapter_count = existing.map_or(0, |r| r.chapter_count.max(r.chapters.len()));
        self.set_source_membership(&key, plugin_id, path, title, cover, chapter_count, next);
    }

    pub(crate) fn source_prefs(&self, id: &str) -> crate::store::SourcePrefs {
        self.profile
            .source_prefs
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn update_source_prefs(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut crate::store::SourcePrefs),
    ) {
        let prefs = self.profile.source_prefs.entry(id.to_string()).or_default();
        change(prefs);
        self.source.latest = prefs.latest;
        self.persist();
    }

    fn open_source(&mut self, plugin: InstalledPlugin) {
        let latest = self.source_prefs(&plugin.id).latest;
        self.source.plugin = Some(plugin);
        self.source.browse.clear();
        self.source.novel = None;
        self.source.reader = None;
        self.source.page = 1;
        self.source.query = TextEdit::new("");
        self.source.chapter_query = TextEdit::new("");
        self.source.latest = latest;
        self.source.error = None;
        self.source.origin = Some(Screen::SourceBrowse);
        self.screen = Screen::SourceBrowse;
        self.request_popular();
    }

    fn open_source_novel(&mut self, plugin_id: String, path: String) {
        self.source.origin = Some(Screen::SourceBrowse);
        self.request_novel(plugin_id, path);
    }

    fn open_source_chapter(&mut self, index: usize) {
        self.request_chapter(index);
    }

    fn source_step_chapter(&mut self, delta: isize) {
        let Some(reader) = self.source.reader.as_ref() else {
            return;
        };
        let next = reader.chapter_index as isize + delta;
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        if next < 0 || next as usize >= novel.chapters.len() {
            return;
        }
        self.save_reading_place();
        self.open_source_chapter(next as usize);
    }

    fn add_repository(&mut self) {
        let url = self.discover_repo.text.trim().to_string();
        if !(url.starts_with("http://")
            || url.starts_with("https://")
            || url.starts_with("file://"))
        {
            self.notice = Some("A repository URL starts with http://, https:// or file://.".into());
            return;
        }
        if !self.profile.repositories.iter().any(|r| r == &url) {
            self.profile.repositories.push(url);
            self.persist();
        }
        self.discover_repo.clear();
        self.request_manifest();
    }

    fn remove_repository(&mut self, url: &str) {
        self.profile.repositories.retain(|r| r != url);
        let removed = self
            .plugin_origins
            .iter()
            .filter(|(_, origin)| origin.as_str() == url)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        self.plugin_catalog
            .retain(|plugin| !removed.contains(&plugin.id));
        self.plugin_origins.retain(|_, origin| origin != url);
        self.persist();
        self.request_manifest();
    }

    fn rollback_plugin(&mut self, id: &str) {
        let Some(plugin) = self.profile.plugins.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let Some(previous) = plugin.previous.clone() else {
            self.notice = Some("No previous build is available for this source.".into());
            return;
        };
        if let Err(error) = self.plugin_host.restore_previous(id) {
            self.notice = Some(error);
            return;
        }
        let current_version = plugin.version.clone();
        if let Some(installed) = self.profile.plugins.iter_mut().find(|p| p.id == id) {
            installed.version = previous.version.clone();
            installed.target = previous.target;
            installed.wasm = previous.wasm;
            installed.hosts = previous.hosts;
            installed.previous = None;
            installed.history.push(current_version.clone());
            if installed.history.len() > 5 {
                let drop = installed.history.len() - 5;
                installed.history.drain(0..drop);
            }
        }
        self.notice = Some(format!(
            "{} rolled back to {}.",
            plugin.name, previous.version
        ));
        self.persist();
    }

    fn remove_plugin(&mut self, id: &str) {
        if let Err(e) = self.plugin_host.remove(id) {
            self.notice = Some(e);
            return;
        }
        self.profile.plugins.retain(|p| p.id != id);
        self.persist();
    }

    fn update_candidate(&self, plugin: &InstalledPlugin) -> Option<PluginMeta> {
        self.plugin_catalog
            .iter()
            .find(|meta| meta.id == plugin.id && version_is_newer(&meta.version, &plugin.version))
            .cloned()
    }

    fn update_catalog_plugin(&mut self, id: &str) {
        let Some(meta) = self
            .plugin_catalog
            .iter()
            .find(|plugin| plugin.id == id)
            .cloned()
        else {
            return;
        };
        let Some(installed) = self.profile.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        if version_is_newer(&meta.version, &installed.version) {
            self.request_update(meta);
        }
    }

    fn install_catalog_plugin(&mut self, id: &str) {
        if let Some(meta) = self.plugin_catalog.iter().find(|p| p.id == id).cloned() {
            self.request_install(meta);
        }
    }

    fn open_source_by_id(&mut self, id: &str) {
        if let Some(plugin) = self.profile.plugins.iter().find(|p| p.id == id).cloned() {
            self.open_source(plugin);
        }
    }

    fn open_source_ref(&mut self, key: &str) {
        let Some(reference) = self.profile.source_refs.get(key).cloned() else {
            return;
        };
        let Some(plugin) = self
            .profile
            .plugins
            .iter()
            .find(|p| p.id == reference.plugin_id)
            .cloned()
        else {
            self.notice = Some(format!(
                "Install {} to continue this story.",
                reference.plugin_id
            ));
            self.screen = Screen::Library;
            return;
        };
        let plugin_id = plugin.id.clone();
        let path = reference.path.clone();
        let needs_chapters = reference.chapters.is_empty();
        let chapters = reference
            .chapters
            .iter()
            .map(|c| ChapterItem {
                name: c.name.clone(),
                path: c.path.clone(),
                chapter_number: None,
                release_time: None,
                page: c.page.clone(),
                scanlator: None,
            })
            .collect::<Vec<_>>();
        let total_pages = reference.total_pages.max(1);
        let meta = SourceNovel {
            name: reference.title.clone(),
            path: reference.path.clone(),
            author: reference.author.clone(),
            cover: crate::covers::sanitize_cover(reference.cover.as_deref()),
            chapters: chapters.clone(),
            total_pages,
            ..SourceNovel::default()
        };
        self.source.plugin = Some(plugin);
        self.source.browse.clear();
        self.source.query = TextEdit::new("");
        self.source.chapter_query = TextEdit::new("");
        self.source.error = None;
        self.source.reader = None;
        self.source.origin = Some(Screen::Library);
        self.source.novel = Some(SourceNovelView {
            meta,
            chapters,
            page: reference.page.parse().unwrap_or(1),
            total_pages,
            key: reference.key.clone(),
            plugin_id: plugin_id.clone(),
        });
        self.source.page = reference.page.parse().unwrap_or(1);
        self.screen = Screen::SourceNovel;
        if needs_chapters {
            self.request_novel(plugin_id, path);
        }
    }

    fn continue_source_ref(&mut self, key: &str) {
        let chapter = self
            .profile
            .progress
            .get(key)
            .map(|progress| progress.chapter);
        self.open_source_ref(key);
        if self.screen == Screen::SourceNovel
            && let Some(chapter) = chapter
            && self
                .source
                .novel
                .as_ref()
                .is_some_and(|novel| chapter < novel.chapters.len())
        {
            self.open_source_chapter(chapter);
        }
    }

    fn source_prev_page(&mut self) {
        let page = self.source.page.saturating_sub(1).max(1);
        if page != self.source.page {
            self.source.page = page;
            self.request_page(page);
        }
    }

    fn source_next_page(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let page = (self.source.page + 1).min(novel.total_pages.max(1));
        if page != self.source.page {
            self.source.page = page;
            self.request_page(page);
        }
    }

    fn submit_auth(&mut self) {
        let username = self.auth.username.text.trim().to_string();
        let password = self.auth.password.text.clone();
        if username.is_empty() {
            self.auth.error = Some("Enter a username.".into());
            return;
        }
        if password.chars().count() < 8 {
            self.auth.error = Some("Passwords are at least 8 characters.".into());
            return;
        }
        let base = normalize_base(&self.auth.server.text);
        self.profile.server = base.clone();
        let mode = self.auth_mode;
        let device = self.profile.device_name.clone();
        let rows = self.outgoing_rows();
        let library = self.outgoing_library();
        self.auth.error = None;
        self.pending = Some(Pending::Auth);
        self.sync_state = SyncState::SigningIn;
        mark_auth("start");
        self.sync.request(
            (mode, base, username, password, device, rows, library),
            |(mode, base, username, password, device, rows, library)| {
                let api = Api::new(base, None);
                match mode {
                    AuthMode::SignIn => api.login(&username, &password, &device, rows, library),
                    AuthMode::Create => api.register(&username, &password, &device, rows, library),
                }
            },
        );
    }

    fn finish_request(&mut self, result: Result<SyncReply, String>) -> bool {
        let pending = self.pending.take();
        if matches!(&pending, Some(Pending::Auth)) {
            mark_auth("end");
        }
        match (pending, result) {
            (Some(Pending::Auth), Ok(reply)) => {
                let Some(token) = reply.token else {
                    self.auth.error = Some("The server did not return a session.".into());
                    self.sync_state = SyncState::Error("No session returned".into());
                    return true;
                };
                self.profile.username = Some(reply.username.clone());
                self.profile.token = Some(token);
                self.merge_remote(reply.progress);
                self.merge_remote_library(reply.library);
                self.profile.last_sync_at = Some(now_ms());
                if self.profile.last_sync_device.is_none() {
                    self.profile.last_sync_device = Some(self.profile.device_name.clone());
                }
                self.auth.password.clear();
                self.auth.error = None;
                self.sync_state = SyncState::Synced { at: now_ms() };
                self.screen = Screen::Library;
                self.persist();
                true
            }
            (Some(Pending::Auth), Err(e)) => {
                self.auth.error = Some(e.clone());
                self.sync_state = SyncState::Error(e);
                true
            }
            (Some(Pending::Sync), Ok(reply)) => {
                self.merge_remote(reply.progress);
                self.merge_remote_library(reply.library);
                self.profile.last_sync_at = Some(now_ms());
                self.sync_state = SyncState::Synced { at: now_ms() };
                self.persist();
                true
            }
            (Some(Pending::Sync), Err(e)) => {
                self.sync_state = SyncState::Error(e);
                true
            }
            (None, _) => false,
        }
    }

    fn font_step(&mut self, delta: f32) {
        let next = (self.profile.font_scale + delta).clamp(0.85, 1.45);
        if (next - self.profile.font_scale).abs() > f32::EPSILON {
            self.profile.font_scale = (next * 100.0).round() / 100.0;
            self.persist();
        }
    }

    fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.profile.theme_mode() != mode || !self.profile.theme_set {
            self.profile.set_theme_mode(mode);
            self.persist();
        }
    }

    fn sign_out(&mut self) {
        self.profile.username = None;
        self.profile.token = None;
        self.profile.last_sync_at = None;
        self.profile.last_sync_device = None;
        self.sync_state = SyncState::Local;
        self.persist();
        self.screen = Screen::Auth;
        self.auth_mode = AuthMode::SignIn;
        self.auth.error = None;
        self.auth.server.replace_text(&self.profile.server);
        self.auth.password.clear();
    }

    fn sync_label(&self) -> String {
        match &self.sync_state {
            SyncState::Local => "Local only".into(),
            SyncState::SigningIn => "Signing in…".into(),
            SyncState::Syncing => "Syncing…".into(),
            SyncState::Synced { at } => format!("Synced {}", ago(*at)),
            SyncState::Error(_) => "Sync paused".into(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn task_wait(promise: &js_sys::Promise) -> Result<wasm_bindgen::JsValue, String> {
    rune::task::wait(promise)
        .ok_or_else(|| "Browser task runners are unavailable".to_string())?
        .map_err(|e| format!("Browser request failed: {e:?}"))
}

/// Dev-only performance instrumentation sees the wasm heap before and after the KDF worker.
fn mark_auth(phase: &str) {
    #[cfg(target_arch = "wasm32")]
    crate::web_config::mark_auth(phase);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = phase;
}

fn store_plugins_dir(store: &Store) -> std::path::PathBuf {
    store.dir().join("plugins")
}

pub(crate) fn source_key(plugin_id: &str, path: &str) -> String {
    let hash = blake3::hash(path.as_bytes()).to_hex();
    format!("{}@{}", plugin_id, &hash[..12])
}

pub fn init() -> State {
    State::new(Store::from_env(), None)
}

pub fn setup(s: &mut State, waker: rune::Waker) {
    // Rune's wasm Latest invokes the waker when an answer lands, so the app has no polling
    // timer. Page hide and visibility changes only ask `poll` to save the reading place.
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let save_now = s.reader_save_now.clone();
        let hide = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || save_now.set(true));
        if let Some(window) = web_sys::window() {
            let _ = window.add_event_listener_with_callback(
                "pagehide",
                hide.as_ref().unchecked_ref(),
            );
            let _ = window
                .add_event_listener_with_callback("blur", hide.as_ref().unchecked_ref());
        }
        hide.forget();
        let save_now = s.reader_save_now.clone();
        let visible = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || save_now.set(true));
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let _ = document.add_event_listener_with_callback(
                "visibilitychange",
                visible.as_ref().unchecked_ref(),
            );
        }
        visible.forget();
    }
    s.covers.borrow_mut().init(waker.clone());
    s.sync.set_waker(waker.clone());
    s.plugin_job.set_waker(waker.clone());
    s.update_job.set_waker(waker.clone());
    s.link_job.set_waker(waker.clone());
    s.source_index_job.set_waker(waker);
    if !s.profile.repositories.is_empty() {
        s.request_manifest();
    }
    // Scenes carry a fictional session and must not hit the network while rendering stills.
    if s.profile.signed_in() && s.profile.token.as_deref() != Some("demo-token") {
        s.request_sync();
    }
}

pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    if let Some(y) = s.want_y.take() {
        s.scroll.borrow_mut().stop();
        let key = match s.screen {
            Screen::SourceReader => s
                .source
                .reader
                .as_ref()
                .map(|r| format!("source-reader-scroll-{}", r.chapter_index)),
            _ => None,
        };
        if let Some(key) = key {
            if (s.scroll.borrow().offset - y).abs() > 0.5 {
                s.reader_restoring.set(true);
            }
            tx.scroll_to_instant(&key, 0.0, y.max(0.0));
        }
    }
    s.tick_kinetic(tx);

    // While a chapter is open, keep its place warm locally. This never wakes the view unless a
    // sync answer changes something visible.
    let progress_target = match s.screen {
        Screen::SourceReader => s
            .source
            .reader
            .as_ref()
            .map(|r| (r.key.clone(), r.chapter_index)),
        _ => None,
    };
    if let Some((key, chapter)) = progress_target {
        if s.reader_anchor_target.get().is_some() {
            tx.wake_after(Duration::from_millis(16));
        } else {
            let frac = s.scroll_frac.get().clamp(0.0, 1.0);
            let idle = now_ms() as f64 - s.reader_last_scroll.get() >= 250.0;
            if idle && (frac - s.last_saved_frac).abs() > 0.004 {
                s.last_saved_frac = frac;
                s.set_progress(&key, chapter, frac);
                s.persist();
            }
        }
    }
    if s.reader_save_now.replace(false) {
        s.save_reading_place();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = core::arch::wasm32::memory_size(0) * 65_536;
        if over_memory_soft_limit(bytes) && should_shed_covers(bytes, s.memory_shed_bytes, s.screen)
        {
            // Covers are the first cache to shed; the visible frame's text and layout stay.
            s.memory_shed_bytes = bytes;
            s.covers.borrow_mut().clear_for_reader();
        }
    }

    if let Some(result) = s.sync.take() {
        changed |= s.finish_request(result);
    }
    if let Some(event) = s.plugin_job.take() {
        changed |= s.finish_plugin(event);
    }
    if let Some(event) = s.update_job.take() {
        changed |= s.finish_plugin(event);
    }
    if let Some(event) = s.link_job.take() {
        changed |= s.finish_plugin(event);
    }
    if let Some(result) = s.source_index_job.take() {
        changed |= s.finish_source_index(result);
    }
    changed |= s.covers.borrow_mut().poll();
    changed
}

pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        return match s.screen {
            Screen::Account | Screen::Discover => {
                s.screen = Screen::Library;
                true
            }
            Screen::SourceReader => {
                s.leave_reader();
                true
            }
            Screen::SourceNovel => {
                s.screen = s.source.origin.unwrap_or(Screen::SourceBrowse);
                true
            }
            Screen::SourceBrowse => {
                s.screen = Screen::Discover;
                true
            }
            _ => false,
        };
    }
    if event.mods.cmd {
        match event.key {
            Key::Command('=') | Key::Command('+') => {
                s.font_step(0.08);
                return true;
            }
            Key::Command('-') => {
                s.font_step(-0.08);
                return true;
            }
            Key::Command('k') => {
                s.request_sync();
                return true;
            }
            _ => {}
        }
    }
    if !event.mods.cmd {
        match (s.screen, &event.key) {
            (Screen::SourceReader, Key::Left) => {
                s.source_step_chapter(-1);
                return true;
            }
            (Screen::SourceReader, Key::Right) => {
                s.source_step_chapter(1);
                return true;
            }
            (Screen::SourceReader, Key::Up)
                if !event.mods.ctrl && !event.mods.alt && !event.mods.shift =>
            {
                s.scroll_reader(-40.0, tx);
                return true;
            }
            (Screen::SourceReader, Key::Down)
                if !event.mods.ctrl && !event.mods.alt && !event.mods.shift =>
            {
                s.scroll_reader(40.0, tx);
                return true;
            }
            _ => {}
        }
    }
    if matches!(
        event.key,
        Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Up | Key::Down
    ) {
        s.scroll.borrow_mut().stop();
    }
    false
}

// ---------------------------------------------------------------- view

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // A probe at the root gives the screens the viewport width without a second source of
    // truth. Crossing 760 pt re-runs the view, so resizing the window lands on the phone
    // layout and back again without restarting.
    let [width, height] = cx.layout_size("app").unwrap_or([1180.0, 780.0]);
    let dark = s.profile.theme_mode().resolve(cx.system_dark());
    let p = paint(dark, width, height, cx.env().scale);
    s.covers.borrow_mut().set_device(p.mobile);
    cx.reduced_motion(false);
    let body = match s.screen {
        Screen::Auth => auth_screen(s, p),
        Screen::SourceReader => source_reader(s, p),
        _ => shell(s, p),
    };
    col().key("app").w_full().h_full().fill(p.t.bg).child(body)
}

// ---------------------------------------------------------------- scenes

fn signed_in(s: &mut State) {
    s.profile.username = Some("wren".into());
    s.profile.token = Some("demo-token".into());
    s.profile.server = normalize_base(&s.auth.server.text);
    s.profile.dark = true;
    s.profile.last_sync_at = Some(now_ms().saturating_sub(95_000));
    s.profile.last_sync_device = Some("studio-mac".into());
    s.sync_state = SyncState::Synced {
        at: now_ms().saturating_sub(95_000),
    };
    s.screen = Screen::Library;
}

fn scene_library(s: &mut State) {
    signed_in(s);
}

fn scene_library_sources(s: &mut State) {
    scene_library(s);
    s.profile.source_refs.clear();
    s.profile.progress.clear();
    s.profile.plugins = vec![
        InstalledPlugin {
            id: "asurascans".into(),
            name: "Asura Scans".into(),
            site: "asurascans.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: 1,
            path: String::new(),
            target: PluginTarget::Native,
            wasm: None,
            hosts: Vec::new(),
            previous: None,
            history: Vec::new(),
        },
        InstalledPlugin {
            id: "scribblehub".into(),
            name: "Scribble Hub".into(),
            site: "scribblehub.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: 1,
            path: String::new(),
            target: PluginTarget::Native,
            wasm: None,
            hosts: Vec::new(),
            previous: None,
            history: Vec::new(),
        },
    ];
}

fn scene_account(s: &mut State) {
    scene_library(s);
    s.screen = Screen::Account;
}

fn scene_settings(s: &mut State) {
    scene_library(s);
    s.screen = Screen::Settings;
}

fn scene_settings_light(s: &mut State) {
    scene_settings(s);
    s.profile.theme_mode = Some(ThemeMode::Light);
    s.profile.theme_set = true;
    s.profile.dark = false;
}

fn scene_discover(s: &mut State) {
    signed_in(s);
    s.screen = Screen::Discover;
}

fn scene_auth(s: &mut State) {
    s.screen = Screen::Auth;
    s.auth_mode = AuthMode::SignIn;
    s.auth = AuthForm::new(&s.profile.server);
    s.auth_advanced = false;
    s.profile.username = None;
    s.profile.token = None;
    s.sync_state = SyncState::Local;
    s.notice = None;
}

fn scene_create(s: &mut State) {
    scene_auth(s);
    s.auth_mode = AuthMode::Create;
}

fn scene_auth_server(s: &mut State) {
    scene_auth(s);
    s.auth_advanced = true;
}

fn scene_auth_error(s: &mut State) {
    scene_auth(s);
    s.auth.error = Some("Incorrect username or password.".into());
}

fn scene_auth_dark(s: &mut State) {
    scene_auth(s);
    s.profile.dark = true;
}

fn fixture_plugin() -> InstalledPlugin {
    InstalledPlugin {
        id: "fixture".into(),
        name: "Fixture Source".into(),
        site: "example.com".into(),
        lang: "en".into(),
        version: "1.0.0".into(),
        abi: 1,
        path: String::new(),
        target: PluginTarget::Native,
        wasm: None,
        hosts: Vec::new(),
        previous: None,
        history: Vec::new(),
    }
}

fn fixture_chapters() -> Vec<ChapterItem> {
    (1..=12)
        .map(|i| ChapterItem {
            name: format!("The Road Ends {i}"),
            path: format!("/one/{i}"),
            ..ChapterItem::default()
        })
        .collect()
}

fn fixture_novel(chapters: Vec<ChapterItem>) -> SourceNovelView {
    let key = source_key("fixture", "/one");
    SourceNovelView {
        meta: SourceNovel {
            name: "The Long Road".into(),
            path: "/one".into(),
            author: Some("Mira Vale".into()),
            status: Some("Ongoing".into()),
            genres: Some("Adventure".into()),
            summary: Some("A courier crosses a country that no longer has roads, carrying the last map that still believes in them.".into()),
            chapters: chapters.clone(),
            ..SourceNovel::default()
        },
        chapters,
        page: 1,
        total_pages: 1,
        key,
        plugin_id: "fixture".into(),
    }
}

fn scene_library_added(s: &mut State) {
    scene_library(s);
    s.profile.source_refs.clear();
    s.profile.progress.clear();
    for (index, (title, added_at, chapters)) in [
        ("The Long Road", 2, 12),
        ("Glass Orchard", 1, 5),
        ("Salt Archive", 3, 9),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("fixture-{index}");
        s.profile.source_refs.insert(
            key.clone(),
            SourceRef {
                key: key.clone(),
                plugin_id: "fixture".into(),
                path: format!("/{index}"),
                title: title.into(),
                author: Some("Mira Vale".into()),
                in_library: true,
                added_at,
                chapters: (1..=chapters)
                    .map(|i| SourceChapterRef {
                        name: format!("Chapter {i}"),
                        path: format!("/{index}/{i}"),
                        page: None,
                    })
                    .collect(),
                ..SourceRef::default()
            },
        );
        if index == 0 {
            s.profile.progress.insert(
                key,
                Progress {
                    chapter: 3,
                    offset: 0.35,
                    updated_at: 2,
                    paragraph: None,
                    paragraph_offset: None,
                },
            );
        }
    }
    s.screen = Screen::Library;
}

fn scene_source_browse(s: &mut State) {
    scene_library(s);
    let plugin = fixture_plugin();
    s.profile.plugins = vec![plugin.clone()];
    s.source.plugin = Some(plugin);
    s.source.browse = vec![
        NovelItem {
            name: "The Long Road".into(),
            path: "/one".into(),
            cover: None,
        },
        NovelItem {
            name: "Glass Orchard".into(),
            path: "/two".into(),
            cover: None,
        },
        NovelItem {
            name: "Salt Archive".into(),
            path: "/three".into(),
            cover: None,
        },
        NovelItem {
            name: "Winter Signal".into(),
            path: "/four".into(),
            cover: None,
        },
    ];
    let key = source_key("fixture", "/one");
    s.profile.source_refs.insert(
        key.clone(),
        SourceRef {
            key,
            plugin_id: "fixture".into(),
            path: "/one".into(),
            title: "The Long Road".into(),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );
    s.screen = Screen::SourceBrowse;
}

fn scene_source_novel(s: &mut State) {
    scene_source_browse(s);
    let chapters = fixture_chapters();
    let novel = fixture_novel(chapters);
    let key = novel.key.clone();
    s.profile.source_refs.insert(
        key.clone(),
        SourceRef {
            key,
            plugin_id: "fixture".into(),
            path: "/one".into(),
            title: "The Long Road".into(),
            author: Some("Mira Vale".into()),
            chapters: novel
                .chapters
                .iter()
                .map(|chapter| SourceChapterRef {
                    name: chapter.name.clone(),
                    path: chapter.path.clone(),
                    page: None,
                })
                .collect(),
            in_library: false,
            added_at: 0,
            ..SourceRef::default()
        },
    );
    s.source.novel = Some(novel);
    s.screen = Screen::SourceNovel;
}

fn scene_library_list(s: &mut State) {
    scene_library_added(s);
    s.profile.library_view = crate::store::LibraryView::List;
    s.profile.library_sort = crate::store::LibrarySort::Title;
}

fn scene_source_reader(s: &mut State) {
    scene_source_novel(s);
    let Some(novel) = s.source.novel.as_ref() else {
        return;
    };
    let index = 3;
    let Some(chapter) = novel
        .chapters
        .get(index)
        .map(|chapter| chapter.name.clone())
    else {
        return;
    };
    s.source.reader = Some(SourceReaderView::from_text(
        novel.key.clone(),
        novel.meta.name.clone(),
        index,
        chapter,
        "The road had been gone for three days before the map noticed.\n\nMira walked until the hills flattened, then until they did not. The paper in her coat whispered against its folds, still certain of a country that had stopped answering.\n\nAt dusk she found a signpost with no sign and a bench with no road. She sat, because the bench asked nothing of her.",
    ));
    s.screen = Screen::SourceReader;
}

/// The repeatable long-chapter fixture: 3,000 paragraphs, used by reader virtualization and
/// progress tests so their cost is a property of the fixture, not of a real source.
fn scene_source_reader_long(s: &mut State) {
    scene_source_novel(s);
    let Some(novel) = s.source.novel.as_ref() else {
        return;
    };
    let index = 3;
    let Some(chapter) = novel
        .chapters
        .get(index)
        .map(|chapter| chapter.name.clone())
    else {
        return;
    };
    let paragraphs = (0..3_000)
        .map(|i| {
            format!(
                "Paragraph {}. Mira followed the road until the map forgot it, then kept walking because the page kept turning. The hills flattened, then did not, and the paper in her coat whispered against its folds.",
                i + 1
            )
        })
        .collect();
    let mut reader = SourceReaderView::from_text(
        novel.key.clone(),
        novel.meta.name.clone(),
        index,
        chapter,
        "",
    );
    reader.set_paragraphs(paragraphs);
    s.source.reader = Some(reader);
    s.screen = Screen::SourceReader;
}

fn scene_source_novel_added(s: &mut State) {
    scene_source_novel(s);
    if let Some(novel) = s.source.novel.as_ref() {
        let key = novel.key.clone();
        if let Some(reference) = s.profile.source_refs.get_mut(&key) {
            reference.in_library = true;
            reference.added_at = 1;
        }
    }
}

fn scene_offline(s: &mut State) {
    scene_library(s);
    s.sync_state = SyncState::Error(format!("Could not reach {}", crate::net::DEFAULT_SYNC_URL));
}

pub fn scenes() -> &'static [(&'static str, fn(&mut State))] {
    &[
        ("auth", scene_auth),
        ("create", scene_create),
        ("auth-server", scene_auth_server),
        ("auth-error", scene_auth_error),
        ("auth-dark", scene_auth_dark),
        ("library", scene_library),
        ("library-added", scene_library_added),
        ("library-list", scene_library_list),
        ("library-sources", scene_library_sources),
        ("account", scene_account),
        ("settings", scene_settings),
        ("settings-light", scene_settings_light),
        ("discover", scene_discover),
        ("source-browse", scene_source_browse),
        ("source-novel", scene_source_novel),
        ("source-novel-added", scene_source_novel_added),
        ("source-reader", scene_source_reader),
        ("source-reader-long", scene_source_reader_long),
        ("offline", scene_offline),
    ]
}

#[cfg(target_arch = "wasm32")]
#[allow(deprecated)]
#[wasm_bindgen::prelude::wasm_bindgen(jspi)]
pub fn start_web() {
    console_error_panic_hook::set_once();
    rune::task::start_runners();
    rune::run(spec());
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((360.0, 560.0)),
        scenes: scenes(),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Taishan — web serial reader", (1180.0, 780.0), init, view)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
