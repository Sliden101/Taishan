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
fn one_account_carries_the_reading_place_to_a_second_device() {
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

    // Read on: story -> chapter two -> next chapter.
    tap(&mut laptop, "book-lantern");
    assert_eq!(laptop.state.screen, Screen::Detail);
    tap(&mut laptop, "chapter-1");
    assert_eq!(laptop.state.screen, Screen::Reader);
    assert_eq!(laptop.state.chapter, 1);
    laptop.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    laptop.frame(0.0);
    for _ in 0..22 {
        laptop.frame(1.0 / 60.0);
    }
    assert_eq!(laptop.state.chapter, 2);
    // Simulate scrolling: the reader's offset tracker drives this cell.
    laptop.state.scroll_frac.set(0.5);
    laptop.frame(1.0);
    tap(&mut laptop, "reader-back");
    assert_eq!(laptop.state.screen, Screen::Detail);
    tap(&mut laptop, "header-back");
    assert_eq!(laptop.state.screen, Screen::Library);
    let synced = pump_until(&mut laptop, Duration::from_secs(10), |s| {
        matches!(s.sync_state, SyncState::Synced { .. })
    });
    assert!(synced, "laptop never synced: {:?}", laptop.state.sync_state);
    let place = laptop
        .state
        .profile
        .progress
        .get("lantern")
        .expect("local progress");
    assert_eq!(place.chapter, 2);

    // A phone signs in with the same account and receives that place.
    let phone_dir = TempDir::new("phone");
    let mut phone = runtime(State::new(Store::at(phone_dir.path()), Some(server_url)));
    phone.state.profile.device_name = "phone".into();
    sign_in(&mut phone, "wren", "lanternlight", false);
    let place = phone
        .state
        .profile
        .progress
        .get("lantern")
        .cloned()
        .expect("progress arrived on the phone");
    assert_eq!(
        place.chapter, 2,
        "the phone resumes at the chapter the laptop left"
    );
    assert!(
        (place.offset - 0.5).abs() < 0.01,
        "and at the scrolled offset: {}",
        place.offset
    );
    assert_eq!(
        phone.state.profile.last_sync_device.as_deref(),
        Some("laptop")
    );

    // The library card reflects the synced position.
    let (x, y) = phone.find("book-lantern").expect("lantern card");
    assert!(x > 0.0 && y > 0.0);

    // Local-first: a restart with the server down still has the account and place.
    drop(phone);
    let mut reopened = runtime(State::new(
        Store::at(phone_dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    assert_eq!(
        reopened.state.screen,
        Screen::Library,
        "a signed-in profile opens the library"
    );
    assert_eq!(
        reopened
            .state
            .profile
            .progress
            .get("lantern")
            .map(|p| p.chapter),
        Some(2)
    );
    assert!(
        reopened.state.profile.token.is_some(),
        "the session survives a restart"
    );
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
fn an_offline_reader_still_opens_chapters_and_keeps_a_place() {
    let dir = TempDir::new("offline");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    tap(&mut rt, "auth-offline");
    assert_eq!(rt.state.screen, Screen::Library);
    tap(&mut rt, "book-lantern");
    tap(&mut rt, "chapter-2");
    assert_eq!(rt.state.chapter, 2);
    tap(&mut rt, "font-up");
    let larger = rt.state.profile.font_scale;
    assert!(larger > 1.0);
    tap(&mut rt, "theme-toggle");
    assert!(rt.state.profile.dark);
    tap(&mut rt, "reader-back");
    assert_eq!(rt.state.screen, Screen::Detail);

    let saved = Store::at(dir.path()).load().0;
    assert_eq!(saved.progress.get("lantern").map(|p| p.chapter), Some(2));
    assert!(saved.font_scale > 1.0);
    assert!(saved.dark);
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
