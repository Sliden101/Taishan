//! Taishan: a web-serial reader with accounts and cross-device progress, drawn with Rune.
//!
//! Local-first: reading position and preferences live in one JSON file and work offline. Signing
//! in adds `taishan-sync` (`src/server.rs`), which merges progress rows last-write-wins, so opening
//! a story on another device continues exactly where this one stopped.

pub mod catalog;
pub mod net;
pub mod plugins;
pub mod server;
pub mod store;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use rune::tok::{self, motion, radius};
use rune::{
    AppSpec, Color, Cursor, Cx, El, Key, KeyEvent, Latest, Live, ScrollPos, ScrollSpec, TextEdit,
    TextStyle, Tx, WheelEvent, col, el, oklch, oklcha, row, text, text_input,
};

use serde_json::Value;
use taishan_plugin_api::{
    ChapterItem, NovelItem, Request as PluginRequest, SourceNovel, SourcePage,
};

use crate::catalog::{NOVELS, Novel};
use crate::net::{Api, ProgressRow, SyncReply, normalize_base};
use crate::plugins::{InstalledPlugin, PluginHost, PluginMeta};
use crate::store::{Profile, Progress, SourceChapterRef, SourceRef, Store, now_ms};

const ACCENT_HUE: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Auth,
    Library,
    Detail,
    Reader,
    Account,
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
    Install,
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

#[derive(Clone, Debug, Default)]
struct SourceNovelView {
    meta: SourceNovel,
    chapters: Vec<ChapterItem>,
    page: u32,
    total_pages: u32,
    key: String,
}

#[derive(Clone, Debug)]
struct SourceReaderView {
    key: String,
    novel_title: String,
    chapter_index: usize,
    chapter_title: String,
    paragraphs: Vec<String>,
}

#[derive(Default)]
struct SourceState {
    plugin: Option<InstalledPlugin>,
    browse: Vec<NovelItem>,
    query: TextEdit,
    page: u32,
    latest: bool,
    loading: bool,
    error: Option<String>,
    novel: Option<SourceNovelView>,
    reader: Option<SourceReaderView>,
    pending_chapter: Option<usize>,
    pending_page: Option<u32>,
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
struct ScrollKinetics {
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
    pub selected: usize,
    pub chapter: usize,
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
    progress: Live<f32>,
    last_saved_frac: f32,
    last_tick: f64,
    plugin_host: PluginHost,
    plugin_catalog: Vec<PluginMeta>,
    plugin_job: Latest<PluginEvent>,
    plugin_pending: Option<PluginPending>,
    discover_repo: TextEdit,
    source: SourceState,
}

impl State {
    pub fn new(store: Store, server: Option<String>) -> State {
        let (mut profile, warning) = store.load();
        profile.ensure_identity();
        let stripped = profile.remove_seeded_data();
        if stripped {
            let _ = store.save(&profile);
        }
        if let Some(server) = server {
            profile.server = server;
        }
        let auth = AuthForm::new(&profile.server);
        let sync_state = if profile.signed_in() {
            SyncState::Syncing
        } else {
            SyncState::Local
        };
        let screen = if profile.signed_in() {
            Screen::Library
        } else {
            Screen::Auth
        };
        let plugin_host = PluginHost::new(store_plugins_dir(&store));
        if stripped {
            let _ = plugin_host.remove("demo");
        }
        State {
            screen,
            selected: 0,
            chapter: 0,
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
            progress: Live::new(0.0),
            last_saved_frac: -1.0,
            last_tick: -10.0,
            plugin_host,
            plugin_catalog: Vec::new(),
            plugin_job: Latest::default(),
            plugin_pending: None,
            discover_repo: TextEdit::new(""),
            source: SourceState {
                page: 1,
                ..SourceState::default()
            },
        }
    }

    fn novel(&self) -> &'static Novel {
        &NOVELS[self.selected.min(NOVELS.len() - 1)]
    }

    fn scroll_key(&self) -> String {
        format!("reader-scroll-{}", self.chapter)
    }

