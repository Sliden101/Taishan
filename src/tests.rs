use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::server::SyncServer;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "taishan-test-{}-{}-{name}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        TempDir(path)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        state,
        view,
        (1180.0, 780.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    // Entrance presence can start fully transparent; let it land before aiming at the centre.
    rt.frame(0.4);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element `{key}`"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    // Let the new screen's entrance land so the next tap hits its target.
    for _ in 0..22 {
        rt.frame(1.0 / 60.0);
    }
}

fn type_text(rt: &mut Runtime<State>, field: &str, text: &str) {
    tap(rt, field);
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
}

fn pump_until(
    rt: &mut Runtime<State>,
    timeout: Duration,
    mut done: impl FnMut(&State) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if done(&rt.state) {
            return true;
        }
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    done(&rt.state)
}

fn sign_in(rt: &mut Runtime<State>, username: &str, password: &str, create: bool) {
    if rt.state.screen != Screen::Auth {
        rt.state.screen = Screen::Auth;
        rt.invalidate();
        rt.frame(0.0);
    }
    assert_eq!(rt.state.screen, Screen::Auth, "starts signed out");
    if create {
        tap(rt, "mode-create");
    }
    type_text(rt, "auth-username", username);
    type_text(rt, "auth-password", password);
    tap(rt, "auth-submit");
    let landed = pump_until(rt, Duration::from_secs(15), |s| {
        s.screen == Screen::Library || s.auth.error.is_some()
    });
    assert!(landed, "the sign-in request never answered");
    assert!(
        rt.state.auth.error.is_none(),
        "sign in failed: {:?}",
        rt.state.auth.error
    );
    assert_eq!(rt.state.screen, Screen::Library);
}

