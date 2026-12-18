//! Taishan: a web-serial reader with accounts and cross-device shelf and progress, drawn with
//! Rune.
//!
//! Local-first: reading position, shelf, and preferences live in one JSON file and work offline.
//! Signing in adds `taishan-sync` (`src/server.rs`), which merges progress rows and shelf rows
//! last-write-wins, so another device has the same stories and the same place in them.

#[cfg(not(target_arch = "wasm32"))]
pub mod catalog;
mod covers;
mod fonts;
pub mod net;
pub mod plugins;
mod prelude;
mod progress;
mod reader;
pub mod reader_prefs;
pub mod reading;
mod screens;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
pub mod shelf;
mod source_catalog;
pub mod source_index;
mod source_session;
pub mod store;
mod ui;
#[cfg(target_arch = "wasm32")]
mod web_config;
#[cfg(target_arch = "wasm32")]
mod web_kdf;
#[cfg(target_arch = "wasm32")]
mod web_plugins;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use rune::{AppSpec, Cx, El, Key, KeyEvent, Latest, ScrollPos, TextEdit, Tx, WheelEvent, col};

use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use taishan_plugin_api::NovelItem;
use taishan_plugin_api::{ChapterItem, SourceNovel};

use crate::covers::{CoverCache, CoverRequest, CoverScope};
use crate::net::{Api, LibraryRow, ProgressRow, SyncReply, normalize_base};
use crate::plugins::{
    InstalledPlugin, ManifestResult, PluginHost, PluginMeta, SourceLink, parse_source_link,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::plugins::{PluginTarget, seed_bundled_sources_for_profile};
use crate::progress::ago;
use crate::reader::ReaderSession;
use crate::reader_prefs::{Alignment, LineHeight, Measure, ReaderPrefs, Typeface};
use crate::reading::{ChapterTotal, Place, Progress, ReadingState};
use crate::screens::{auth_screen, shell, source_reader};
use crate::shelf::{ShelfEntry, ShelfRow};
use crate::source_catalog::{CatalogChange, CatalogEffect};
use crate::source_index::SourceIndex;
use crate::source_session::{Ask, Landed, SourceSession};
#[cfg(not(target_arch = "wasm32"))]
use crate::store::SourceChapterRef;
use crate::store::{Profile, SourceRef, Store, ThemeMode, now_ms};
use crate::ui::paint;

/// The package version is the one release source of truth. The UI and the release scripts read
/// it from here; never hardcode a separate display version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The footer and About row share one label so a release cannot show two different versions.
pub fn version_label() -> String {
    format!("Taishan {VERSION} · local first")
}

/// A wasm heap above this is under pressure: shed caches before the hard ceiling fails the tab.
#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
const WASM_SOFT_LIMIT_BYTES: usize = 128 * 1024 * 1024;

#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
fn over_memory_soft_limit(bytes: usize) -> bool {
    bytes > WASM_SOFT_LIMIT_BYTES
}

/// Covers are the first cache to shed, but never the shelf's visible covers. A `Library` frame
/// keeps them; elsewhere a 16 MiB growth step earns one shed, not a wipe on every poll.
#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum PluginPending {
    Manifest,
    SourceLink,
    Install(String),
    Update(String),
}

struct PluginEvent {
    tag: PluginPending,
    result: Result<Value, String>,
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