    /// Wheel scrolling with a short native-feeling coast after the wheel stops. Rune already
    /// coasts on macOS through the system's momentum events; elsewhere winit reports no
    /// momentum, so the app supplies it.
    fn kinetic_wheel(&mut self, key: &str, ev: WheelEvent, tx: &mut Tx) -> bool {
        if cfg!(target_os = "macos")
            || ev.momentum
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
        let cap = if ev.precise { 2_400.0 } else { 900.0 };
        let scale = if ev.precise { 1.0 } else { 0.45 };
        let delta = -ev.dy;
        let velocity = (delta / dt * scale).clamp(-cap, cap);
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

    fn set_progress(&mut self, novel: &str, chapter: usize, offset: f32) {
        let stamp = now_ms().max(self.profile.progress.get(novel).map_or(0, |p| p.updated_at) + 1);
        self.profile.progress.insert(
            novel.to_string(),
            Progress {
                chapter,
                offset: offset.clamp(0.0, 1.0),
                updated_at: stamp,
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
                    },
                );
            }
            self.profile.last_sync_device = Some(row.device);
        }
    }

    fn save_reading_place(&mut self) {
        let (key, chapter) = match self.screen {
            Screen::Reader => (self.novel().id.to_string(), self.chapter),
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

    fn request_sync(&mut self) {
        let (Some(token), Some(_)) = (self.profile.token.clone(), self.profile.username.clone())
        else {
            self.sync_state = SyncState::Local;
            return;
        };
        let base = normalize_base(&self.profile.server);
        let rows = self.outgoing_rows();
        let device = self.profile.device_name.clone();
        self.pending = Some(Pending::Sync);
        self.sync_state = SyncState::Syncing;
        self.sync.request(
            (base, token, device, rows),
            |(base, token, device, rows)| Api::new(base, Some(token)).sync(&device, rows),
        );
    }

    fn request_manifest(&mut self) {
        if self.profile.repositories.is_empty() {
            self.plugin_catalog.clear();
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

    fn request_install(&mut self, meta: PluginMeta) {
        let dir = self.plugin_host.dir().to_path_buf();
        self.plugin_pending = Some(PluginPending::Install);
        self.notice = Some(format!("Installing {}…", meta.name));
        self.plugin_job.request((dir, meta), |(dir, meta)| {
            let host = PluginHost::new(dir);
            PluginEvent {
                tag: PluginPending::Install,
                result: host.install(&meta).and_then(|plugin| {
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

    fn finish_plugin(&mut self, event: PluginEvent) -> bool {
        match event.tag {
            PluginPending::Manifest => {
                if let Ok(value) = event.result {
                    if let Ok(plugins) =
                        serde_json::from_value::<Vec<PluginMeta>>(value["plugins"].clone())
                    {
                        self.plugin_catalog = plugins;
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
            PluginPending::Install => {
                match event.result.and_then(|value| {
                    serde_json::from_value::<InstalledPlugin>(value)
                        .map_err(|e| format!("Invalid installed source: {e}"))
                }) {
                    Ok(plugin) => {
                        self.notice = Some(format!("{} is ready.", plugin.name));
                        self.profile.plugins.retain(|p| p.id != plugin.id);
                        self.profile.plugins.push(plugin);
                        self.persist();
                    }
                    Err(e) => self.notice = Some(e),
                }
                true
            }
            PluginPending::Popular | PluginPending::Search => {
                self.source.loading = false;
                match event.result.and_then(|value| {
                    serde_json::from_value::<Vec<NovelItem>>(value)
                        .map_err(|e| format!("Invalid source answer: {e}"))
                }) {
                    Ok(novels) => {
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
                    Ok(meta) => {
                        let key = source_key(
                            self.source.plugin.as_ref().map_or("source", |p| &p.id),
                            &meta.path,
                        );
                        let total_pages = meta.total_pages.max(1);
                        let chapters = meta.chapters.clone();
                        self.source.novel = Some(SourceNovelView {
                            meta,
                            chapters,
                            page: 1,
                            total_pages,
                            key,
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
                            let paragraphs = text
                                .split("\n\n")
                                .map(str::trim)
                                .filter(|p| !p.is_empty())
                                .map(str::to_string)
                                .collect::<Vec<_>>();
                            self.source.reader = Some(SourceReaderView {
                                key: key.clone(),
                                novel_title,
                                chapter_index: index,
                                chapter_title,
                                paragraphs,
                            });
                            let offset = self
                                .profile
                                .progress
                                .get(&key)
                                .filter(|p| p.chapter == index)
                                .map_or(0.0, |p| p.offset.clamp(0.0, 0.96));
                            self.scroll_frac.set(offset);
                            self.last_saved_frac = -1.0;
                            self.want_y.set(None);
                            self.restore.set((offset > 0.005).then_some(offset));
                            self.progress
                                .set((index as f32 + offset) / chapter_count as f32);
                            self.screen = Screen::SourceReader;
                            self.set_progress(&key, index, offset);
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

    fn remember_source_ref(&mut self) {
        let Some(novel) = self.source.novel.as_ref() else {
            return;
        };
        let Some(plugin) = self.source.plugin.as_ref() else {
            return;
        };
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
            if let Some(existing) = self.profile.source_refs.get(&novel.key) {
                chapters = existing.chapters.clone();
            }
        }
        let reference = SourceRef {
            key: novel.key.clone(),
            plugin_id: plugin.id.clone(),
            path: novel.meta.path.clone(),
            title: novel.meta.name.clone(),
            author: novel.meta.author.clone(),
            chapters,
            page: novel.page.to_string(),
            total_pages: novel.total_pages,
            updated_at: now_ms(),
        };
        self.profile
            .source_refs
            .insert(reference.key.clone(), reference);
        self.persist();
    }

    fn open_source(&mut self, plugin: InstalledPlugin) {
        self.source.plugin = Some(plugin);
        self.source.browse.clear();
        self.source.novel = None;
        self.source.reader = None;
        self.source.page = 1;
        self.source.query = TextEdit::new("");
        self.source.error = None;
        self.screen = Screen::SourceBrowse;
        self.request_popular();
    }

    fn open_source_novel(&mut self, plugin_id: String, path: String) {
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
        self.persist();
        self.request_manifest();
    }

    fn remove_plugin(&mut self, id: &str) {
        if let Err(e) = self.plugin_host.remove(id) {
            self.notice = Some(e);
            return;
        }
        self.profile.plugins.retain(|p| p.id != id);
        self.persist();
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
            self.screen = Screen::Discover;
            return;
        };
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
            chapters: chapters.clone(),
            total_pages,
            ..SourceNovel::default()
        };
        self.source.plugin = Some(plugin);
        self.source.novel = Some(SourceNovelView {
            meta,
            chapters,
            page: reference.page.parse().unwrap_or(1),
            total_pages,
            key: reference.key.clone(),
        });
        self.source.page = reference.page.parse().unwrap_or(1);
        let index = self.profile.progress.get(key).map_or(0, |p| p.chapter);
        self.screen = Screen::SourceNovel;
        self.open_source_chapter(index);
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
        self.auth.error = None;
        self.pending = Some(Pending::Auth);
        self.sync_state = SyncState::SigningIn;
        self.sync.request(
            (mode, base, username, password, device, rows),
            |(mode, base, username, password, device, rows)| {
                let api = Api::new(base, None);
                match mode {
                    AuthMode::SignIn => api.login(&username, &password, &device, rows),
                    AuthMode::Create => api.register(&username, &password, &device, rows),
                }
            },
        );
    }

    fn finish_request(&mut self, result: Result<SyncReply, String>) -> bool {
        let pending = self.pending.take();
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

    fn open_detail(&mut self, index: usize) {
        self.save_reading_place();
        self.selected = index.min(NOVELS.len() - 1);
        self.screen = Screen::Detail;
    }

    fn open_reader(&mut self, index: usize, chapter: usize) {
        self.save_reading_place();
        self.selected = index.min(NOVELS.len() - 1);
        let chapters = self.novel().chapters.len().max(1);
        self.chapter = chapter.min(chapters - 1);
        let saved = self
            .profile
            .progress
            .get(self.novel().id)
            .cloned()
            .unwrap_or_default();
        let (saved_chapter, offset) = (saved.chapter, saved.offset);
        let offset = if saved_chapter == self.chapter {
            offset.clamp(0.0, 0.96)
        } else {
            0.0
        };
        self.scroll_frac.set(offset);
        self.last_saved_frac = -1.0;
        self.want_y.set(None);
        self.restore.set((offset > 0.005).then_some(offset));
        self.progress
            .set((self.chapter as f32 + offset) / chapters as f32);
        self.screen = Screen::Reader;
        self.set_progress(self.novel().id, self.chapter, offset);
        self.persist();
        self.request_sync();
    }

    fn step_chapter(&mut self, delta: isize) {
        if self.screen != Screen::Reader {
            return;
        }
        self.save_reading_place();
        let count = self.novel().chapters.len() as isize;
        let next = (self.chapter as isize + delta).clamp(0, count - 1) as usize;
        if next == self.chapter {
            return;
        }
        let index = self.selected;
        self.open_reader(index, next);
    }

    fn font_step(&mut self, delta: f32) {
        let next = (self.profile.font_scale + delta).clamp(0.85, 1.45);
        if (next - self.profile.font_scale).abs() > f32::EPSILON {
            self.profile.font_scale = (next * 100.0).round() / 100.0;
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

fn store_plugins_dir(store: &Store) -> std::path::PathBuf {
    store.dir().join("plugins")
}

fn source_key(plugin_id: &str, path: &str) -> String {
    let hash = blake3::hash(path.as_bytes()).to_hex();
    format!("{}@{}", plugin_id, &hash[..12])
}

fn ago(at: u64) -> String {
    let seconds = now_ms().saturating_sub(at) / 1000;
    match seconds {
        0..=9 => "just now".into(),
        10..=59 => format!("{seconds}s ago"),
        60..=3_599 => format!("{}m ago", seconds / 60),
        3_600..=86_399 => format!("{}h ago", seconds / 3_600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}

fn continue_entry(s: &State) -> Option<(usize, Progress)> {
    s.profile
        .progress
        .iter()
        .filter_map(|(id, p)| {
            NOVELS
                .iter()
                .position(|n| n.id == id)
                .map(|i| (i, p.clone()))
        })
        .max_by_key(|(_, p)| p.updated_at)
}

fn percent(progress: &Progress, novel: &Novel) -> u32 {
    let chapters = novel.chapters.len().max(1) as f32;
    let through = (progress.chapter.min(novel.chapters.len().saturating_sub(1)) as f32
        + progress.offset.clamp(0.0, 1.0))
        / chapters;
    (through * 100.0).round().clamp(1.0, 100.0) as u32
}

pub fn init() -> State {
    State::new(Store::from_env(), None)
}

pub fn setup(s: &mut State, waker: rune::Waker) {
    s.sync.set_waker(waker.clone());
    s.plugin_job.set_waker(waker);
    if !s.profile.repositories.is_empty() {
        s.request_manifest();
    }
    // Scenes carry a fictional session and must not hit the network while rendering stills.
    if s.profile.signed_in() && s.profile.token.as_deref() != Some("demo-token") {
        s.request_sync();
    }
}

pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    if let Some(y) = s.want_y.take() {
        s.scroll.borrow_mut().stop();
        let key = match s.screen {
            Screen::Reader => Some(s.scroll_key()),
            Screen::SourceReader => s
                .source
                .reader
                .as_ref()
                .map(|r| format!("source-reader-scroll-{}", r.chapter_index)),
            _ => None,
        };
        if let Some(key) = key {
            tx.scroll_to_instant(&key, 0.0, y.max(0.0));
        }
    }
    s.tick_kinetic(tx);

    // While a chapter is open, keep its place warm locally. This never wakes the view unless a
    // sync answer changes something visible.
    let progress_target = match s.screen {
        Screen::Reader => Some((s.novel().id.to_string(), s.chapter)),
        Screen::SourceReader => s
            .source
            .reader
            .as_ref()
            .map(|r| (r.key.clone(), r.chapter_index)),
        _ => None,
    };
    if let Some((key, chapter)) = progress_target {
        if clock - s.last_tick >= 1.5 {
            s.last_tick = clock;
            let frac = s.scroll_frac.get().clamp(0.0, 1.0);
            if (frac - s.last_saved_frac).abs() > 0.004 {
                s.last_saved_frac = frac;
                s.set_progress(&key, chapter, frac);
                s.persist();
            }
        }
        tx.wake_after(Duration::from_millis(1_500));
    }

    if let Some(result) = s.sync.take() {
        changed |= s.finish_request(result);
    }
    if let Some(event) = s.plugin_job.take() {
        changed |= s.finish_plugin(event);
    }
    changed
}

pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        return match s.screen {
            Screen::Reader => {
                s.save_reading_place();
                s.screen = Screen::Detail;
                s.request_sync();
                true
            }
            Screen::Detail | Screen::Account | Screen::Discover => {
                s.screen = Screen::Library;
                true
            }
            Screen::SourceReader => {
                s.save_reading_place();
                s.screen = Screen::SourceNovel;
                s.request_sync();
                true
            }
            Screen::SourceNovel => {
                s.screen = Screen::SourceBrowse;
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
            (Screen::Reader, Key::Left) => {
                s.step_chapter(-1);
                return true;
            }
            (Screen::Reader, Key::Right) => {
                s.step_chapter(1);
                return true;
            }
            (Screen::SourceReader, Key::Left) => {
                s.source_step_chapter(-1);
                return true;
            }
            (Screen::SourceReader, Key::Right) => {
                s.source_step_chapter(1);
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
    let _ = tx;
    false
}

// ---------------------------------------------------------------- paint

#[derive(Clone, Copy)]
struct Paint {
    t: tok::Theme,
    dark: bool,
    accent: Color,
    accent_text: Color,
    paper: Color,
    line: Color,
    cover_ink: Color,
}

fn paint(dark: bool) -> Paint {
    let t = tok::theme(dark);
    let accent = if dark {
        oklch(0.78, 0.125, ACCENT_HUE)
    } else {
        oklch(0.61, 0.145, ACCENT_HUE - 4.0)
    };
    let accent_text = if dark {
        oklch(0.20, 0.035, ACCENT_HUE)
    } else {
        oklch(0.99, 0.008, 82.0)
    };
    let paper = if dark {
        oklch(0.205, 0.006, 72.0)
    } else {
        oklch(0.976, 0.011, 86.0)
    };
    let line = if dark {
        oklcha(1.0, 0.0, 0.0, 0.075)
    } else {
        oklcha(0.0, 0.0, 0.0, 0.08)
    };
    Paint {
        t,
        dark,
        accent,
        accent_text,
        paper,
        line,
        cover_ink: oklch(0.985, 0.008, 80.0),
    }
}

fn body_font(scale: f32) -> TextStyle {
    TextStyle::new(17.0 * scale, 400.0).lh(29.0 * scale)
}

fn title_font(size: f32) -> TextStyle {
    TextStyle::new(size, 650.0)
}

// ---------------------------------------------------------------- view

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = paint(s.profile.dark);
    cx.reduced_motion(false);
    match s.screen {
        Screen::Auth => auth_screen(s, p),
        Screen::Reader => reader(s, p),
        Screen::SourceReader => source_reader(s, p),
        _ => shell(s, p),
    }
}

fn shell(s: &State, p: Paint) -> El {
    row()
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .child(sidebar(s, p))
        .child(main(s, p))
}

fn sidebar(s: &State, p: Paint) -> El {
    let signed_in = s.profile.signed_in();
    let initial = s
        .profile
        .username
        .as_deref()
        .and_then(|u| u.chars().next())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let mut nav = col().w_full().gap(2.0);
    nav = nav.child(nav_row(
        "Library",
        "nav-library",
        s.screen == Screen::Library,
        p,
        |s: &mut State| s.screen = Screen::Library,
    ));
    nav = nav.child(nav_row(
        "Discover sources",
        "nav-discover",
        matches!(
            s.screen,
            Screen::Discover | Screen::SourceBrowse | Screen::SourceNovel
        ),
        p,
        |s: &mut State| {
            s.screen = Screen::Discover;
            if s.plugin_catalog.is_empty() {
                s.request_manifest();
            }
        },
    ));
    nav = nav.child(nav_row(
        "Account & sync",
        "nav-account",
        s.screen == Screen::Account,
        p,
        |s: &mut State| s.screen = Screen::Account,
    ));

    let account = if signed_in {
        row()
            .key("account-card")
            .w_full()
            .padding(10.0)
            .gap(10.0)
            .center_y()
            .radius(radius::MD)
            .fill(p.t.control_track)
            .hover(p.t.hover)
            .press(p.t.press)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut State| s.screen = Screen::Account)
            .child(
                el().size(30.0, 30.0)
                    .radius(15.0)
                    .fill(p.accent)
                    .center()
                    .child(
                        text(initial.to_string())
                            .font(TextStyle::new(13.0, 700.0))
                            .color(p.accent_text),
                    ),
            )
            .child(
                col()
                    .grow(1.0)
                    .gap(1.0)
                    .child(
                        text(s.profile.username.clone().unwrap_or_default())
                            .font(TextStyle::new(12.5, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(s.sync_label())
                            .font(TextStyle::new(11.0, 400.0))
                            .color(status_color(s, p)),
                    ),
            )
    } else {
        el().key("account-card")
            .w_full()
            .padding(12.0)
            .radius(radius::MD)
            .fill(p.t.control_track)
            .hover(p.t.hover)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut State| s.screen = Screen::Auth)
            .child(
                col()
                    .gap(3.0)
                    .child(
                        text("Sign in to sync")
                            .font(TextStyle::new(12.5, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text("Keep your place on every device")
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary),
                    ),
            )
    };

    col()
        .w(248.0)
        .h_full()
        .padding(16.0)
        .gap(18.0)
        .fill(if p.dark {
            p.t.bg
        } else {
            oklch(0.945, 0.006, 80.0)
        })
        .child(
            row()
                .w_full()
                .h(34.0)
                .gap(10.0)
                .center_y()
                .padding(6.0)
                .child(brand_mark(28.0, 8.0, p))
                .child(
                    text("Taishan")
                        .font(TextStyle::new(17.0, 700.0))
                        .color(p.t.text),
                ),
        )
        .child(nav)
        .child(el().grow(1.0))
        .child(
            col()
                .w_full()
                .gap(10.0)
                .child(el().h(1.0).w_full().fill(p.line))
                .child(account)
                .child(
                    text("Taishan 0.1 · local first")
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .ml(4.0),
                ),
        )
}

fn nav_row(label: &str, key: &str, selected: bool, p: Paint, on: fn(&mut State)) -> El {
    row()
        .key(key)
        .role(if selected { "link" } else { "link" })
        .label(label)
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(radius::SM)
        .fill(if selected {
            p.t.control_track
        } else {
            p.t.bg.alpha(0.0)
        })
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(13.0, if selected { 600.0 } else { 450.0 }))
                .color(if selected {
                    p.t.text
                } else {
                    p.t.text_secondary
                }),
        )
}

fn status_color(s: &State, p: Paint) -> Color {
    match s.sync_state {
        SyncState::Synced { .. } => {
            if p.dark {
                oklch(0.72, 0.12, 155.0)
            } else {
                oklch(0.52, 0.12, 155.0)
            }
        }
        SyncState::Syncing | SyncState::SigningIn => p.accent,
        SyncState::Error(_) => {
            if p.dark {
                oklch(0.72, 0.15, 30.0)
            } else {
                oklch(0.56, 0.17, 30.0)
            }
        }
        SyncState::Local => p.t.text_secondary,
    }
}

fn main(s: &State, p: Paint) -> El {
    let (title, leading) = match s.screen {
        Screen::Library => ("My library".to_string(), None),
        Screen::Detail => (
            s.novel().title.to_string(),
            Some(back_button("Library", "header-back", p, |s: &mut State| {
                s.screen = Screen::Library
            })),
        ),
        Screen::Account => (
            "Account & sync".to_string(),
            Some(back_button("Library", "header-back", p, |s: &mut State| {
                s.screen = Screen::Library
            })),
        ),
        Screen::Discover => ("Discover sources".to_string(), None),
        Screen::SourceBrowse => (
            s.source
                .plugin
                .as_ref()
                .map_or("Source".to_string(), |p| p.name.clone()),
            Some(back_button(
                "Discover",
                "header-back",
                p,
                |s: &mut State| s.screen = Screen::Discover,
            )),
        ),
        Screen::SourceNovel => (
            s.source
                .novel
                .as_ref()
                .map_or("Story".to_string(), |n| n.meta.name.clone()),
            Some(back_button("Source", "header-back", p, |s: &mut State| {
                s.screen = Screen::SourceBrowse
            })),
        ),
        Screen::Reader => return reader(s, p),
        Screen::SourceReader => return source_reader(s, p),
        Screen::Auth => ("Sign in".to_string(), None),
    };
    let mut bar = row()
        .w_full()
        .h(64.0)
        .px(28.0)
        .gap(12.0)
        .center_y()
        .justify_between();
    let mut left = row().gap(12.0).center_y();
    if let Some(leading) = leading {
        left = left.child(leading);
    }
    left = left.child(
        text(title)
            .font(TextStyle::new(21.0, 650.0))
            .color(p.t.text)
            .truncate(),
    );
    bar = bar.child(left).child(
        row()
            .gap(8.0)
            .center_y()
            .child(sync_chip(s, p))
            .child(avatar_button(s, p)),
    );

    let body = match s.screen {
        Screen::Library => library(s, p),
        Screen::Detail => detail(s, p),
        Screen::Account => account(s, p),
        Screen::Discover => discover(s, p),
        Screen::SourceBrowse => source_browse(s, p),
        Screen::SourceNovel => source_novel(s, p),
        _ => library(s, p),
    };
    col()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .child(bar)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(body)
}

fn avatar_button(s: &State, p: Paint) -> El {
    let signed_in = s.profile.signed_in();
    let initial = s
        .profile
        .username
        .as_deref()
        .and_then(|u| u.chars().next())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let text_value = if signed_in {
        initial.to_string()
    } else {
        "+".to_string()
    };
    el().key("header-avatar")
        .role("button")
        .label(if signed_in { "Account" } else { "Sign in" })
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .fill(if signed_in {
            p.accent
        } else {
            p.t.control_track
        })
        .hover(p.t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| {
            s.screen = if s.profile.signed_in() {
                Screen::Account
            } else {
                Screen::Auth
            }
        })
        .child(
            text(text_value)
                .font(TextStyle::new(12.5, 700.0))
                .color(if signed_in { p.accent_text } else { p.t.text }),
        )
}

fn sync_chip(s: &State, p: Paint) -> El {
    let label = s.sync_label();
    let color = status_color(s, p);
    el().key("sync-chip")
        .role("button")
        .label(format!("Sync: {label}"))
        .h(28.0)
        .px(10.0)
        .gap(7.0)
        .center_y()
        .radius(14.0)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| s.request_sync())
        .child(el().size(7.0, 7.0).radius(3.5).fill(color))
        .child(
            text(label)
                .font(TextStyle::new(11.0, 500.0))
                .color(p.t.text_secondary),
        )
}

fn back_button(label: &str, key: &str, p: Paint, on: fn(&mut State)) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::SM)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text("←")
                .font(TextStyle::new(14.0, 500.0))
                .color(p.t.text_secondary),
        )
        .child(
            text(label)
                .font(TextStyle::new(12.5, 550.0))
                .color(p.t.text_secondary),
        )
}

// ---------------------------------------------------------------- auth

fn auth_screen(s: &State, p: Paint) -> El {
    let create = s.auth_mode == AuthMode::Create;
    let busy = matches!(s.sync_state, SyncState::SigningIn);

    let username = text_input(&s.auth.username, TextStyle::new(14.5, 400.0))
        .key("auth-username")
        .single_line()
        .w_full()
        .h(46.0)
        .padding(13.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("your handle", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.username)
        .on_submit(|s: &mut State, _| s.submit_auth());
    let password = text_input(&s.auth.password, TextStyle::new(14.5, 400.0))
        .key("auth-password")
        .single_line()
        .secure()
        .w_full()
        .h(46.0)
        .padding(13.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder(
            if create {
                "8+ characters"
            } else {
                "your password"
            },
            p.t.text_secondary,
        )
        .on_edit(|s: &mut State| &mut s.auth.password)
        .on_submit(|s: &mut State, _| s.submit_auth());
    let server = text_input(&s.auth.server, TextStyle::new(13.0, 400.0))
        .key("auth-server")
        .single_line()
        .w_full()
        .h(42.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("http://127.0.0.1:8787", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.server);

    let field = |label: &str, input: El| {
        col()
            .w_full()
            .gap(7.0)
            .child(field_label(label, p))
            .child(input)
    };

    let mut form = col()
        .w_full()
        .gap(18.0)
        .child(
            text(if create {
                "Create account"
            } else {
                "Welcome back"
            })
            .font(title_font(30.0))
            .color(p.t.text),
        )
        .child(mode_switch(s.auth_mode, p))
        .child(field("Username", username))
        .child(field("Password", password));

    if let Some(error) = &s.auth.error {
        form = form.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(radius::SM)
                .gap(8.0)
                .fill(oklcha(0.55, 0.16, 30.0, 0.12))
                .child(
                    el().size(6.0, 6.0)
                        .radius(3.0)
                        .fill(oklcha(0.62, 0.18, 30.0, 0.95)),
                )
                .child(
                    text(error.clone())
                        .font(TextStyle::new(12.0, 450.0))
                        .color(if p.dark {
                            oklch(0.78, 0.1, 30.0)
                        } else {
                            oklch(0.48, 0.16, 30.0)
                        })
                        .wrap()
                        .grow(1.0),
                ),
        );
    }

    let submit_label = if busy {
        if create {
            "Creating…"
        } else {
            "Signing in…"
        }
        .to_string()
    } else if create {
        "Create account".to_string()
    } else {
        "Sign in".to_string()
    };
    form = form
        .child(primary_button(
            &submit_label,
            "auth-submit",
            p,
            !busy,
            |s: &mut State| s.submit_auth(),
        ))
        .child(
            el().key("auth-offline")
                .role("button")
                .label("Continue offline")
                .h(32.0)
                .center()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut State| {
                    s.screen = Screen::Library;
                    s.sync_state = SyncState::Local;
                })
                .child(
                    text("Continue offline")
                        .font(TextStyle::new(12.0, 500.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.line));

    let host = s.auth.server.text.trim();
    let host = if host.is_empty() {
        "127.0.0.1:8787"
    } else {
        host
    };
    let mut server_section = col().w_full().gap(10.0).child(
        el().key("auth-server-toggle")
            .role("button")
            .label("Sync server")
            .checked(s.auth_advanced)
            .h(28.0)
            .w_full()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(|s: &mut State| s.auth_advanced = !s.auth_advanced)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        row()
                            .gap(6.0)
                            .center_y()
                            .child(
                                text("Server")
                                    .font(TextStyle::new(11.5, 550.0))
                                    .color(p.t.text_secondary),
                            )
                            .child(
                                text(host)
                                    .font(TextStyle::new(11.5, 400.0))
                                    .color(p.t.text_secondary)
                                    .truncate(),
                            ),
                    )
                    .child(
                        text(if s.auth_advanced { "▴" } else { "▾" })
                            .font(TextStyle::new(11.0, 500.0))
                            .color(p.t.text_secondary),
                    ),
            ),
    );
    if s.auth_advanced {
        server_section = server_section.child(server);
    }
    form = form.child(server_section);

    let card = col()
        .w(420.0)
        .max_w(420.0)
        .padding(24.0)
        .gap(18.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .shadow(0.0, 10.0, p.t.shadow_soft)
        .child(form);

    let mut right = col()
        .grow(1.0)
        .h_full()
        .center()
        .gap(14.0)
        .padding(24.0)
        .fill(p.t.bg);
    if let Some(notice) = &s.notice {
        right = right.child(
            row()
                .key("notice")
                .w(420.0)
                .padding(10.0)
                .radius(radius::SM)
                .gap(8.0)
                .fill(p.t.control_track)
                .child(
                    text(notice.clone())
                        .font(TextStyle::new(11.0, 450.0))
                        .color(p.t.text_secondary)
                        .wrap()
                        .grow(1.0),
                )
                .child(
                    el().size(18.0, 18.0)
                        .center()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut State| s.notice = None)
                        .child(
                            text("×")
                                .font(TextStyle::new(14.0, 500.0))
                                .color(p.t.text_secondary),
                        ),
                ),
        );
    }
    right = right.child(card);

    row()
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .child(auth_art(p))
        .child(right)
}

fn auth_art(p: Paint) -> El {
    let top = oklch(if p.dark { 0.32 } else { 0.48 }, 0.11, ACCENT_HUE - 8.0);
    let bottom = oklch(if p.dark { 0.20 } else { 0.30 }, 0.08, ACCENT_HUE + 24.0);
    col()
        .w_frac(0.42)
        .h_full()
        .padding(44.0)
        .justify_between()
        .linear_gradient(0.9, [(0.0, top), (1.0, bottom)])
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(brand_mark(34.0, 10.0, p))
                .child(
                    text("Taishan")
                        .font(TextStyle::new(21.0, 700.0))
                        .color(p.cover_ink),
                ),
        )
        .child(
            col()
                .gap(18.0)
                .w_full()
                .max_w(408.0)
                .child(
                    text("Every page,\nright where you left it.")
                        .font(TextStyle::new(36.0, 650.0).lh(40.0))
                        .color(p.cover_ink)
                        .wrap()
                        .w_full(),
                )
                .child(
                    text("Your shelf and reading position, synced across devices.")
                        .font(TextStyle::new(14.5, 400.0))
                        .color(oklcha(1.0, 0.0, 0.0, 0.78))
                        .wrap()
                        .w_full(),
                ),
        )
        .child(
            row()
                .w_full()
                .max_w(320.0)
                .padding(16.0)
                .gap(14.0)
                .radius(18.0)
                .fill(oklcha(1.0, 0.0, 0.0, 0.10))
                .border(1.0, oklcha(1.0, 0.0, 0.0, 0.14))
                .child(el().w(46.0).h(64.0).radius(9.0).linear_gradient(
                    0.9,
                    [
                        (0.0, oklcha(1.0, 0.0, 0.0, 0.26)),
                        (1.0, oklcha(1.0, 0.0, 0.0, 0.08)),
                    ],
                ))
                .child(
                    col()
                        .grow(1.0)
                        .gap(8.0)
                        .child(
                            el().w(130.0)
                                .h(7.0)
                                .radius(4.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.46)),
                        )
                        .child(
                            el().w(180.0)
                                .h(7.0)
                                .radius(4.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.22)),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(3.0)
                                .radius(2.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.14))
                                .child(el().w(92.0).h(3.0).radius(2.0).fill(p.accent)),
                        ),
                ),
        )
}

fn brand_mark(size: f32, radius: f32, p: Paint) -> El {
    el().size(size, size)
        .radius(radius)
        .linear_gradient(
            0.8,
            [(0.0, p.accent), (1.0, oklch(0.55, 0.14, ACCENT_HUE + 30.0))],
        )
        .center()
        .child(
            text("T")
                .font(TextStyle::new(size * 0.48, 800.0))
                .color(p.accent_text),
        )
}

fn mode_switch(mode: AuthMode, p: Paint) -> El {
    let seg = |label: &str, key: &str, selected: bool, target: AuthMode| {
        el().key(key)
            .role("segment")
            .label(label)
            .checked(selected)
            .grow(1.0)
            .h(32.0)
            .center()
            .radius(radius::SM)
            .fill(if selected {
                p.t.card
            } else {
                p.t.control_track.alpha(0.0)
            })
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| {
                s.auth_mode = target;
                s.auth.error = None;
            })
            .child(
                text(label)
                    .font(TextStyle::new(12.5, 600.0))
                    .color(if selected {
                        p.t.text
                    } else {
                        p.t.text_secondary
                    }),
            )
    };
    row()
        .w_full()
        .h(38.0)
        .padding(3.0)
        .gap(2.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .child(seg(
            "Sign in",
            "mode-signin",
            mode == AuthMode::SignIn,
            AuthMode::SignIn,
        ))
        .child(seg(
            "Create account",
            "mode-create",
            mode == AuthMode::Create,
            AuthMode::Create,
        ))
}

fn field_label(label: &str, p: Paint) -> El {
    text(label)
        .font(TextStyle::new(11.5, 550.0))
        .color(p.t.text_secondary)
}

fn primary_button(
    label: &str,
    key: &str,
    p: Paint,
    enabled: bool,
    on: impl Fn(&mut State) + 'static,
) -> El {
    let fill = if enabled { p.accent } else { p.t.control_off };
    el().key(key)
        .role("button")
        .label(label)
        .w_full()
        .h(46.0)
        .center()
        .radius(radius::MD)
        .fill(fill)
        .hover(oklcha(1.0, 0.0, 0.0, 0.06))
        .press(oklcha(0.0, 0.0, 0.0, 0.08))
        .focusable(enabled)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| {
            if enabled {
                on(s);
            }
        })
        .child(
            text(label)
                .font(TextStyle::new(13.5, 650.0))
                .color(if enabled {
                    p.accent_text
                } else {
                    p.t.text_secondary
                }),
        )
}

// ---------------------------------------------------------------- library

fn library(s: &State, p: Paint) -> El {
    let mut content = col().w_full().gap(26.0);
    if !NOVELS.is_empty() {
        if let Some((index, progress)) = continue_entry(s) {
            content = content.child(continue_card(s, p, index, &progress));
        }
        content = content.child(shelf(s, p));
    }
    if !s.profile.source_refs.is_empty() {
        content = content.child(source_shelf(s, p));
    }
    content = content.child(library_sources(s, p));
    content = content.child(
        row()
            .w_full()
            .padding(14.0)
            .radius(radius::LG)
            .fill(p.t.control_track)
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .gap(2.0)
                    .grow(1.0)
                    .child(
                        text("Your place is kept on this device")
                            .font(TextStyle::new(12.0, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(if s.profile.signed_in() {
                            "Changes sync after every chapter. Reading offline is always fine."
                        } else {
                            "Sign in to carry your shelf and reading position to another device."
                        })
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary),
                    ),
            )
            .child(if s.profile.signed_in() {
                quiet_button("Sync now", "library-sync", p, |s: &mut State| {
                    s.request_sync()
                })
            } else {
                quiet_button("Sign in", "library-signin", p, |s: &mut State| {
                    s.screen = Screen::Auth
                })
            }),
    );
    scroll_page("library-scroll", content, &s.scroll)
}

fn library_sources(s: &State, p: Paint) -> El {
    let has_plugins = !s.profile.plugins.is_empty();
    let mut cards = row().w_full().flex_wrap().gap(12.0);
    for plugin in &s.profile.plugins {
        let id = plugin.id.clone();
        let open = plugin.clone();
        cards = cards.child(
            col()
                .key(format!("library-source-{id}"))
                .role("button")
                .label(format!("Browse {}", plugin.name))
                .w(250.0)
                .h(156.0)
                .padding(16.0)
                .gap(10.0)
                .radius(radius::LG)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source(open.clone()))
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(source_cover(&plugin.name, p, 40.0, 46.0))
                        .child(
                            el().size(26.0, 26.0)
                                .radius(13.0)
                                .fill(p.accent.alpha(0.14))
                                .center()
                                .child(text("+").font(TextStyle::new(16.0, 600.0)).color(p.accent)),
                        ),
                )
                .child(el().grow(1.0))
                .child(
                    text(plugin.name.clone())
                        .font(TextStyle::new(15.0, 650.0))
                        .color(p.t.text)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text("Browse catalogue →")
                        .font(TextStyle::new(11.5, 600.0))
                        .color(p.accent),
                ),
        );
    }
    cards = cards.child(
        col()
            .key("library-find-sources")
            .role("button")
            .label("Find sources")
            .w(250.0)
            .h(156.0)
            .padding(16.0)
            .gap(10.0)
            .radius(radius::LG)
            .fill(p.t.control_track)
            .border(1.0, p.t.card_border)
            .hover(p.t.hover)
            .press(p.t.press)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(|s: &mut State| s.screen = Screen::Discover)
            .child(
                el().size(40.0, 46.0)
                    .radius(8.0)
                    .fill(p.t.card)
                    .border(1.0, p.t.card_border)
                    .center()
                    .child(
                        text("+")
                            .font(TextStyle::new(20.0, 500.0))
                            .color(p.t.text_secondary),
                    ),
            )
            .child(el().grow(1.0))
            .child(
                text(if has_plugins {
                    "Find more sources"
                } else {
                    "Find sources"
                })
                .font(TextStyle::new(15.0, 650.0))
                .color(p.t.text)
                .w_full(),
            )
            .child(
                text(if has_plugins {
                    "Add a repository or install a source."
                } else {
                    "Add a repository, then install a source."
                })
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text_secondary)
                .wrap()
                .w_full(),
            ),
    );

    col()
        .w_full()
        .gap(12.0)
        .child(
            text(if has_plugins {
                "Add from your sources"
            } else {
                "Add novels from a source"
            })
            .font(TextStyle::new(15.0, 650.0))
            .color(p.t.text),
        )
        .child(cards)
}

fn kinetic_wheel(el: El, key: &str) -> El {
    let wheel_key = key.to_string();
    el.on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
        s.kinetic_wheel(&wheel_key, ev, tx)
    })
}

fn scroll_page(key: &str, content: El, motion: &Rc<RefCell<ScrollKinetics>>) -> El {
    let wheel_key = key.to_string();
    let track_key = key.to_string();
    let motion = motion.clone();
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
            s.kinetic_wheel(&wheel_key, ev, tx)
        })
        .on_scroll_offset(move |at| motion.borrow_mut().track(&track_key, at))
        .scroll_edge_fade(20.0)
        .child(
            col()
                .w_full()
                .padding(28.0)
                .pb(36.0)
                .gap(26.0)
                .child(content),
        )
}

fn discover(s: &State, p: Paint) -> El {
    let installed_ids = s
        .profile
        .plugins
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>();
    let mut content = col().w_full().gap(18.0);

    content = content.child(
        col().w_full().gap(6.0)
            .child(text("Source plugins").font(title_font(24.0)).color(p.t.text))
            .child(
                text("Sources are native Rust programs. Taishan installs one executable per source and talks to it over a small JSON protocol, so a broken scraper cannot take the reader down.")
                    .font(TextStyle::new(13.0, 400.0).lh(20.0))
                    .color(p.t.text_secondary)
                    .wrap()
                    .w_full(),
            ),
    );

    if let Some(notice) = &s.notice {
        content = content.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(radius::SM)
                .gap(8.0)
                .fill(p.t.control_track)
                .child(
                    text(notice.clone())
                        .font(TextStyle::new(11.5, 450.0))
                        .color(p.t.text_secondary)
                        .wrap()
                        .grow(1.0),
                )
                .child(
                    el().size(18.0, 18.0)
                        .center()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut State| s.notice = None)
                        .child(
                            text("×")
                                .font(TextStyle::new(14.0, 500.0))
                                .color(p.t.text_secondary),
                        ),
                ),
        );
    }

    let mut repositories = col().w_full().gap(6.0);
    if s.profile.repositories.is_empty() {
        repositories = repositories.child(
            text("No repositories yet. Add one below.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, url) in s.profile.repositories.iter().enumerate() {
        repositories = repositories.child(
            row()
                .key(format!("repo-{i}"))
                .w_full()
                .h(34.0)
                .gap(8.0)
                .center_y()
                .px(10.0)
                .radius(radius::SM)
                .fill(p.t.control_track)
                .child(
                    text(url.clone())
                        .font(TextStyle::new(11.0, 450.0).mono())
                        .color(p.t.text_secondary)
                        .truncate()
                        .grow(1.0),
                )
                .child(
                    el().key(format!("repo-remove-{i}"))
                        .role("button")
                        .label("Remove repository")
                        .size(22.0, 22.0)
                        .center()
                        .radius(radius::SM)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .on_press(move |s: &mut State| {
                            s.remove_repository(
                                &s.profile.repositories
                                    [i.min(s.profile.repositories.len().saturating_sub(1))]
                                .clone(),
                            )
                        })
                        .child(
                            text("×")
                                .font(TextStyle::new(14.0, 500.0))
                                .color(p.t.text_secondary),
                        ),
                ),
        );
    }
    let repo_input = text_input(&s.discover_repo, TextStyle::new(13.0, 400.0))
        .key("repo-url")
        .single_line()
        .grow(1.0)
        .h(40.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("https://example.com/plugins.min.json", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.discover_repo)
        .on_submit(|s: &mut State, _| s.add_repository());
    repositories = repositories.child(
        row()
            .w_full()
            .gap(8.0)
            .child(repo_input)
            .child(primary_button_sized(
                "Add",
                "repo-add",
                p,
                74.0,
                |s: &mut State| s.add_repository(),
            ))
            .child(quiet_button(
                "Refresh",
                "repo-refresh",
                p,
                |s: &mut State| s.request_manifest(),
            )),
    );
    repositories = repositories.child(row().w_full().gap(8.0).child(
        if s.plugin_catalog.is_empty() {
            text("").font(TextStyle::new(11.0, 400.0))
        } else {
            text(format!("{} available", s.plugin_catalog.len()))
                .font(TextStyle::new(11.0, 400.0))
                .color(p.t.text_secondary)
        },
    ));
    content = content.child(card_section(p, "Repositories", repositories));

    let mut installed = col().w_full().gap(4.0);
    if s.profile.plugins.is_empty() {
        installed = installed.child(
            text("No sources installed.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, plugin) in s.profile.plugins.iter().enumerate() {
        let id = plugin.id.clone();
        let browse_id = id.clone();
        let remove_id = id.clone();
        installed = installed.child(
            row()
                .key(format!("installed-{i}"))
                .w_full()
                .min_h(48.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.control_track)
                .child(
                    el().size(30.0, 30.0)
                        .radius(8.0)
                        .fill(p.accent)
                        .center()
                        .child(
                            text(
                                plugin
                                    .name
                                    .chars()
                                    .next()
                                    .unwrap_or('S')
                                    .to_uppercase()
                                    .to_string(),
                            )
                            .font(TextStyle::new(13.0, 700.0))
                            .color(p.accent_text),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            text(plugin.name.clone())
                                .font(TextStyle::new(12.5, 600.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} · {} · {}",
                                plugin.lang, plugin.version, plugin.site
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        ),
                )
                .child(primary_button_sized(
                    "Browse",
                    &format!("source-browse-{id}"),
                    p,
                    80.0,
                    move |s: &mut State| s.open_source_by_id(&browse_id),
                ))
                .child(quiet_button(
                    "Remove",
                    &format!("source-remove-{id}"),
                    p,
                    move |s: &mut State| s.remove_plugin(&remove_id),
                )),
        );
        let _ = (id, plugin);
    }
    content = content.child(card_section(p, "Installed sources", installed));

    let available = s
        .plugin_catalog
        .iter()
        .filter(|p| !installed_ids.contains(&p.id.as_str()))
        .collect::<Vec<_>>();
    let mut available_list = col().w_full().gap(4.0);
    if available.is_empty() {
        available_list = available_list.child(
            text(if s.profile.repositories.is_empty() {
                "Add a repository to see community sources."
            } else {
                "Everything in the configured repositories is installed."
            })
            .font(TextStyle::new(12.0, 400.0))
            .color(p.t.text_secondary),
        );
    }
    for (i, plugin) in available.iter().enumerate() {
        let id = plugin.id.clone();
        available_list = available_list.child(
            row()
                .key(format!("available-{i}"))
                .w_full()
                .min_h(44.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.card.alpha(0.0))
                .hover(p.t.hover)
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            text(plugin.name.clone())
                                .font(TextStyle::new(12.5, 600.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(format!(
                                "{} · {} · {}",
                                plugin.lang, plugin.version, plugin.site
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        ),
                )
                .child(quiet_button(
                    "Install",
                    &format!("source-install-{id}"),
                    p,
                    move |s: &mut State| s.install_catalog_plugin(&id),
                )),
        );
    }
    content = content.child(card_section(p, "Available sources", available_list));

    scroll_page("discover-scroll", content, &s.scroll)
}

fn card_section(p: Paint, title: &str, body: El) -> El {
    col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text(title)
                .font(TextStyle::new(14.0, 650.0))
                .color(p.t.text),
        )
        .child(body)
}

fn source_browse(s: &State, p: Paint) -> El {
    let Some(plugin) = s.source.plugin.as_ref() else {
        return empty_source(p, "Choose a source from Discover.");
    };
    let mut content = col().w_full().gap(16.0);
    let search = text_input(&s.source.query, TextStyle::new(13.0, 400.0))
        .key("source-query")
        .single_line()
        .grow(1.0)
        .h(40.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("Search this source", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.source.query)
        .on_submit(|s: &mut State, _| {
            s.source.page = 1;
            s.request_search();
        });
    content = content.child(
        row()
            .w_full()
            .gap(8.0)
            .child(search)
            .child(primary_button_sized(
                "Search",
                "source-search",
                p,
                84.0,
                |s: &mut State| {
                    s.source.page = 1;
                    s.request_search();
                },
            ))
            .child(quiet_button(
                "Popular",
                "source-popular",
                p,
                |s: &mut State| {
                    s.source.query.clear();
                    s.source.page = 1;
                    s.request_popular();
                },
            )),
    );
    if let Some(error) = &s.source.error {
        content = content.child(error_banner(error, p));
    }
    if s.source.loading && s.source.browse.is_empty() {
        content = content.child(loading_row(p, "Loading source…"));
    }
    let mut grid = col().w_full().gap(12.0);
    for pair in s.source.browse.chunks(2) {
        let mut row_el = row().w_full().gap(12.0);
        for novel in pair {
            let index = s
                .source
                .browse
                .iter()
                .position(|n| n.path == novel.path)
                .unwrap_or(0);
            let plugin_id = plugin.id.clone();
            let path = novel.path.clone();
            row_el = row_el.child(
                row()
                    .key(format!("source-item-{index}"))
                    .role("button")
                    .label(novel.name.clone())
                    .grow(1.0)
                    .min_w(0.0)
                    .h(82.0)
                    .padding(12.0)
                    .gap(12.0)
                    .radius(radius::MD)
                    .fill(p.t.card)
                    .border(1.0, p.t.card_border)
                    .hover(p.t.hover)
                    .press(p.t.press)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(move |s: &mut State| {
                        s.open_source_novel(plugin_id.clone(), path.clone())
                    })
                    .child(source_cover(&novel.name, p, 48.0, 58.0))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .justify_center()
                            .child(
                                text(novel.name.clone())
                                    .font(TextStyle::new(13.5, 600.0))
                                    .color(p.t.text)
                                    .truncate(),
                            )
                            .child(
                                text(novel.path.clone())
                                    .font(TextStyle::new(10.5, 400.0))
                                    .color(p.t.text_secondary)
                                    .truncate(),
                            ),
                    ),
            );
        }
        if pair.len() == 1 {
            row_el = row_el.child(el().grow(1.0));
        }
        grid = grid.child(row_el);
    }
    if !s.source.loading && s.source.browse.is_empty() {
        grid = grid.child(
            text("No novels returned. Try another page or search.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    content = content.child(grid);
    content = content.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(quiet_button(
                "← Previous",
                "source-prev",
                p,
                |s: &mut State| {
                    if s.source.page > 1 {
                        s.source.page -= 1;
                        if s.source.query.text.trim().is_empty() {
                            s.request_popular();
                        } else {
                            s.request_search();
                        }
                    }
                },
            ))
            .child(
                text(format!("Page {}", s.source.page.max(1)))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(p.t.text_secondary),
            )
            .child(quiet_button(
                "Next →",
                "source-next",
                p,
                |s: &mut State| {
                    s.source.page += 1;
                    if s.source.query.text.trim().is_empty() {
                        s.request_popular();
                    } else {
                        s.request_search();
                    }
                },
            )),
    );
    scroll_page("source-browse-scroll", content, &s.scroll)
}

fn source_novel(s: &State, p: Paint) -> El {
    let Some(novel) = s.source.novel.as_ref() else {
        return empty_source(p, "Open a story from a source first.");
    };
    let mut content = col().w_full().gap(18.0);
    if let Some(error) = &s.source.error {
        content = content.child(error_banner(error, p));
    }
    let mut meta = row().gap(8.0).flex_wrap();
    if let Some(genres) = &novel.meta.genres {
        meta = meta.child(pill(genres, p));
    }
    if let Some(status) = &novel.meta.status {
        meta = meta.child(pill(status, p));
    }
    meta = meta.child(pill(&format!("{} chapters", novel.chapters.len()), p));
    if novel.total_pages > 1 {
        meta = meta.child(pill(&format!("{} pages", novel.total_pages), p));
    }
    content = content.child(
        row()
            .w_full()
            .padding(20.0)
            .gap(20.0)
            .radius(16.0)
            .fill(p.t.card)
            .border(1.0, p.t.card_border)
            .child(source_cover(&novel.meta.name, p, 96.0, 132.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(7.0)
                    .justify_center()
                    .child(
                        text(novel.meta.name.clone())
                            .font(title_font(25.0))
                            .color(p.t.text)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(
                            novel
                                .meta
                                .author
                                .clone()
                                .unwrap_or_else(|| "Unknown author".into()),
                        )
                        .font(TextStyle::new(12.5, 450.0))
                        .color(p.t.text_secondary),
                    )
                    .child(meta)
                    .child(
                        text(novel.meta.summary.clone().unwrap_or_default())
                            .font(TextStyle::new(13.0, 400.0).lh(19.0))
                            .color(p.t.text)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(primary_button_sized(
                                if s.profile.progress.contains_key(&novel.key) {
                                    "Continue reading"
                                } else {
                                    "Start reading"
                                },
                                "source-start",
                                p,
                                150.0,
                                {
                                    let start =
                                        s.profile.progress.get(&novel.key).map_or(0, |p| p.chapter);
                                    move |s: &mut State| s.open_source_chapter(start)
                                },
                            ))
                            .child(if s.source.loading {
                                text("Loading…")
                                    .font(TextStyle::new(11.0, 500.0))
                                    .color(p.accent)
                            } else {
                                text("").font(TextStyle::new(11.0, 400.0))
                            }),
                    ),
            ),
    );
    if novel.total_pages > 1 {
        content = content.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(quiet_button(
                    "← Previous page",
                    "novel-prev-page",
                    p,
                    |s: &mut State| s.source_prev_page(),
                ))
                .child(
                    text(format!(
                        "Chapter page {} of {}",
                        s.source.page, novel.total_pages
                    ))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(p.t.text_secondary),
                )
                .child(quiet_button(
                    "Next page →",
                    "novel-next-page",
                    p,
                    |s: &mut State| s.source_next_page(),
                )),
        );
    }
    let mut chapters = col().w_full().gap(3.0);
    for (i, chapter) in novel.chapters.iter().enumerate() {
        let reading = s
            .profile
            .progress
            .get(&novel.key)
            .is_some_and(|p| p.chapter == i);
        chapters = chapters.child(
            row()
                .key(format!("source-chapter-{i}"))
                .role("button")
                .label(chapter.name.clone())
                .w_full()
                .min_h(44.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::SM)
                .fill(if reading {
                    p.t.control_track
                } else {
                    p.t.card.alpha(0.0)
                })
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source_chapter(i))
                .child(
                    text(format!("{}", i + 1))
                        .font(TextStyle::new(11.0, 600.0))
                        .color(p.t.text_secondary)
                        .w(24.0),
                )
                .child(
                    text(chapter.name.clone())
                        .font(TextStyle::new(12.5, 500.0))
                        .color(p.t.text)
                        .truncate()
                        .grow(1.0),
                )
                .child(if reading {
                    text("Reading now")
                        .font(TextStyle::new(10.0, 600.0))
                        .color(p.accent)
                } else {
                    text("").font(TextStyle::new(10.0, 400.0))
                }),
        );
    }
    content = content.child(chapters);
    scroll_page("source-novel-scroll", content, &s.scroll)
}

fn source_reader(s: &State, p: Paint) -> El {
    let Some(reader) = s.source.reader.as_ref() else {
        return empty_source(p, "Open a chapter from a source first.");
    };
    let scale = s.profile.font_scale;
    let count = s
        .source
        .novel
        .as_ref()
        .map_or(1, |n| n.chapters.len().max(1));
    let key = format!("source-reader-scroll-{}", reader.chapter_index);
    let wheel_key = key.clone();
    let track_key = key.clone();
    let motion = s.scroll.clone();
    let frac = s.scroll_frac.clone();
    let restore = s.restore.clone();
    let want = s.want_y.clone();
    let live = s.progress.clone();
    let live_bar = s.progress.clone();
    let base = reader.chapter_index as f32 / count as f32;
    let span = 1.0 / count as f32;
    let mut paragraphs = col().w_full().gap(20.0 * scale);
    for (i, para) in reader.paragraphs.iter().enumerate() {
        paragraphs = paragraphs.child(
            text(para.clone())
                .font(if i == 0 {
                    TextStyle::new(19.0 * scale, 450.0).lh(31.0 * scale)
                } else {
                    body_font(scale)
                })
                .color(if i == 0 {
                    p.t.text
                } else if p.dark {
                    oklch(0.88, 0.004, 72.0)
                } else {
                    oklch(0.30, 0.007, 70.0)
                })
                .w_full()
                .wrap()
                .selectable(true),
        );
    }
    let content = col()
        .w(700.0)
        .max_w(700.0)
        .gap(0.0)
        .child(
            text(reader.novel_title.to_uppercase())
                .font(TextStyle::new(10.5, 700.0).tracking(1.1))
                .color(p.accent),
        )
        .child(el().h(10.0))
        .child(
            text(reader.chapter_title.clone())
                .font(title_font(30.0 * scale))
                .color(p.t.text)
                .wrap()
                .w_full(),
        )
        .child(el().h(12.0))
        .child(
            text(format!("Chapter {} of {}", reader.chapter_index + 1, count))
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text_secondary),
        )
        .child(el().h(22.0))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(el().h(28.0))
        .child(paragraphs)
        .child(el().h(40.0));
    let scroll = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
            s.kinetic_wheel(&wheel_key, ev, tx)
        })
        .on_scroll_offset(move |at: ScrollPos| {
            motion.borrow_mut().track(&track_key, at);
            let max = at.max[1].max(1.0);
            let next = (at.offset[1] / max).clamp(0.0, 1.0);
            frac.set(next);
            live.set((base + next * span).clamp(0.0, 1.0));
            if at.max[1] > 1.0 {
                if let Some(target) = restore.take() {
                    want.set(Some(target * at.max[1]));
                }
            }
        })
        .child(
            col()
                .w_full()
                .items_center()
                .py(46.0 * scale)
                .px(28.0)
                .child(content),
        );
    let top = row()
        .w_full()
        .h(56.0)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(p.paper)
        .child(back_button(
            "Story",
            "source-reader-back",
            p,
            |s: &mut State| {
                s.save_reading_place();
                s.screen = Screen::SourceNovel;
                s.request_sync();
            },
        ))
        .child(
            col()
                .gap(1.0)
                .items_center()
                .child(
                    text(reader.novel_title.clone())
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(reader.chapter_title.clone())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(reader_icon_button(
                    "A−",
                    "source-font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(reader_icon_button(
                    "A+",
                    "source-font-up",
                    p,
                    |s: &mut State| s.font_step(0.05),
                ))
                .child(reader_icon_button(
                    if p.dark { "☾" } else { "☀" },
                    "source-theme",
                    p,
                    |s: &mut State| {
                        s.profile.dark = !s.profile.dark;
                        s.persist();
                    },
                )),
        );
    let bottom = row()
        .w_full()
        .h(46.0)
        .px(20.0)
        .gap(16.0)
        .center_y()
        .fill(p.paper)
        .child(
            el().key("source-progress-track")
                .grow(1.0)
                .h(3.0)
                .radius(1.5)
                .fill(p.t.control_off)
                .child(
                    el().w_full()
                        .h(3.0)
                        .radius(1.5)
                        .fill(p.accent)
                        .origin(0.0, 0.5)
                        .live_scale(&live_bar),
                ),
        )
        .child(
            text(if s.source.loading {
                "Loading…".into()
            } else {
                format!("Chapter {} of {}", reader.chapter_index + 1, count)
            })
            .font(TextStyle::new(10.5, 450.0))
            .color(p.t.text_secondary),
        )
        .child(quiet_button(
            "←",
            "source-prev-chapter",
            p,
            |s: &mut State| s.source_step_chapter(-1),
        ))
        .child(quiet_button(
            "→",
            "source-next-chapter",
            p,
            |s: &mut State| s.source_step_chapter(1),
        ));
    col()
        .w_full()
        .h_full()
        .fill(p.paper)
        .child(top)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(scroll)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(bottom)
}

fn source_shelf(s: &State, p: Paint) -> El {
    let mut refs = s.profile.source_refs.values().cloned().collect::<Vec<_>>();
    refs.sort_by_key(|r| {
        std::cmp::Reverse(
            s.profile
                .progress
                .get(&r.key)
                .map_or(r.updated_at, |p| p.updated_at),
        )
    });
    let mut list = col().w_full().gap(4.0);
    for (i, reference) in refs.iter().enumerate() {
        let progress = s.profile.progress.get(&reference.key);
        let chapter = progress.map_or(0, |p| {
            p.chapter.min(reference.chapters.len().saturating_sub(1))
        });
        let pct = progress.map_or(0, |p| source_percent(p, reference.chapters.len()));
        let key = reference.key.clone();
        let plugin_name = s
            .profile
            .plugins
            .iter()
            .find(|p| p.id == reference.plugin_id)
            .map_or_else(|| reference.plugin_id.clone(), |p| p.name.clone());
        list = list.child(
            row()
                .key(format!("source-ref-{i}"))
                .role("button")
                .label(reference.title.clone())
                .w_full()
                .h(58.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source_ref(&key))
                .child(source_cover(&reference.title, p, 34.0, 38.0))
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(reference.title.clone())
                                .font(TextStyle::new(12.5, 600.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "Chapter {} · {pct}% · {}",
                                chapter + 1,
                                plugin_name
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        ),
                )
                .child(
                    text("Continue →")
                        .font(TextStyle::new(11.0, 600.0))
                        .color(p.accent),
                ),
        );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Continue reading")
                        .font(TextStyle::new(15.0, 650.0))
                        .color(p.t.text),
                )
                .child(
                    text(if refs.len() == 1 {
                        "1 story".to_string()
                    } else {
                        format!("{} stories", refs.len())
                    })
                    .font(TextStyle::new(11.0, 450.0))
                    .color(p.t.text_secondary),
                ),
        )
        .child(list)
}

fn source_percent(progress: &Progress, chapters: usize) -> u32 {
    let total = chapters.max(1) as f32;
    let through = (progress.chapter.min(chapters.saturating_sub(1)) as f32
        + progress.offset.clamp(0.0, 1.0))
        / total;
    (through * 100.0).round().clamp(1.0, 100.0) as u32
}

fn source_cover(name: &str, p: Paint, width: f32, height: f32) -> El {
    let hue = (name
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
        % 360) as f32;
    let top = oklch(if p.dark { 0.42 } else { 0.62 }, 0.11, hue);
    let bottom = oklch(if p.dark { 0.23 } else { 0.38 }, 0.09, hue + 25.0);
    let initials = name
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect::<String>();
    el().size(width, height)
        .radius(width * 0.1)
        .linear_gradient(0.8, [(0.0, top), (1.0, bottom)])
        .center()
        .child(
            text(initials)
                .font(TextStyle::new(width * 0.34, 800.0))
                .color(p.cover_ink),
        )
}

fn empty_source(p: Paint, message: &str) -> El {
    col().w_full().h_full().center().padding(30.0).child(
        text(message)
            .font(TextStyle::new(13.0, 450.0))
            .color(p.t.text_secondary),
    )
}

fn loading_row(p: Paint, message: &str) -> El {
    row()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .center_y()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .child(el().size(6.0, 6.0).radius(3.0).fill(p.accent))
        .child(
            text(message.to_string())
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text_secondary),
        )
}

fn error_banner(message: &str, p: Paint) -> El {
    row()
        .w_full()
        .padding(10.0)
        .radius(radius::SM)
        .gap(8.0)
        .fill(oklcha(0.55, 0.16, 30.0, 0.12))
        .child(
            el().size(6.0, 6.0)
                .radius(3.0)
                .fill(oklcha(0.62, 0.18, 30.0, 0.95)),
        )
        .child(
            text(message.to_string())
                .font(TextStyle::new(11.5, 450.0))
                .color(if p.dark {
                    oklch(0.78, 0.1, 30.0)
                } else {
                    oklch(0.48, 0.16, 30.0)
                })
                .wrap()
                .grow(1.0),
        )
}

fn continue_card(s: &State, p: Paint, index: usize, progress: &Progress) -> El {
    let novel = &NOVELS[index];
    let chapter = progress.chapter.min(novel.chapters.len().saturating_sub(1));
    let pct = percent(progress, novel);
    let total = novel.chapters.len().max(1) as f32;
    let width_frac = ((chapter as f32 + progress.offset.clamp(0.0, 1.0)) / total).clamp(0.0, 1.0);
    let mut bar = el()
        .key("continue-track")
        .grow(1.0)
        .h(4.0)
        .radius(2.0)
        .fill(p.t.control_off);
    bar = bar.child(el().w_frac(width_frac).h(4.0).radius(2.0).fill(p.accent));
    row()
        .key("continue-card")
        .w_full()
        .h(188.0)
        .padding(18.0)
        .gap(22.0)
        .radius(16.0)
        .fill(p.t.card)
        .border(1.0 / s.profile.font_scale, p.t.card_border)
        .shadow(1.0, 3.0, p.t.shadow_soft)
        .child(cover(novel, p, 110.0, 152.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(7.0)
                .child(
                    text("CONTINUE READING")
                        .font(TextStyle::new(10.0, 700.0))
                        .color(p.accent),
                )
                .child(
                    text(novel.title)
                        .font(title_font(24.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "Chapter {} · {} · {}% through",
                        chapter + 1,
                        novel.chapters[chapter].title,
                        pct
                    ))
                    .font(TextStyle::new(12.5, 400.0))
                    .color(p.t.text_secondary)
                    .truncate(),
                )
                .child(el().h(6.0))
                .child(
                    row().w_full().gap(12.0).center_y().child(bar).child(
                        text(format!("{pct}%"))
                            .font(TextStyle::new(10.5, 600.0))
                            .color(p.t.text_secondary),
                    ),
                )
                .child(el().h(4.0))
                .child(
                    row()
                        .gap(8.0)
                        .child(primary_button_sized(
                            "Resume reading",
                            "resume",
                            p,
                            150.0,
                            move |s: &mut State| s.open_reader(index, chapter),
                        ))
                        .child(quiet_button(
                            "Story details",
                            "continue-details",
                            p,
                            move |s: &mut State| s.open_detail(index),
                        )),
                ),
        )
}

fn primary_button_sized(
    label: &str,
    key: &str,
    p: Paint,
    width: f32,
    on: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .w(width)
        .h(34.0)
        .center()
        .radius(radius::SM)
        .fill(p.accent)
        .hover(oklcha(1.0, 0.0, 0.0, 0.07))
        .press(oklcha(0.0, 0.0, 0.0, 0.09))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(12.0, 650.0))
                .color(p.accent_text),
        )
}

fn quiet_button(label: &str, key: &str, p: Paint, on: impl Fn(&mut State) + 'static) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .h(34.0)
        .px(14.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(12.0, 550.0))
                .color(p.t.text),
        )
}

fn shelf(s: &State, p: Paint) -> El {
    let mut grid = col().w_full().gap(14.0);
    for pair in NOVELS.chunks(2) {
        let mut r = row().w_full().gap(14.0);
        for novel in pair {
            if let Some(index) = NOVELS.iter().position(|n| n.id == novel.id) {
                r = r.child(book_card(s, p, index));
            }
        }
        if pair.len() == 1 {
            r = r.child(el().grow(1.0));
        }
        grid = grid.child(r);
    }
    col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("On your shelf")
                        .font(TextStyle::new(15.0, 650.0))
                        .color(p.t.text),
                )
                .child(
                    text(format!("{} serials", NOVELS.len()))
                        .font(TextStyle::new(11.0, 450.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(grid)
}

fn book_card(s: &State, p: Paint, index: usize) -> El {
    let novel = &NOVELS[index];
    let progress = s.profile.progress.get(novel.id);
    let (line, pct) = match progress {
        Some(progress) => {
            let pct = percent(progress, novel);
            (
                format!(
                    "Chapter {} of {} · {pct}%",
                    progress.chapter.min(novel.chapters.len().saturating_sub(1)) + 1,
                    novel.chapters.len()
                ),
                Some(pct),
            )
        }
        None => (
            format!("{} chapters · {}", novel.chapters.len(), novel.status),
            None,
        ),
    };
    let mut bar = el()
        .key("card-track")
        .w_full()
        .h(3.0)
        .radius(1.5)
        .fill(p.t.control_off);
    if let Some(pct) = pct {
        bar = bar.child(
            el().w_frac(pct as f32 / 100.0)
                .h(3.0)
                .radius(1.5)
                .fill(p.accent),
        );
    }
    row()
        .key(format!("book-{}", novel.id))
        .role("button")
        .label(format!("{} by {}", novel.title, novel.author))
        .grow(1.0)
        .min_w(0.0)
        .h(132.0)
        .padding(12.0)
        .gap(14.0)
        .radius(14.0)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.open_detail(index))
        .child(cover(novel, p, 72.0, 108.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .justify_center()
                .child(
                    text(novel.genre.to_uppercase())
                        .font(TextStyle::new(9.5, 700.0))
                        .color(p.accent),
                )
                .child(
                    text(novel.title)
                        .font(TextStyle::new(14.5, 650.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(novel.author)
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                )
                .child(el().h(5.0))
                .child(bar)
                .child(
                    text(line)
                        .font(TextStyle::new(10.5, 450.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            text("›")
                .font(TextStyle::new(20.0, 400.0))
                .color(p.t.text_secondary)
                .self_center(),
        )
}

// ---------------------------------------------------------------- detail

fn detail(s: &State, p: Paint) -> El {
    let novel = s.novel();
    let index = s.selected;
    let progress = s.profile.progress.get(novel.id);
    let chapter = progress.map_or(0, |x| x.chapter.min(novel.chapters.len().saturating_sub(1)));
    let pct = progress.map(|x| percent(x, novel)).unwrap_or(0);
    let mut meta = row().gap(8.0).flex_wrap();
    meta = meta
        .child(pill(novel.genre, p))
        .child(pill(novel.status, p))
        .child(pill(&format!("{} chapters", novel.chapters.len()), p))
        .child(pill(&format!("{} words", novel.words()), p));

    let resume_label = if progress.is_some() {
        format!("Continue · Chapter {}", chapter + 1)
    } else {
        "Start reading".into()
    };
    let hero = row()
        .w_full()
        .padding(24.0)
        .gap(26.0)
        .radius(18.0)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .shadow(1.0, 4.0, p.t.shadow_soft)
        .child(cover(novel, p, 150.0, 208.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .justify_center()
                .child(
                    text(novel.title)
                        .font(title_font(30.0))
                        .color(p.t.text)
                        .wrap()
                        .w_full(),
                )
                .child(
                    text(format!("by {}", novel.author))
                        .font(TextStyle::new(14.0, 450.0))
                        .color(p.t.text_secondary),
                )
                .child(meta)
                .child(el().h(4.0))
                .child(
                    text(novel.blurb)
                        .font(TextStyle::new(14.0, 400.0).lh(22.0))
                        .color(p.t.text)
                        .wrap()
                        .w_full(),
                )
                .child(el().h(6.0))
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(primary_button_sized(
                            &resume_label,
                            "detail-resume",
                            p,
                            210.0,
                            move |s: &mut State| s.open_reader(index, chapter),
                        ))
                        .child(if progress.is_some() {
                            quiet_button(
                                "Start over",
                                "detail-start-over",
                                p,
                                move |s: &mut State| {
                                    let id = s.novel().id;
                                    s.profile.progress.remove(id);
                                    s.persist();
                                    s.open_reader(index, 0);
                                },
                            )
                        } else {
                            quiet_button(
                                "About this serial",
                                "detail-about",
                                p,
                                |_s: &mut State| {},
                            )
                        })
                        .child(if progress.is_some() {
                            text(format!("{pct}% read · {}", novel.updated))
                                .font(TextStyle::new(11.0, 400.0))
                                .color(p.t.text_secondary)
                        } else {
                            text(novel.updated)
                                .font(TextStyle::new(11.0, 400.0))
                                .color(p.t.text_secondary)
                        }),
                ),
        );

    let mut chapters = col().w_full().gap(4.0);
    for (i, ch) in novel.chapters.iter().enumerate() {
        let read = progress.is_some_and(|x| i < x.chapter || (i == x.chapter && x.offset > 0.0));
        let current = progress.is_some_and(|x| i == x.chapter);
        let minutes = novel.minutes(i);
        chapters = chapters.child(
            row()
                .key(format!("chapter-{i}"))
                .role("button")
                .label(format!("Chapter {}: {}", i + 1, ch.title))
                .w_full()
                .min_h(52.0)
                .padding(12.0)
                .gap(14.0)
                .center_y()
                .radius(radius::MD)
                .fill(if current {
                    p.t.control_track
                } else {
                    p.t.card.alpha(0.0)
                })
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_reader(index, i))
                .child(
                    el().size(28.0, 28.0)
                        .radius(14.0)
                        .fill(if read { p.accent } else { p.t.control_track })
                        .center()
                        .child(
                            text(format!("{}", i + 1))
                                .font(TextStyle::new(11.0, 650.0))
                                .color(if read {
                                    p.accent_text
                                } else {
                                    p.t.text_secondary
                                }),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(ch.title)
                                .font(TextStyle::new(13.5, 550.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{minutes} min read · {} words",
                                novel.chapter_words(i)
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary),
                        ),
                )
                .child(if current {
                    text("Reading now")
                        .font(TextStyle::new(10.5, 600.0))
                        .color(p.accent)
                } else if read {
                    text("Read")
                        .font(TextStyle::new(10.5, 500.0))
                        .color(p.t.text_secondary)
                } else {
                    text("").font(TextStyle::new(10.5, 400.0))
                }),
        );
    }

    let content = col().w_full().gap(24.0).child(hero).child(
        col()
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .mb(4.0)
                    .child(
                        text("Chapters")
                            .font(TextStyle::new(16.0, 650.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(novel.updated)
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary),
                    ),
            )
            .child(chapters),
    );
    scroll_page("detail-scroll", content, &s.scroll)
}

fn pill(label: &str, p: Paint) -> El {
    el().h(24.0)
        .px(9.0)
        .center()
        .radius(12.0)
        .fill(p.t.control_track)
        .child(
            text(label)
                .font(TextStyle::new(10.5, 500.0))
                .color(p.t.text_secondary),
        )
}

// ---------------------------------------------------------------- reader

fn reader(s: &State, p: Paint) -> El {
    let novel = s.novel();
    let chapter_index = s.chapter.min(novel.chapters.len().saturating_sub(1));
    let chapter = &novel.chapters[chapter_index];
    let scale = s.profile.font_scale;
    let key = s.scroll_key();
    let wheel_key = key.clone();
    let track_key = key.clone();
    let motion = s.scroll.clone();
    let total = novel.chapters.len().max(1);
    let frac = s.scroll_frac.clone();
    let restore = s.restore.clone();
    let want = s.want_y.clone();
    let live = s.progress.clone();
    let live_bar = s.progress.clone();
    let chapter_base = chapter_index as f32 / total as f32;
    let chapter_span = 1.0 / total as f32;

    let mut paragraphs = col().w_full().gap(20.0 * scale);
    for (i, para) in chapter
        .body
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .enumerate()
    {
        if i == 0 {
            paragraphs = paragraphs.child(
                text(para)
                    .font(TextStyle::new(19.0 * scale, 450.0).lh(31.0 * scale))
                    .color(if p.dark {
                        p.t.text
                    } else {
                        oklch(0.24, 0.008, 70.0)
                    })
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        } else {
            paragraphs = paragraphs.child(
                text(para)
                    .font(body_font(scale))
                    .color(if p.dark {
                        oklch(0.88, 0.004, 72.0)
                    } else {
                        oklch(0.30, 0.007, 70.0)
                    })
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        }
    }

    let content = col()
        .w(700.0)
        .max_w(700.0)
        .gap(0.0)
        .child(
            text(novel.title.to_uppercase())
                .font(TextStyle::new(10.5, 700.0).tracking(1.1))
                .color(p.accent),
        )
        .child(el().h(10.0))
        .child(
            text(chapter.title)
                .font(title_font(30.0 * scale))
                .color(if p.dark {
                    p.t.text
                } else {
                    oklch(0.20, 0.008, 70.0)
                })
                .wrap()
                .w_full(),
        )
        .child(el().h(12.0))
        .child(
            text(format!(
                "Chapter {} of {} · {} min read",
                chapter_index + 1,
                total,
                novel.minutes(chapter_index)
            ))
            .font(TextStyle::new(11.5, 450.0))
            .color(p.t.text_secondary),
        )
        .child(el().h(22.0))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(el().h(28.0))
        .child(paragraphs)
        .child(el().h(36.0))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(el().h(24.0))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(if chapter_index > 0 {
                    quiet_button("← Previous", "reader-prev", p, |s: &mut State| {
                        s.step_chapter(-1)
                    })
                } else {
                    text("").font(TextStyle::new(12.0, 400.0))
                })
                .child(
                    text(format!("Chapter {} of {}", chapter_index + 1, total))
                        .font(TextStyle::new(11.0, 450.0))
                        .color(p.t.text_secondary),
                )
                .child(if chapter_index + 1 < total {
                    primary_button_sized(
                        "Next chapter →",
                        "reader-next",
                        p,
                        150.0,
                        |s: &mut State| s.step_chapter(1),
                    )
                } else {
                    text("The end, for now")
                        .font(TextStyle::new(11.0, 500.0))
                        .color(p.t.text_secondary)
                }),
        )
        .child(el().h(40.0));

    let scroll = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
            s.kinetic_wheel(&wheel_key, ev, tx)
        })
        .on_scroll_offset(move |at: ScrollPos| {
            motion.borrow_mut().track(&track_key, at);
            let max = at.max[1].max(1.0);
            let next = (at.offset[1] / max).clamp(0.0, 1.0);
            frac.set(next);
            live.set((chapter_base + next * chapter_span).clamp(0.0, 1.0));
            if at.max[1] > 1.0 {
                if let Some(target) = restore.take() {
                    want.set(Some(target * at.max[1]));
                }
            }
        })
        .child(
            col()
                .w_full()
                .items_center()
                .py(46.0 * scale)
                .px(28.0)
                .child(content),
        );

    let top = row()
        .w_full()
        .h(56.0)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(p.paper)
        .child(back_button("Story", "reader-back", p, |s: &mut State| {
            s.save_reading_place();
            s.screen = Screen::Detail;
            s.request_sync();
        }))
        .child(
            col()
                .gap(1.0)
                .items_center()
                .child(
                    text(novel.title)
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(format!("Chapter {}", chapter_index + 1))
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(reader_icon_button(
                    "A−",
                    "font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(reader_icon_button("A+", "font-up", p, |s: &mut State| {
                    s.font_step(0.05)
                }))
                .child(reader_icon_button(
                    if p.dark { "☾" } else { "☀" },
                    "theme-toggle",
                    p,
                    |s: &mut State| {
                        s.profile.dark = !s.profile.dark;
                        s.persist();
                    },
                )),
        );

    let bottom = row()
        .w_full()
        .h(46.0)
        .px(20.0)
        .gap(16.0)
        .center_y()
        .fill(p.paper)
        .child(
            el().key("reader-progress-track")
                .grow(1.0)
                .h(3.0)
                .radius(1.5)
                .fill(p.t.control_off)
                .child(
                    el().w_full()
                        .h(3.0)
                        .radius(1.5)
                        .fill(p.accent)
                        .origin(0.0, 0.5)
                        .live_scale(&live_bar),
                ),
        )
        .child(
            text(format!("Chapter {} of {}", chapter_index + 1, total))
                .font(TextStyle::new(10.5, 450.0))
                .color(p.t.text_secondary),
        )
        .child(
            text(if p.dark { "Dark" } else { "Paper" })
                .font(TextStyle::new(10.5, 600.0))
                .color(p.t.text_secondary),
        );

    col()
        .w_full()
        .h_full()
        .fill(p.paper)
        .child(top)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(scroll)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(bottom)
}

fn reader_icon_button(label: &str, key: &str, p: Paint, on: fn(&mut State)) -> El {
    el().key(key)
        .role("button")
        .label(if key.ends_with("font-down") {
            "Smaller text"
        } else if key.ends_with("font-up") {
            "Larger text"
        } else {
            "Toggle theme"
        })
        .size(30.0, 30.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track.alpha(0.0))
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(12.0, 600.0))
                .color(p.t.text),
        )
}

// ---------------------------------------------------------------- account

fn account(s: &State, p: Paint) -> El {
    let signed_in = s.profile.signed_in();
    let user = s
        .profile
        .username
        .clone()
        .unwrap_or_else(|| "Reader".into());
    let initial = user.chars().next().unwrap_or('R').to_ascii_uppercase();
    let account_card = col()
        .key("account-panel")
        .w_full()
        .padding(22.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            row().gap(14.0).center_y()
                .child(el().size(48.0, 48.0).radius(24.0).fill(p.accent).center()
                    .child(text(initial.to_string()).font(TextStyle::new(19.0, 700.0)).color(p.accent_text)))
                .child(
                    col().gap(2.0).grow(1.0)
                        .child(text(if signed_in { format!("@{user}") } else { "Reading offline".into() }).font(TextStyle::new(18.0, 650.0)).color(p.t.text))
                        .child(text(if signed_in { format!("{} · {}", s.profile.device_name, s.profile.server) } else { "Sign in to sync your shelf and place".into() }).font(TextStyle::new(11.5, 400.0)).color(p.t.text_secondary).truncate()),
                )
                .child(el().size(8.0, 8.0).radius(4.0).fill(status_color(s, p))),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(
            row().w_full().justify_between().center_y()
                .child(
                    col().gap(2.0)
                        .child(text("Last sync").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(match s.profile.last_sync_at { Some(at) => ago(at), None => "Never".into() }).font(TextStyle::new(12.0, 450.0)).color(p.t.text)),
                )
                .child(
                    col().gap(2.0).items_end()
                        .child(text("From").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(s.profile.last_sync_device.clone().unwrap_or_else(|| "—".into())).font(TextStyle::new(12.0, 450.0)).color(p.t.text)),
                )
                .child(
                    col().gap(2.0).items_end()
                        .child(text("Status").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(s.sync_label()).font(TextStyle::new(12.0, 450.0)).color(status_color(s, p))),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(
            col().gap(4.0)
                .child(text("Sync server").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                .child(text(s.profile.server.clone()).font(TextStyle::new(12.0, 450.0).mono()).color(p.t.text).truncate()),
        )
        .child(
            row().gap(8.0)
                .child(primary_button_sized(if matches!(s.sync_state, SyncState::Syncing | SyncState::SigningIn) { "Syncing…" } else { "Sync now" }, "account-sync", p, 120.0, |s: &mut State| s.request_sync()))
                .child(if signed_in {
                    quiet_button("Sign out", "account-signout", p, |s: &mut State| s.sign_out())
                } else {
                    quiet_button("Sign in", "account-signin", p, |s: &mut State| s.screen = Screen::Auth)
                }),
        )
        .child(text("Progress is merged last-write-wins per story, so two devices can read the same serial without losing a chapter.").font(TextStyle::new(10.5, 400.0)).color(p.t.text_secondary).wrap().w_full());

    let prefs = col()
        .w_full()
        .padding(22.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text("Reading preferences")
                .font(TextStyle::new(15.0, 650.0))
                .color(p.t.text),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text("Appearance")
                                .font(TextStyle::new(12.5, 500.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(if p.dark {
                                "Dark reader"
                            } else {
                                "Paper reader"
                            })
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary),
                        ),
                )
                .child(theme_toggle(s.profile.dark, p)),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text("Text size")
                                .font(TextStyle::new(12.5, 500.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(format!("{:.0}%", s.profile.font_scale * 100.0))
                                .font(TextStyle::new(10.5, 400.0))
                                .color(p.t.text_secondary),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(reader_icon_button(
                            "A−",
                            "prefs-font-down",
                            p,
                            |s: &mut State| s.font_step(-0.05),
                        ))
                        .child(reader_icon_button(
                            "A+",
                            "prefs-font-up",
                            p,
                            |s: &mut State| s.font_step(0.05),
                        )),
                ),
        );

    let content = col()
        .w_full()
        .max_w(720.0)
        .gap(20.0)
        .child(account_card)
        .child(prefs);
    let motion = s.scroll.clone();
    kinetic_wheel(
        col()
            .key("account-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
        "account-scroll",
    )
    .on_scroll_offset(move |at| motion.borrow_mut().track("account-scroll", at))
    .child(col().w_full().items_center().padding(28.0).child(content))
}

fn theme_toggle(dark: bool, p: Paint) -> El {
    let (w, h, k) = (38.0, 22.0, 18.0);
    let inset = (h - k) / 2.0;
    el().key("prefs-theme")
        .role("switch")
        .label("Dark reader")
        .checked(dark)
        .size(w, h)
        .radius(h / 2.0)
        .fill(if dark { p.accent } else { p.t.control_off })
        .motion(motion::SNAPPY)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| {
            s.profile.dark = !s.profile.dark;
            s.persist();
        })
        .child(
            el().key("prefs-theme-knob")
                .size(k, k)
                .absolute(if dark { w - k - inset } else { inset }, inset)
                .radius(k / 2.0)
                .fill(p.t.knob)
                .shadow(1.0, 3.0, p.t.knob_shadow),
        )
}

fn cover(novel: &Novel, p: Paint, width: f32, height: f32) -> El {
    let top = oklch(if p.dark { 0.42 } else { 0.62 }, 0.115, novel.hue);
    let bottom = oklch(if p.dark { 0.22 } else { 0.38 }, 0.095, novel.hue + 26.0);
    let initials: String = novel
        .title
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect();
    let small = width < 90.0;
    el().size(width, height)
        .radius(width * 0.08)
        .linear_gradient(0.85, [(0.0, top), (1.0, bottom)])
        .clip_rounded(width * 0.08)
        .child(
            el().absolute(width * 0.52, -height * 0.12)
                .size(width * 0.85, width * 0.85)
                .radius(width * 0.425)
                .fill(oklcha(1.0, 0.0, 0.0, 0.09)),
        )
        .child(
            el().absolute(-width * 0.15, height * 0.55)
                .size(width * 0.7, width * 0.7)
                .radius(width * 0.35)
                .fill(oklcha(0.0, 0.0, 0.0, 0.07)),
        )
        .child(
            col()
                .w_full()
                .h_full()
                .padding(if small { 9.0 } else { 13.0 })
                .justify_between()
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            text(initials)
                                .font(TextStyle::new(if small { 11.0 } else { 15.0 }, 800.0))
                                .color(oklcha(1.0, 0.0, 0.0, 0.72)),
                        )
                        .child(
                            el().size(if small { 5.0 } else { 6.0 }, if small { 5.0 } else { 6.0 })
                                .radius(3.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.55)),
                        ),
                )
                .child(
                    col()
                        .gap(3.0)
                        .child(
                            text(novel.title)
                                .font(
                                    TextStyle::new(if small { 9.0 } else { 12.5 }, 700.0)
                                        .lh(if small { 11.0 } else { 15.0 }),
                                )
                                .color(p.cover_ink)
                                .wrap()
                                .w_full(),
                        )
                        .child(
                            text(novel.author)
                                .font(TextStyle::new(if small { 7.5 } else { 9.5 }, 500.0))
                                .color(oklcha(1.0, 0.0, 0.0, 0.72))
                                .truncate(),
                        ),
                ),
        )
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
        },
        InstalledPlugin {
            id: "scribblehub".into(),
            name: "Scribble Hub".into(),
            site: "scribblehub.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: 1,
            path: String::new(),
        },
    ];
}

fn scene_account(s: &mut State) {
    scene_library(s);
    s.screen = Screen::Account;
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

fn scene_offline(s: &mut State) {
    scene_library(s);
    s.sync_state = SyncState::Error("Could not reach 127.0.0.1:8787".into());
}

pub fn scenes() -> &'static [(&'static str, fn(&mut State))] {
    &[
        ("auth", scene_auth),
        ("create", scene_create),
        ("auth-server", scene_auth_server),
        ("auth-error", scene_auth_error),
        ("auth-dark", scene_auth_dark),
        ("library", scene_library),
        ("library-sources", scene_library_sources),
        ("account", scene_account),
        ("discover", scene_discover),
        ("offline", scene_offline),
    ]
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((820.0, 560.0)),
        scenes: scenes(),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Taishan — web serial reader", (1180.0, 780.0), init, view)
    }
}

#[cfg(test)]
mod tests;