#[test]
fn one_account_syncs_reading_progress() {
    let server_dir = TempDir::new("server");
    let server =
        SyncServer::start("127.0.0.1:0", server_dir.path().join("sync.json")).expect("sync server");
    let server_url = server.url();

    let laptop_dir = TempDir::new("laptop");
    let mut laptop = runtime(State::new(
        Store::at(laptop_dir.path()),
        Some(server_url.clone()),
    ));
    laptop.state.profile.device_name = "laptop".into();
    sign_in(&mut laptop, "wren", "lanternlight", true);
    laptop.state.set_progress("fixture-novel", 2, 0.5);
    laptop.state.request_sync();
    let synced = pump_until(&mut laptop, Duration::from_secs(15), |s| {
        matches!(s.sync_state, SyncState::Synced { .. })
    });
    assert!(synced, "laptop never synced: {:?}", laptop.state.sync_state);

    let phone_dir = TempDir::new("phone");
    let mut phone = runtime(State::new(Store::at(phone_dir.path()), Some(server_url)));
    phone.state.profile.device_name = "phone".into();
    sign_in(&mut phone, "wren", "lanternlight", false);
    let place = phone
        .state
        .profile
        .progress
        .get("fixture-novel")
        .cloned()
        .expect("progress arrived on the phone");
    assert_eq!(place.chapter, 2);
    assert!((place.offset - 0.5).abs() < 0.01);
    assert_eq!(
        phone.state.profile.last_sync_device.as_deref(),
        Some("laptop")
    );

    // Local-first: a restart with the server down still has the account and place.
    drop(phone);
    let mut reopened = runtime(State::new(
        Store::at(phone_dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    assert_eq!(reopened.state.screen, Screen::Library);
    assert_eq!(
        reopened
            .state
            .profile
            .progress
            .get("fixture-novel")
            .map(|p| p.chapter),
        Some(2)
    );
    assert!(reopened.state.profile.token.is_some());
    reopened.frame(0.05);
}

#[test]
fn a_bad_password_keeps_you_on_the_form_with_an_explanation() {
    let server_dir = TempDir::new("bad-pass-server");
    let server =
        SyncServer::start("127.0.0.1:0", server_dir.path().join("sync.json")).expect("sync server");
    let dir = TempDir::new("bad-pass");
    let mut rt = runtime(State::new(Store::at(dir.path()), Some(server.url())));

    sign_in(&mut rt, "wren", "lanternlight", true);
    rt.state.sign_out();
    rt.invalidate();
    rt.frame(0.0);
    rt.state.auth.username.clear();
    tap(&mut rt, "auth-submit");
    assert!(
        rt.state
            .auth
            .error
            .as_deref()
            .is_some_and(|e| e.contains("username")),
        "empty submit is explained"
    );
    type_text(&mut rt, "auth-username", "wren");
    type_text(&mut rt, "auth-password", "wrong-password");
    tap(&mut rt, "auth-submit");
    assert!(pump_until(&mut rt, Duration::from_secs(15), |s| s
        .auth
        .error
        .is_some()));
    assert_eq!(
        rt.state.auth.error.as_deref(),
        Some("Incorrect username or password")
    );
    assert_eq!(rt.state.screen, Screen::Auth);
}

#[test]
fn auth_switches_mode_reveals_the_server_and_can_skip_signing_in() {
    let dir = TempDir::new("auth-ui");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    assert_eq!(rt.state.screen, Screen::Library);
    tap(&mut rt, "header-avatar");
    assert_eq!(rt.state.screen, Screen::Auth);

    tap(&mut rt, "mode-create");
    assert_eq!(rt.state.auth_mode, AuthMode::Create);
    tap(&mut rt, "auth-server-toggle");
    assert!(rt.state.auth_advanced);
    tap(&mut rt, "auth-offline");
    assert_eq!(rt.state.screen, Screen::Library);
    assert!(matches!(rt.state.sync_state, SyncState::Local));
}

#[test]
fn library_offers_source_cards_and_find_sources() {
    let dir = TempDir::new("library-sources");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Library;
    rt.state.profile.plugins.push(InstalledPlugin {
        id: "fixture-source".into(),
        name: "Fixture Source".into(),
        site: "example.com".into(),
        lang: "en".into(),
        version: "1.0.0".into(),
        abi: 1,
        path: String::new(),
    });
    rt.set_viewport((1180.0, 1500.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("library-source-fixture-source").is_some());
    tap(&mut rt, "library-find-sources");
    assert_eq!(rt.state.screen, Screen::Discover);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn wheel_scrolling_coasts_after_the_gesture() {
    let dir = TempDir::new("wheel-momentum");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Library;
    for i in 0..18 {
        let key = format!("fixture-{i}");
        rt.state.profile.source_refs.insert(
            key.clone(),
            SourceRef {
                key,
                plugin_id: "fixture".into(),
                path: String::new(),
                title: format!("Story {i}"),
                ..SourceRef::default()
            },
        );
    }
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt.find("library-scroll").expect("library scroll");
    let before = rt.state.scroll.borrow().offset;
    rt.wheel_event(WheelEvent::new(0.0, -120.0).at(x, y));
    for _ in 0..2 {
        rt.frame(1.0 / 60.0);
    }
    let after = rt.state.scroll.borrow().offset;
    assert!(
        after > before,
        "the wheel moved the viewport: {before} -> {after}"
    );
    assert!(
        rt.state.scroll.borrow().coasting,
        "the gesture is still coasting"
    );

    // Simulate the wheel stopping; the app's coast must carry the viewport further.
    rt.state.scroll.borrow_mut().last_wheel = now_ms() as f64 - 100.0;
    rt.frame(1.0 / 60.0);
    let coasted = rt.state.scroll.borrow().offset;
    assert!(coasted > after, "the coast continues: {after} -> {coasted}");
}

#[cfg(unix)]
#[test]
fn a_source_plugin_browses_a_story_and_reads_a_chapter() {
    use std::collections::BTreeMap;

    let dir = TempDir::new("source-plugin");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    let script = r#"#!/bin/sh
input=$(cat)
case "$input" in
  *'"action":"popular"'*) printf '%s' '{"ok":true,"data":[{"name":"Plugin Novel","path":"/n1","cover":null}]}' ;;
  *'"action":"novel"'*) printf '%s' '{"ok":true,"data":{"name":"Plugin Novel","path":"/n1","author":"Plugin Author","chapters":[{"name":"Chapter 1","path":"/c1"},{"name":"Chapter 2","path":"/c2"}],"total_pages":0}}' ;;
  *'"action":"chapter"'*) printf '%s' '{"ok":true,"data":"First paragraph.\n\nSecond paragraph."}' ;;
esac
"#;
    let meta = crate::plugins::PluginMeta {
        id: "fixture".into(),
        name: "Fixture Source".into(),
        site: "https://example.invalid".into(),
        lang: "English".into(),
        version: "1.0.0".into(),
        abi: 1,
        binary: None,
        binaries: BTreeMap::new(),
    };
    let installed = rt
        .state
        .plugin_host
        .install_bytes(&meta, script.as_bytes())
        .expect("install fixture plugin");
    rt.state.profile.plugins.push(installed.clone());
    rt.state.source.plugin = Some(installed);
    rt.state.screen = Screen::SourceBrowse;
    rt.state.request_popular();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| !s
        .source
        .browse
        .is_empty()));
    assert_eq!(rt.state.source.browse[0].name, "Plugin Novel");

    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    let novel = rt.state.source.novel.as_ref().expect("novel");
    assert_eq!(novel.chapters.len(), 2);

    tap(&mut rt, "source-chapter-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceReader));
    let reader = rt.state.source.reader.as_ref().expect("reader");
    assert_eq!(reader.chapter_index, 0);
    assert_eq!(reader.paragraphs.len(), 2);

    rt.state.scroll_frac.set(0.4);
    rt.frame(1.0);
    tap(&mut rt, "source-reader-back");
    assert_eq!(rt.state.screen, Screen::SourceNovel);
    let key = rt.state.source.novel.as_ref().expect("novel").key.clone();
    let progress = rt
        .state
        .profile
        .progress
        .get(&key)
        .expect("source progress");
    assert_eq!(progress.chapter, 0);
    assert!((progress.offset - 0.4).abs() < 0.05);
}

#[test]
fn a_fresh_install_opens_on_a_dark_starter_shelf() {
    let dir = TempDir::new("fresh-install");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    assert_eq!(
        rt.state.screen,
        Screen::Library,
        "the shelf is the front door"
    );
    assert!(rt.state.profile.dark, "first run starts dark");
    assert!(!NOVELS.is_empty(), "the starter shelf is bundled");
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("library-search").is_some());
    assert!(rt.find("book-lantern-road").is_some());
}