    #[cfg(not(target_arch = "wasm32"))]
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

struct AuthForm {
    username: TextEdit,
    password: TextEdit,
    /// Confirmation field for account creation. Sign-in ignores it.
    pub confirm: TextEdit,
    server: TextEdit,
    error: Option<String>,
    /// Whether the password fields display their text instead of masking it.
    pub show_password: bool,
}

impl AuthForm {
    fn new(server: &str) -> Self {
        Self {
            username: TextEdit::new(""),
            password: TextEdit::new("").secure(),
            confirm: TextEdit::new("").secure(),
            server: TextEdit::new(server),
            error: None,
            show_password: false,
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
    pub(crate) fn track(&mut self, key: &str, at: ScrollPos) {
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

    /// A precise wheel delta starts a short synthesized coast. Notched wheels, macOS momentum,
    /// modified gestures, and horizontal gestures are left to Rune or the platform.
    pub(crate) fn wheel(&mut self, key: &str, ev: WheelEvent, tx: &mut Tx) -> bool {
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
        if self.key != key {
            self.stop();
            self.key = key.to_string();
            self.last_wheel = 0.0;
        }
        let dt = ((now - self.last_wheel) / 1_000.0).clamp(0.004, 0.05) as f32;
        let cap = 2_400.0;
        let delta = -ev.dy;
        let velocity = (delta / dt).clamp(-cap, cap);
        if self.last_wheel == 0.0
            || (self.velocity != 0.0 && self.velocity.signum() != velocity.signum())
        {
            self.velocity = velocity;
        } else {
            self.velocity = (self.velocity * 0.45 + velocity * 0.55).clamp(-cap, cap);
        }
        self.last_wheel = now;
        let max = if self.max > 0.0 { self.max } else { f32::MAX };
        let next = (self.offset + delta).clamp(0.0, max);
        self.offset = next;
        self.coasting = true;
        tx.scroll_to_instant(key, 0.0, next);
        tx.wake_after(Duration::from_millis(8));
        true
    }

    /// Move by a fixed key step, stopping any coast first.
    pub(crate) fn step(&mut self, key: &str, delta: f32, tx: &mut Tx) -> bool {
        self.stop();
        if self.key != key {
            self.key = key.to_string();
            self.offset = 0.0;
            self.max = 0.0;
        }
        if self.max <= 0.0 {
            self.offset = 0.0;
            return false;
        }
        let next = (self.offset + delta).clamp(0.0, self.max);
        self.offset = next;
        tx.live_only();
        tx.scroll_to_instant(key, 0.0, next);
        true
    }

    /// Advance a synthesized wheel coast. Returns whether the viewport moved.
    pub(crate) fn tick(&mut self, tx: &mut Tx) -> bool {
        if !self.coasting || self.key.is_empty() {
            return false;
        }
        if now_ms() as f64 - self.last_wheel < 55.0 {
            tx.wake_after(Duration::from_millis(8));
            return false;
        }
        self.velocity *= 0.92;
        if self.velocity.abs() < 14.0 {
            self.stop();
            return false;
        }
        let max = if self.max > 0.0 { self.max } else { f32::MAX };
        let next = (self.offset + self.velocity * 0.016).clamp(0.0, max);
        let at_end = (next <= 0.0 && self.velocity < 0.0) || (next >= max && self.velocity > 0.0);
        if at_end || (next - self.offset).abs() < 0.05 {
            self.stop();
            return false;
        }
        self.offset = next;
        tx.scroll_to_instant(&self.key, 0.0, next);
        tx.wake_after(Duration::from_millis(16));
        true
    }
}

pub struct State {
    pub screen: Screen,
    pub profile: Profile,
    pub auth_mode: AuthMode,
    auth: AuthForm,
    auth_advanced: bool,
    store: Store,
    sync: Latest<(u64, Result<SyncReply, String>)>,
    logout_job: Latest<Result<(), String>>,
    delete_job: Latest<Result<(), String>>,
    /// Invalidates in-flight auth and sync answers on sign-out, account deletion, or a fresh
    /// submit. `State` owns this; views never persist it.
    request_stamp: u64,
    pending: Option<Pending>,
    pub sync_state: SyncState,
    pub notice: Option<String>,
    /// Whether the account page is asking for a second press before deleting the account.
    pub delete_confirm: bool,
    /// Whether the account page is asking for a second press before signing out.
    pub sign_out_confirm: bool,
    /// Whether the source page is asking for a second press before marking every chapter read.
    pub mark_all_confirm: bool,
    scroll: Rc<RefCell<ScrollKinetics>>,
    reader: ReaderSession,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    memory_shed_bytes: usize,
    plugin_host: PluginHost,
    plugin_job: Latest<PluginEvent>,
    manifest_job: Latest<PluginEvent>,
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
    updating: Option<String>,
    pending_source_link: Option<SourceLink>,
    discover_repo: TextEdit,
    discover_link: TextEdit,
    library_query: TextEdit,
    covers: RefCell<CoverCache>,
    mobile: Cell<bool>,
    /// Whether the reader's typography surface is open. Transient reader UI state.
    pub(crate) typography_open: bool,
    /// Whether the reader is in transient focus mode. Not persisted.
    pub(crate) focus_mode: bool,
    source: SourceSession,
}

impl State {
    pub fn new(store: Store, server: Option<String>) -> State {
        let loaded = store.load();
        let mut profile = loaded.profile;
        let warning = loaded.notice;
        if let Some(server) = server {
            profile.server = server;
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
        let _ = plugin_host.remove("demo");
        #[cfg(not(target_arch = "wasm32"))]
        let warning = {
            let mut warning = warning;
            let (changed, notice) = seed_bundled_sources_for_profile(&mut profile, &plugin_host);
            if let Some(notice) = notice {
                warning = Some(match warning {
                    Some(existing) => format!("{existing} {notice}"),
                    None => notice,
                });
            }
            if changed && let Err(error) = store.save(&profile) {
                let notice = format!("Could not save bundled sources: {error}");
                warning = Some(match warning {
                    Some(existing) => format!("{existing} {notice}"),
                    None => notice,
                });
            }
            warning
        };
        let source_index_path = store.dir().join(source_index::INDEX_FILE);
        let (source_index, source_index_fetched_at, source_index_fetched_url) =
            source_index::load_cache(&source_index_path).map_or_else(
                || (None, 0, String::new()),
                |(index, fetched_at, url)| (Some(index), fetched_at, url),
            );
        let source_index_url = source_index::configured_url();
        let plugins_dir = plugin_host.dir().to_path_buf();
        let scroll = Rc::new(RefCell::new(ScrollKinetics::default()));
        let state = State {
            screen,
            profile,
            auth_mode: AuthMode::SignIn,
            auth,
            auth_advanced: false,
            store,
            sync: Latest::default(),
            logout_job: Latest::default(),
            delete_job: Latest::default(),
            request_stamp: 0,
            pending: None,
            sync_state,
            notice: warning,
            delete_confirm: false,
            sign_out_confirm: false,
            mark_all_confirm: false,
            scroll: scroll.clone(),
            reader: ReaderSession::new(scroll),
            memory_shed_bytes: 0,
            plugin_host,
            plugin_job: Latest::default(),
            manifest_job: Latest::default(),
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
            updating: None,
            pending_source_link: None,
            discover_repo: TextEdit::new(""),
            discover_link: TextEdit::new(""),
            library_query: TextEdit::new(""),
            covers: RefCell::new(CoverCache::default()),
            mobile: Cell::new(false),
            typography_open: false,
            focus_mode: false,
            source: SourceSession::new(plugins_dir),
        };
        state
            .plugin_host
            .set_installed(state.profile.sources.installed());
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
        self.scroll.borrow_mut().wheel(key, ev, tx)
    }

    fn scroll_reader(&mut self, delta: f32, tx: &mut Tx) {
        self.reader.step(delta, tx);
    }

    fn tick_kinetic(&mut self, tx: &mut Tx) {
        self.scroll.borrow_mut().tick(tx);
    }

    fn persist(&mut self) {
        if let Err(e) = self.store.save(&self.profile) {
            self.notice = Some(e);
        }
        self.plugin_host
            .set_installed(self.profile.sources.installed());
        self.plugin_host
            .set_session(&self.profile.server, self.profile.token.as_deref());
    }

    pub(crate) fn chapter_total(&self, key: &str) -> ChapterTotal {
        self.profile.chapter_total(key)
    }

    pub(crate) fn reading_with<'a>(&'a self, key: &str, chapters: usize) -> ReadingState<'a> {
        self.profile.reading_with(key, chapters)
    }

    pub(crate) fn reading_of<'a>(&'a self, reference: &'a SourceRef) -> ReadingState<'a> {
        self.profile.reading_of(reference)
    }

    fn outgoing_rows(&self) -> Vec<ProgressRow> {
        self.profile
            .progress
            .iter()
            .map(|(id, progress)| ProgressRow::of(id, &self.profile.device_name, progress.place()))
            .collect()
    }

    fn outgoing_library(&self) -> Vec<LibraryRow> {
        self.profile
            .shelf
            .outgoing_rows()
            .into_iter()
            .map(|row| LibraryRow {
                key: row.key,
                plugin_id: row.plugin_id,
                path: row.path,
                title: row.title,
                author: row.author,
                cover: row.cover,
                chapter_count: row.chapter_count,
                added_at: row.added_at,
                updated_at: row.updated_at,
                in_library: row.in_library,
                library_updated_at: row.library_updated_at,
            })
            .collect()
    }

    #[cfg(test)]
    fn set_progress(&mut self, novel: &str, chapter: usize, offset: f32) {
        let stamp = now_ms().max(
            self.profile
                .progress
                .get(novel)
                .map_or(0, |p| p.place().stamp())
                + 1,
        );
        let anchor = self
            .source
            .reader
            .as_ref()
            .filter(|reader| reader.key == novel && reader.chapter_index == chapter)
            .map(|_| crate::reading::Anchor {
                paragraph: self.reader.visible(),
            });
        let place = Place::new(chapter, offset, stamp);
        self.profile
            .progress
            .entry(novel.to_string())
            .or_default()
            .record(place, anchor);
    }

    fn open_reader_session(
        &mut self,
        key: &str,
        chapter: usize,
        count: usize,
    ) -> crate::reader::Save {
        self.typography_open = false;
        let paragraphs = self
            .source
            .reader
            .as_ref()
            .map_or(0, |reader| reader.paragraph_count());
        let plan = self
            .profile
            .progress
            .get(key)
            .map(|progress| progress.restore_plan(chapter, paragraphs))
            .unwrap_or_default();
        let total = ChapterTotal::of(count, self.chapter_total(key).get());
        self.reader.open(
            key.to_string(),
            chapter,
            total.get(),
            plan,
            paragraphs,
            0.0,
            0.0,
        )
    }

    fn record_save(&mut self, save: crate::reader::Save) {
        let stamp = now_ms().max(
            self.profile
                .progress
                .get(&save.key)
                .map_or(0, |progress| progress.place().stamp())
                + 1,
        );
        let place = Place::new(save.chapter, save.offset, stamp);
        self.profile
            .progress
            .entry(save.key)
            .or_default()
            .record(place, save.anchor);
    }

    fn merge_remote(&mut self, rows: Vec<ProgressRow>) {
        for row in rows {
            let Some(place) = row.place() else {
                continue;
            };
            let adopted = match self.profile.progress.get_mut(&row.novel_id) {
                Some(current) => current.adopt(place),
                None => {
                    self.profile
                        .progress
                        .insert(row.novel_id.clone(), Progress::first(place, None));
                    true
                }
            };
            if adopted {
                self.profile.last_sync_device = Some(row.device);
            }
        }
    }

    fn merge_remote_library(&mut self, rows: Vec<LibraryRow>) {
        self.profile.shelf.apply_rows(
            rows.into_iter()
                .map(|row| ShelfRow {
                    key: row.key,
                    plugin_id: row.plugin_id,
                    path: row.path,
                    title: row.title,
                    author: row.author,
                    cover: row.cover,
                    chapter_count: row.chapter_count,
                    added_at: row.added_at,
                    updated_at: row.updated_at,
                    in_library: row.in_library,
                    library_updated_at: row.library_updated_at,
                })
                .collect(),
        );
    }

    /// Prepare the reader for a saved place: prefer the local paragraph anchor, fall back to
    /// the sync-safe fractional offset. Returns the fractional offset.
    #[cfg(not(target_arch = "wasm32"))]
    fn restore_reader_place(&mut self, key: &str, chapter: usize) -> f32 {
        let count = self.chapter_total(key).get();
        self.open_reader_session(key, chapter, count).offset
    }

    fn save_reading_place(&mut self) {
        if let Some(save) = self.reader.save() {
            self.record_save(save);
            self.persist();
        }
    }

    /// Save the place, then drop the open chapter's text and layout state. Reopening the
    /// chapter restores from the saved place as it does after a restart.
    fn leave_reader(&mut self) {
        if self.screen != Screen::SourceReader {
            return;
        }
        if let Some(save) = self.reader.leave() {
            self.record_save(save);
            self.persist();
        }
        self.typography_open = false;
        self.focus_mode = false;
        self.source.reader = None;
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
        let stamp = self.request_stamp;
        self.pending = Some(Pending::Sync);
        self.sync_state = SyncState::Syncing;
        self.sync.request(
            (stamp, base, token, device, rows, library),
            |(stamp, base, token, device, rows, library)| {
                (
                    stamp,
                    Api::new(base, Some(token)).sync(&device, rows, library),
                )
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
            self.apply_catalog(CatalogChange::StartLink(entry.link));
        }
    }

    fn request_manifest(&mut self) {
        self.apply_catalog(CatalogChange::RefreshManifests);
    }

    fn install_source_link(&mut self) {
        let input = self.discover_link.text.trim().to_string();
        match parse_source_link(&input) {
            Ok(link) => {
                self.discover_link.clear();
                self.apply_catalog(CatalogChange::StartLink(link));
            }
            Err(e) => self.notice = Some(e),
        }
    }

    fn request_source_link_job(&mut self, link: SourceLink) {
        let dir = self.plugin_host.dir().to_path_buf();
        self.pending_source_link = Some(link.clone());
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
            PluginPending::Update(meta.id.clone())
        } else {
            PluginPending::Install(meta.id.clone())
        };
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

    fn apply_catalog(&mut self, change: CatalogChange) {
        let flow = self.profile.sources.apply(change);
        if let Some(notice) = flow.notice {
            self.notice = Some(notice);
        }
        if flow.save {
            self.persist();
        }
        for effect in flow.effects {
            match effect {
                CatalogEffect::FetchManifests(urls) => self.request_manifest_job(urls),
                CatalogEffect::FetchLink(link) => self.request_source_link_job(link),
                CatalogEffect::Install(meta) => self.request_install(meta),
                CatalogEffect::Update(meta) => self.request_update(meta),
            }
        }
    }

    fn request_manifest_job(&mut self, urls: Vec<String>) {
        let dir = self.plugin_host.dir().to_path_buf();
        self.manifest_job.request((dir, urls), |(dir, urls)| {
            let host = PluginHost::new(dir);
            let result = host.fetch_manifests(&urls);
            PluginEvent {
                tag: PluginPending::Manifest,
                result: serde_json::to_value(result)
                    .map_err(|e| format!("Could not encode sources: {e}")),
            }
        });
    }

    fn finish_plugin(&mut self, event: PluginEvent) -> bool {
        let updated = matches!(&event.tag, PluginPending::Update(_));
        match event.tag {
            PluginPending::SourceLink => {
                let link = self.pending_source_link.take();
                match (event.result, link) {
                    (Ok(value), Some(link)) => {
                        match serde_json::from_value::<ManifestResult>(value) {
                            Ok(result) => {
                                self.apply_catalog(CatalogChange::LinkFetched { link, result })
                            }
                            Err(e) => {
                                self.notice = Some(format!("Invalid source link answer: {e}"));
                            }
                        }
                    }
                    (Err(e), _) => self.notice = Some(e),
                    (Ok(_), None) => {}
                }
                true
            }
            PluginPending::Manifest => {
                match event.result.and_then(|value| {
                    serde_json::from_value::<ManifestResult>(value)
                        .map_err(|e| format!("Invalid source catalog: {e}"))
                }) {
                    Ok(result) => self.apply_catalog(CatalogChange::ManifestsFetched(result)),
                    Err(e) => self.notice = Some(e),
                }
                true
            }
            PluginPending::Install(id) | PluginPending::Update(id) => {
                if updated {
                    self.updating = None;
                }
                match event.result.and_then(|value| {
                    serde_json::from_value::<InstalledPlugin>(value)
                        .map_err(|e| format!("Invalid installed source: {e}"))
                }) {
                    Ok(plugin) => self.apply_catalog(CatalogChange::Installed(plugin)),
                    Err(e) => self.apply_catalog(CatalogChange::InstallFailed { id, error: e }),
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
        self.covers.borrow_mut().cover(CoverRequest {
            source,
            url,
            size_pt: width,
            scale,
        })
    }

    fn apply_source(&mut self, landed: Landed) -> bool {
        match landed {
            Landed::View => true,
            Landed::Novel => {
                self.screen = Screen::SourceNovel;
                self.remember_source_ref();
                true
            }
            Landed::Page => {
                self.remember_source_ref();
                true
            }
            Landed::Chapter { key, index, count } => {
                self.covers.borrow_mut().tick(CoverScope::Reader);
                let save = self.open_reader_session(&key, index, count);
                self.record_save(save);
                self.screen = Screen::SourceReader;
                self.mark_chapter_read(&key, index);
                self.persist();
                self.request_sync();
                true
            }
        }
    }

    fn remember_source_ref(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
        let should_sync = self.profile.shelf.remember(ShelfEntry {
            key: &novel.key,
            plugin_id: &plugin.id,
            path: &novel.meta.path,
            title: &novel.meta.name,
            author: novel.meta.author.as_deref(),
            cover: novel.meta.cover.as_deref(),
            chapters: &novel.chapters,
            page: novel.page,
            total_pages: novel.total_pages,
        });
        self.persist();
        if should_sync && self.profile.signed_in() {
            self.request_sync();
        }
    }

    fn mark_chapter_read(&mut self, key: &str, chapter: usize) -> bool {
        let total = self.profile.chapter_total(key);
        self.profile.shelf.mark_chapter_read(key, chapter, total)
    }

    fn mark_all_chapters_read(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let key = novel.key.clone();
        let total = ChapterTotal::of(novel.chapters.len(), 0);
        if self.profile.shelf.mark_all_chapters_read(&key, total) {
            self.notice = Some("Marked all chapters read.".into());
            self.persist();
        }
    }

    #[allow(clippy::too_many_arguments)]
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
        let affected = self.profile.shelf.set_membership(
            key,
            plugin_id,
            path,
            title,
            cover,
            chapter_count,
            in_library,
        );
        if in_library {
            self.notice = Some("Added to library.".into());
        } else if affected {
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

    /// Open a source's browse page and remember where the reader came from, so the story's
    /// back control and the shell's mobile tabs return to the right surface.
    pub(crate) fn open_source_from(&mut self, origin: Screen, plugin: InstalledPlugin) {
        self.source.cancel();
        self.mark_all_confirm = false;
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
        self.source.origin = Some(origin);
        self.screen = Screen::SourceBrowse;
        self.source.ask(Ask::Popular);
    }

    fn open_source_novel(&mut self, plugin_id: String, path: String) {
        // Keep the origin chosen by the browse entry point; only a direct novel open defaults to
        // the source browser.
        if self.source.origin.is_none() {
            self.source.origin = Some(Screen::SourceBrowse);
        }
        self.source.ask(Ask::Novel { plugin_id, path });
    }

    fn open_source_chapter(&mut self, index: usize) {
        self.mark_all_confirm = false;
        self.source.ask(Ask::Chapter(index));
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
        self.discover_repo.clear();
        self.apply_catalog(CatalogChange::AddRepository(url));
    }

    fn remove_repository(&mut self, url: &str) {
        self.apply_catalog(CatalogChange::RemoveRepository(url.to_string()));
    }

    fn rollback_plugin(&mut self, id: &str) {
        let Some(plugin) = self.profile.sources.view().installed_source(id).cloned() else {
            return;
        };
        if plugin.previous.is_none() {
            self.notice = Some("No previous build is available for this source.".into());
            return;
        }
        if let Err(error) = self.plugin_host.restore_previous(id) {
            self.notice = Some(error);
            return;
        }
        self.apply_catalog(CatalogChange::RestorePrevious(id.to_string()));
    }

    fn remove_plugin(&mut self, id: &str) {
        if let Err(e) = self.plugin_host.remove(id) {
            self.notice = Some(e);
            return;
        }
        self.apply_catalog(CatalogChange::ForgetInstalled(id.to_string()));
    }

    fn update_candidate(&self, plugin: &InstalledPlugin) -> Option<PluginMeta> {
        self.profile.sources.view().update_for(plugin).cloned()
    }

    fn update_catalog_plugin(&mut self, id: &str) {
        self.apply_catalog(CatalogChange::InstallFromCatalog(id.to_string()));
    }

    /// Test entry point: open an installed source's browse page from the shelf.
    #[cfg(test)]
    fn open_source_by_id(&mut self, id: &str) {
        if let Some(plugin) = self.profile.sources.view().installed_source(id).cloned() {
            self.open_source_from(Screen::SourceBrowse, plugin);
        }
    }

    fn open_source_ref(&mut self, key: &str) {
        self.source.cancel();
        self.mark_all_confirm = false;
        let Some(reference) = self.profile.source_refs.get(key).cloned() else {
            return;
        };
        let Some(plugin) = self
            .profile
            .sources
            .view()
            .installed_source(&reference.plugin_id)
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
            self.source.ask(Ask::Novel { plugin_id, path });
        }
    }

    fn continue_source_ref(&mut self, key: &str) {
        let chapter = self
            .profile
            .progress
            .get(key)
            .map(|progress| progress.place().chapter());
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
            self.source.ask(Ask::Page(page));
        }
    }

    fn source_next_page(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let page = (self.source.page + 1).min(novel.total_pages.max(1));
        if page != self.source.page {
            self.source.page = page;
            self.source.ask(Ask::Page(page));
        }
    }

    fn submit_auth(&mut self) {
        // Enter in either field must not replace a request that already owns the wire.
        if matches!(self.sync_state, SyncState::SigningIn) {
            return;
        }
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
        if self.auth_mode == AuthMode::Create && password != self.auth.confirm.text {
            self.auth.error = Some("Passwords do not match.".into());
            return;
        }
        let base = normalize_base(&self.auth.server.text);
        self.profile.server = base.clone();
        let mode = self.auth_mode;
        let device = self.profile.device_name.clone();
        let rows = self.outgoing_rows();
        let library = self.outgoing_library();
        self.request_stamp = self.request_stamp.wrapping_add(1);
        let stamp = self.request_stamp;
        self.auth.error = None;
        self.pending = Some(Pending::Auth);
        self.sync_state = SyncState::SigningIn;
        #[cfg(any(test, debug_assertions))]
        mark_auth("start");
        self.sync.request(
            (stamp, mode, base, username, password, device, rows, library),
            |(stamp, mode, base, username, password, device, rows, library)| {
                let api = Api::new(base, None);
                let reply = match mode {
                    AuthMode::SignIn => api.login(&username, &password, &device, rows, library),
                    AuthMode::Create => api.register(&username, &password, &device, rows, library),
                };
                (stamp, reply)
            },
        );
    }

    fn finish_request(&mut self, stamp: u64, result: Result<SyncReply, String>) -> bool {
        // A reply from before sign-out, account deletion, or a newer submit has nothing to say.
        if stamp != self.request_stamp {
            return false;
        }
        let pending = self.pending.take();
        #[cfg(any(test, debug_assertions))]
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
                self.auth.confirm.clear();
                self.auth.show_password = false;
                self.sign_out_confirm = false;
                self.mark_all_confirm = false;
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
            self.reader.preserve_place();
            self.profile.font_scale = (next * 100.0).round() / 100.0;
            self.persist();
        }
    }

    fn change_reader_prefs(&mut self, change: impl FnOnce(&mut ReaderPrefs)) {
        let mut prefs = self.profile.reader_prefs;
        change(&mut prefs);
        if self.profile.reader_prefs != prefs {
            self.reader.preserve_place();
            self.profile.reader_prefs = prefs;
            self.persist();
        }
    }

    fn set_line_height(&mut self, line_height: LineHeight) {
        self.change_reader_prefs(|prefs| prefs.line_height = line_height);
    }

    fn set_typeface(&mut self, typeface: Typeface) {
        self.change_reader_prefs(|prefs| prefs.typeface = typeface);
    }

    fn set_measure(&mut self, measure: Measure) {
        self.change_reader_prefs(|prefs| prefs.measure = measure);
    }

    fn set_alignment(&mut self, alignment: Alignment) {
        self.change_reader_prefs(|prefs| prefs.alignment = alignment);
    }

    /// Return text size, leading, typeface, measure, and alignment to the page a fresh profile
    /// gets. Theme, progress, shelf membership, and sync state are untouched.
    fn reset_reader_typography(&mut self) {
        if self.profile.reader_prefs != ReaderPrefs::default()
            || (self.profile.font_scale - 1.0).abs() > f32::EPSILON
        {
            self.reader.preserve_place();
            self.profile.reader_prefs = ReaderPrefs::default();
            self.profile.font_scale = 1.0;
            self.persist();
        }
    }

    fn toggle_focus_mode(&mut self, tx: &mut Tx) {
        if self.screen != Screen::SourceReader {
            return;
        }
        self.reader.preserve_place();
        self.typography_open = false;
        self.focus_mode = !self.focus_mode;
        if !self.focus_mode {
            self.reader.reveal_chrome();
        }
        tx.toggle_full_screen();
    }

    /// Leave the reader, returning the native window from focus full screen first when needed.
    fn leave_reader_request(&mut self, tx: &mut Tx) {
        if self.focus_mode {
            tx.toggle_full_screen();
        }
        self.leave_reader();
    }

    fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.profile.theme_mode() != mode || !self.profile.theme_set {
            self.profile.set_theme_mode(mode);
            self.persist();
        }
    }

    /// Revoke the server session best-effort, but always forget the local account even when the
    /// server is unreachable.
    fn sign_out(&mut self) {
        self.sign_out_confirm = false;
        self.mark_all_confirm = false;
        let token = self.profile.token.clone();
        let base = normalize_base(&self.profile.server);
        self.forget_account(None);
        if let Some(token) = token {
            self.logout_job.request((base, token), |(base, token)| {
                Api::new(base, None).logout(&token)
            });
        }
    }

    /// Drop the local account and every piece of remote-derived state. In-flight answers are
    /// invalidated before they can reinstall the profile or shelf.
    fn forget_account(&mut self, notice: Option<String>) {
        self.profile.username = None;
        self.profile.token = None;
        self.profile.last_sync_at = None;
        self.profile.last_sync_device = None;
        self.sync_state = SyncState::Local;
        self.pending = None;
        self.request_stamp = self.request_stamp.wrapping_add(1);
        // A landed-but-untaken answer must not survive the stamp bump either.
        self.sync.cancel();
        // A deletion confirmed before this sign-out may still finish on the server, but its
        // answer must not clear a session created afterwards.
        self.delete_job.cancel();
        self.delete_confirm = false;
        self.sign_out_confirm = false;
        self.mark_all_confirm = false;
        self.persist();
        self.screen = Screen::Auth;
        self.auth_mode = AuthMode::SignIn;
        self.auth.error = None;
        self.auth.server.replace_text(&self.profile.server);
        self.auth.password.clear();
        self.auth.confirm.clear();
        self.auth.show_password = false;
        if let Some(notice) = notice {
            self.notice = Some(notice);
        }
    }

    /// Delete the remote account. The view asks for a second press before calling this.
    fn delete_account(&mut self) {
        self.delete_confirm = false;
        // A second confirmation while the first answer is on the wire would race a 401 from the
        // already-deleted account, so only one deletion owns the slot.
        if self.deleting() {
            return;
        }
        let Some(token) = self.profile.token.clone() else {
            self.auth.error = Some("Sign in to delete an account.".into());
            return;
        };
        let base = normalize_base(&self.profile.server);
        // Deletion now owns the wire, and the canceled request cannot settle. Fall back to the
        // last known sync so a failed deletion does not leave a permanent "Syncing…" label.
        if matches!(self.sync_state, SyncState::Syncing | SyncState::SigningIn) {
            self.sync_state = match self.profile.last_sync_at {
                Some(at) => SyncState::Synced { at },
                None => SyncState::Local,
            };
        }
        self.pending = None;
        self.request_stamp = self.request_stamp.wrapping_add(1);
        self.sync.cancel();
        self.delete_job.request((base, token), |(base, token)| {
            Api::new(base, None).delete_account(&token)
        });
    }

    fn deleting(&self) -> bool {
        self.delete_job.is_pending()
    }

    fn finish_delete(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.forget_account(Some("Your account and synced data were deleted.".into()));
                true
            }
            Err(e) => {
                self.notice = Some(e.clone());
                self.auth.error = Some(e);
                true
            }
        }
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
#[cfg(any(test, debug_assertions))]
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
        let reader = s.reader.clone();
        let hide =
            wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || reader.request_save());
        if let Some(window) = web_sys::window() {
            let _ =
                window.add_event_listener_with_callback("pagehide", hide.as_ref().unchecked_ref());
            let _ = window.add_event_listener_with_callback("blur", hide.as_ref().unchecked_ref());
        }
        hide.forget();
        let reader = s.reader.clone();
        let visible =
            wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || reader.request_save());
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            let _ = document.add_event_listener_with_callback(
                "visibilitychange",
                visible.as_ref().unchecked_ref(),
            );
        }
        visible.forget();
    }
    s.covers.borrow_mut().install(waker.clone());
    s.source.set_waker(waker.clone());
    s.sync.set_waker(waker.clone());
    s.logout_job.set_waker(waker.clone());
    s.delete_job.set_waker(waker.clone());
    s.plugin_job.set_waker(waker.clone());
    s.manifest_job.set_waker(waker.clone());
    s.update_job.set_waker(waker.clone());
    s.link_job.set_waker(waker.clone());
    s.source_index_job.set_waker(waker);
    if !s.profile.sources.repositories().is_empty() {
        s.request_manifest();
    }
    // Scenes carry a fictional session and must not hit the network while rendering stills.
    if s.profile.signed_in() && s.profile.token.as_deref() != Some("demo-token") {
        s.request_sync();
    }
}

pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    if s.screen == Screen::SourceReader {
        let motion = s.reader.poll_motion();
        if let Some(y) = motion.move_to
            && let Some(reader) = s.source.reader.as_ref()
        {
            let key = format!("source-reader-scroll-{}", reader.chapter_index);
            tx.scroll_to_instant(&key, 0.0, y.max(0.0));
        }
    }
    s.tick_kinetic(tx);
    if s.screen == Screen::SourceReader
        && let Some(save) = s.reader.poll_save(now_ms() as f64)
    {
        s.record_save(save);
        s.persist();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = core::arch::wasm32::memory_size(0) * 65_536;
        if over_memory_soft_limit(bytes) && should_shed_covers(bytes, s.memory_shed_bytes, s.screen)
        {
            // Covers are the first cache to shed; the visible frame's text and layout stay.
            s.memory_shed_bytes = bytes;
            s.covers.borrow_mut().tick(CoverScope::Reader);
        }
    }

    if let Some((stamp, result)) = s.sync.take() {
        changed |= s.finish_request(stamp, result);
    }
    // Revocation is best-effort: a failure never blocks the local sign-out that already ran.
    if let Some(result) = s.logout_job.take() {
        drop(result);
    }
    if let Some(result) = s.delete_job.take() {
        changed |= s.finish_delete(result);
    }
    if let Some(event) = s.plugin_job.take() {
        changed |= s.finish_plugin(event);
    }
    if let Some(event) = s.manifest_job.take() {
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
    while let Some(landed) = s.source.landed() {
        changed |= s.apply_source(landed);
    }
    let cover_scope = if s.screen == Screen::SourceReader {
        CoverScope::Reader
    } else {
        CoverScope::Drawing {
            phone: s.mobile.get(),
        }
    };
    changed |= s.covers.borrow_mut().tick(cover_scope);
    changed
}

pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        return match s.screen {
            Screen::Account | Screen::Discover | Screen::Settings => {
                s.screen = Screen::Library;
                s.delete_confirm = false;
                s.sign_out_confirm = false;
                s.mark_all_confirm = false;
                true
            }
            // Signing in is optional, so Escape always returns to the local shelf.
            Screen::Auth => {
                s.screen = Screen::Library;
                s.auth.show_password = false;
                true
            }
            Screen::SourceReader if s.typography_open => {
                s.typography_open = false;
                true
            }
            Screen::SourceReader if s.focus_mode => {
                s.toggle_focus_mode(tx);
                true
            }
            Screen::SourceReader => {
                s.leave_reader_request(tx);
                true
            }
            Screen::SourceNovel => {
                s.sign_out_confirm = false;
                s.mark_all_confirm = false;
                s.screen = s.source.origin.unwrap_or(Screen::SourceBrowse);
                true
            }
            Screen::SourceBrowse => {
                s.sign_out_confirm = false;
                s.mark_all_confirm = false;
                s.screen = s.source.origin.unwrap_or(Screen::Discover);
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
    s.mobile.set(p.mobile);
    let body = match s.screen {
        Screen::Auth => auth_screen(s, p),
        Screen::SourceReader => source_reader(s, p),
        _ => shell(s, p),
    };
    col().key("app").w_full().h_full().fill(p.t.bg).child(body)
}

// ---------------------------------------------------------------- scenes
// Headless scene fixtures for `--scene`/`--list-scenes`. Native-only: the web bundle has no
// demo data and no scene tooling.

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn scene_library(s: &mut State) {
    signed_in(s);
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_library_sources(s: &mut State) {
    scene_library(s);
    s.profile.source_refs.clear();
    s.profile.progress.clear();
    s.profile.sources.replace_installed(vec![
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
    ]);
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_account(s: &mut State) {
    scene_library(s);
    s.screen = Screen::Account;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_settings(s: &mut State) {
    scene_library(s);
    s.screen = Screen::Settings;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_settings_light(s: &mut State) {
    scene_settings(s);
    s.profile.theme_mode = Some(ThemeMode::Light);
    s.profile.theme_set = true;
    s.profile.dark = false;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_discover(s: &mut State) {
    signed_in(s);
    s.screen = Screen::Discover;
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn scene_create(s: &mut State) {
    scene_auth(s);
    s.auth_mode = AuthMode::Create;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_auth_server(s: &mut State) {
    scene_auth(s);
    s.auth_advanced = true;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_auth_error(s: &mut State) {
    scene_auth(s);
    s.auth.error = Some("Incorrect username or password.".into());
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_auth_dark(s: &mut State) {
    scene_auth(s);
    s.profile.dark = true;
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn fixture_chapters() -> Vec<ChapterItem> {
    (1..=12)
        .map(|i| ChapterItem {
            name: format!("The Road Ends {i}"),
            path: format!("/one/{i}"),
            ..ChapterItem::default()
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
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
            s.profile
                .progress
                .insert(key, Progress::first(Place::new(3, 0.35, 2), None));
        }
    }
    s.screen = Screen::Library;
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_source_browse(s: &mut State) {
    scene_library(s);
    let plugin = fixture_plugin();
    s.profile.sources.replace_installed(vec![plugin.clone()]);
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn scene_library_list(s: &mut State) {
    scene_library_added(s);
    s.profile.set_library_view(crate::store::LibraryView::List);
    s.profile.set_library_sort(crate::store::LibrarySort::Title);
}

#[cfg(not(target_arch = "wasm32"))]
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
    let key = novel.key.clone();
    s.source.reader = Some(SourceReaderView::from_text(
        key.clone(),
        novel.meta.name.clone(),
        index,
        chapter,
        "The road had been gone for three days before the map noticed.\n\nMira walked until the hills flattened, then until they did not. The paper in her coat whispered against its folds, still certain of a country that had stopped answering.\n\nAt dusk she found a signpost with no sign and a bench with no road. She sat, because the bench asked nothing of her.",
    ));
    s.restore_reader_place(&key, index);
    s.screen = Screen::SourceReader;
}

/// The repeatable long-chapter fixture: 3,000 paragraphs, used by reader virtualization and
/// progress tests so their cost is a property of the fixture, not of a real source.
#[cfg(not(target_arch = "wasm32"))]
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
    let key = reader.key.clone();
    s.source.reader = Some(reader);
    s.restore_reader_place(&key, index);
    s.screen = Screen::SourceReader;
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn scene_offline(s: &mut State) {
    scene_library(s);
    s.sync_state = SyncState::Error(format!("Could not reach {}", crate::net::DEFAULT_SYNC_URL));
}

#[cfg(not(target_arch = "wasm32"))]
type Scene = (&'static str, fn(&mut State));

#[cfg(not(target_arch = "wasm32"))]
pub fn scenes() -> &'static [Scene] {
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

/// The web bundle carries no demo scenes; `--scene`/`--list-scenes` are native tooling.
#[cfg(target_arch = "wasm32")]
pub fn scenes() -> &'static [(&'static str, fn(&mut State))] {
    &[]
}

#[cfg(target_arch = "wasm32")]
#[allow(deprecated)]
#[wasm_bindgen::prelude::wasm_bindgen(jspi)]
pub fn start_web() {
    console_error_panic_hook::set_once();
    rune::task::start_runners();
    rune::App::new(spec()).font_url_later("Literata.ttf").run();
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((360.0, 560.0)),
        scenes: scenes(),
        fonts: fonts::FONTS,
        families: fonts::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Taishan — web serial reader", (1180.0, 780.0), init, view)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