#[test]
fn resizing_to_a_phone_switches_to_the_mobile_library() {
    let dir = TempDir::new("mobile-layout");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.profile.username = Some("wren".into());
    rt.state.profile.token = Some("demo".into());
    rt.state.sync_state = SyncState::Local;
    rt.state.screen = Screen::Library;
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.presented("desktop-sidebar").is_some(),
        "wide uses the desktop shell"
    );
    assert!(rt.presented("mobile-tabs").is_none());

    rt.set_viewport((390.0, 844.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    assert!(
        rt.presented("mobile-tabs").is_some(),
        "phone uses the mobile shell"
    );
    assert!(
        rt.find("library-search").is_some(),
        "both layouts share the library search"
    );
    let (scroll, _) = rt
        .presented("library-scroll")
        .expect("mobile library scroll");
    assert!(
        scroll[2] <= 390.0,
        "library fits the phone width: {scroll:?}"
    );
    assert!(
        rt.find("nav-discover").is_some(),
        "phone bottom tabs are present"
    );

    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    assert!(
        rt.presented("desktop-sidebar").is_some(),
        "wide returns to the desktop shell"
    );
    let (wide, _) = rt
        .presented("library-scroll")
        .expect("desktop library scroll");
    assert!(wide[2] > 900.0, "library takes the desktop width: {wide:?}");
}

#[test]
fn phone_layout_reflows_source_screens_and_reader() {
    use std::collections::BTreeMap;

    let dir = TempDir::new("mobile-source");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    let script = r#"#!/bin/sh
input=$(cat)
case "$input" in
  *'"action":"popular"'*) printf '%s' '{"ok":true,"data":[{"name":"Plugin Novel","path":"/n1","cover":null}]}' ;;
  *'"action":"novel"'*) printf '%s' '{"ok":true,"data":{"name":"Plugin Novel","path":"/n1","author":"Plugin Author","chapters":[{"name":"Chapter 1","path":"/c1"},{"name":"Chapter 2","path":"/c2"}],"total_pages":0}}' ;;
  *'"action":"chapter"'*) printf '%s' '{"ok":true,"data":"First paragraph.\n\nSecond paragraph."}' ;;
esac
"#;
    let meta = crate::plugins::PluginMeta {
        id: "fixture".into(),
        name: "Fixture Source".into(),
        site: "https://example.invalid".into(),
        lang: "English".into(),
        version: "1.0.0".into(),
        abi: 1,
        binary: None,
        binaries: BTreeMap::new(),
    };
    let installed = rt
        .state
        .plugin_host
        .install_bytes(&meta, script.as_bytes())
        .expect("install fixture plugin");
    rt.state.profile.plugins.push(installed.clone());
    rt.state.source.plugin = Some(installed);
    rt.state.screen = Screen::SourceBrowse;
    rt.state.request_popular();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| !s
        .source
        .browse
        .is_empty()));

    rt.set_viewport((390.0, 844.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    let (item, _) = rt.presented("source-item-0").expect("source row");
    assert!(
        item[2] <= 358.5,
        "phone source row uses one column: {item:?}"
    );

    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    let (chapter, _) = rt.presented("source-chapter-0").expect("chapter row");
    assert!(chapter[2] <= 358.5, "phone chapter row fits: {chapter:?}");

    tap(&mut rt, "source-chapter-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceReader));
    let (reader, _) = rt
        .presented("source-reader-scroll-0")
        .expect("phone reader");
    assert!(reader[2] <= 390.0, "phone reader fits: {reader:?}");
    assert!(
        rt.find("source-reader-back").is_some(),
        "phone reader keeps a back control"
    );
}
