use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::reading::{Anchor, Place};
use crate::server::SyncServer;
use crate::source_catalog::CatalogChange;
use crate::source_session::Ask;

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
    runtime_with(
        state,
        view,
        rune::text::TextSystem::new(crate::fonts::FONTS, crate::fonts::FAMILIES),
    )
}

thread_local! {
    static LAST_SELECTION: std::cell::RefCell<Vec<[f32; 4]>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn recording_view(s: &State, cx: &mut Cx<State>) -> El {
    let el = view(s, cx);
    LAST_SELECTION.with(|rects| *rects.borrow_mut() = cx.selection_rects());
    el
}

fn runtime_recording(state: State) -> Runtime<State> {
    runtime_with(
        state,
        recording_view,
        rune::text::TextSystem::new(crate::fonts::FONTS, crate::fonts::FAMILIES),
    )
}

fn runtime_recording_with_text(state: State, text: rune::text::TextSystem) -> Runtime<State> {
    runtime_with(state, recording_view, text)
}

fn runtime_with(
    state: State,
    view: fn(&State, &mut Cx<State>) -> El,
    text: rune::text::TextSystem,
) -> Runtime<State> {
    let mut rt = Runtime::with_text(
        state,
        view,
        (1180.0, 780.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
        text,
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt
}

fn selection_rects(rt: &mut Runtime<State>) -> Vec<[f32; 4]> {
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.0);
    LAST_SELECTION.with(|rects| rects.borrow().clone())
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

fn scroll_control_into_view(rt: &mut Runtime<State>, viewport: &str, key: &str) {
    let (view, _) = rt
        .presented(viewport)
        .unwrap_or_else(|| panic!("no scroll viewport `{viewport}`"));
    for _ in 0..12 {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("no element `{key}`"));
        if rect[1] >= view[1] - 0.5 && rect[1] + rect[3] <= view[1] + view[3] + 0.5 {
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            return;
        }
        let delta = if rect[1] < view[1] { 160.0 } else { -160.0 };
        rt.wheel(view[0] + view[2] / 2.0, view[1] + view[3] / 2.0, delta);
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
    }
    panic!("`{key}` never scrolled into `{viewport}`");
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

fn mounted_paragraph_rows(rt: &Runtime<State>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.contains("-para-") && !key.contains("-text-"))
        })
        .count()
}

#[cfg(unix)]
fn write_plugin_repo(dir: &std::path::Path, version: &str, title: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let binary = dir.join(format!("fixture-{version}"));
    let script = format!(
        r#"#!/bin/sh
input=$(cat)
case "$input" in
  *'"action":"popular"'*) printf '%s' '{{"ok":true,"data":[{{"name":"{title}","path":"/n1","cover":null}}]}}' ;;
  *'"action":"novel"'*) printf '%s' '{{"ok":true,"data":{{"name":"{title}","path":"/n1","author":"Plugin Author","chapters":[{{"name":"Chapter 1","path":"/c1"}}],"total_pages":0}}}}' ;;
  *'"action":"chapter"'*) printf '%s' '{{"ok":true,"data":"First paragraph.\n\nSecond paragraph."}}' ;;
esac
"#
    );
    std::fs::write(&binary, script).expect("write fixture binary");
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
        .expect("make fixture executable");

    write_manifest(dir, version, Some(&binary), 1)
}

#[cfg(unix)]
fn write_manifest(
    dir: &std::path::Path,
    version: &str,
    binary: Option<&std::path::Path>,
    abi: u32,
) -> PathBuf {
    let binary = binary
        .map(|path| format!(r#","binary":"file://{}""#, path.display()))
        .unwrap_or_default();
    let manifest = dir.join("plugins.min.json");
    let entries = format!(
        r#"[{{"id":"fixture","name":"Fixture Source","site":"https://example.invalid","lang":"English","version":"{version}","abi":{abi}{binary}}}]"#
    );
    std::fs::write(&manifest, entries).expect("write fixture manifest");
    manifest
}

#[cfg(unix)]
fn install_fixture_source(rt: &mut Runtime<State>) -> InstalledPlugin {
    use std::collections::BTreeMap;

    let script = r#"#!/bin/sh
input=$(cat)
case "$input" in
  *'"action":"popular"'*) printf '%s' '{"ok":true,"data":[{"name":"Plugin Novel","path":"/n1","cover":null}]}' ;;
  *'"action":"novel"'*) printf '%s' '{"ok":true,"data":{"name":"Plugin Novel","path":"/n1","author":"Plugin Author","chapters":[{"name":"Chapter 1","path":"/c1"},{"name":"Chapter 2","path":"/c2"}],"total_pages":2}}' ;;
  *'"action":"page"'*)
    case "$input" in
      *'"page_id":"2"'*) printf '%s' '{"ok":true,"data":{"chapters":[{"name":"Chapter 3","path":"/c3"},{"name":"Chapter 4","path":"/c4"},{"name":"Chapter 5","path":"/c5"}]}}' ;;
      *) printf '%s' '{"ok":true,"data":{"chapters":[{"name":"Chapter 1","path":"/c1"},{"name":"Chapter 2","path":"/c2"}]}}' ;;
    esac ;;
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
        wasm_abi: 0,
        wasm: None,
        hosts: Vec::new(),
        sha256: None,
    };
    rt.state
        .plugin_host
        .install_bytes(&meta, script.as_bytes())
        .expect("install fixture plugin")
}

#[cfg(unix)]
fn open_fixture_source(rt: &mut Runtime<State>) {
    let installed = install_fixture_source(rt);
    rt.state
        .profile
        .sources
        .installed_mut()
        .push(installed.clone());
    rt.state.source.plugin = Some(installed);
    rt.state.screen = Screen::SourceBrowse;
    rt.state.source.ask(Ask::Popular);
    assert!(pump_until(rt, Duration::from_secs(5), |s| !s
        .source
        .browse
        .is_empty()));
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
    if create {
        type_text(rt, "auth-password-confirm", password);
    }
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
    assert_eq!(place.place().chapter(), 2);
    assert!((place.place().offset() - 0.5).abs() < 0.01);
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
            .map(|p| p.place().chapter()),
        Some(2)
    );
    assert!(reopened.state.profile.token.is_some());
    reopened.frame(0.05);
}

#[test]
fn a_remote_row_that_loses_does_not_claim_the_from_device() {
    let dir = TempDir::new("sync-from-device");
    let mut state = State::new(Store::at(dir.path()), None);
    state.set_progress("fixture-novel", 4, 0.5);
    state.profile.last_sync_device = Some("laptop".into());

    state.merge_remote(vec![ProgressRow {
        novel_id: "fixture-novel".into(),
        chapter: 1,
        offset: 0.0,
        updated_at: 1,
        device: "phone".into(),
    }]);

    assert_eq!(
        state.profile.last_sync_device.as_deref(),
        Some("laptop"),
        "a rejected row must not become the From device"
    );
}

#[test]
fn one_account_syncs_the_library() {
    let server_dir = TempDir::new("library-server");
    let server =
        SyncServer::start("127.0.0.1:0", server_dir.path().join("sync.json")).expect("sync server");
    let server_url = server.url();

    let laptop_dir = TempDir::new("library-laptop");
    let mut laptop = runtime(State::new(
        Store::at(laptop_dir.path()),
        Some(server_url.clone()),
    ));
    laptop.state.profile.device_name = "laptop".into();
    sign_in(&mut laptop, "shelf", "lanternlight", true);
    let key = source_key("fixture", "/one");
    laptop.state.set_source_membership(
        &key,
        "fixture",
        "/one",
        "The Long Road",
        Some("https://cdn.example.com/one.webp"),
        12,
        true,
    );
    assert!(
        pump_until(&mut laptop, Duration::from_secs(15), |s| matches!(
            s.sync_state,
            SyncState::Synced { .. }
        )),
        "laptop never synced the shelf: {:?}",
        laptop.state.sync_state
    );

    let phone_dir = TempDir::new("library-phone");
    let mut phone = runtime(State::new(Store::at(phone_dir.path()), Some(server_url)));
    phone.state.profile.device_name = "phone".into();
    sign_in(&mut phone, "shelf", "lanternlight", false);
    let reference = phone
        .state
        .profile
        .source_refs
        .get(&key)
        .expect("the shelf arrived on the phone");
    assert!(reference.in_library);
    assert_eq!(reference.title, "The Long Road");
    assert_eq!(reference.chapter_count, 12);
    assert_eq!(
        reference.cover.as_deref(),
        Some("https://cdn.example.com/one.webp")
    );
    phone.invalidate();
    phone.frame(0.0);
    assert!(
        phone.find(&format!("library-book-{key}")).is_some(),
        "the synced shelf renders a card"
    );
    assert!(
        phone.find(&format!("library-unread-{key}-12")).is_some(),
        "the synced chapter count drives the unread badge"
    );

    phone
        .state
        .set_source_membership(&key, "fixture", "/one", "The Long Road", None, 12, false);
    assert!(
        pump_until(&mut phone, Duration::from_secs(15), |s| matches!(
            s.sync_state,
            SyncState::Synced { .. }
        )),
        "phone never synced the removal: {:?}",
        phone.state.sync_state
    );

    laptop.state.request_sync();
    assert!(
        pump_until(&mut laptop, Duration::from_secs(15), |s| {
            s.profile
                .source_refs
                .get(&key)
                .is_some_and(|reference| !reference.in_library)
        }),
        "the removal reached the laptop: {:?}",
        laptop.state.sync_state
    );

    // The shelf is local-first: the removal is still there with the server down.
    drop(phone);
    let reopened = State::new(
        Store::at(phone_dir.path()),
        Some("http://127.0.0.1:1".into()),
    );
    let reference = reopened
        .profile
        .source_refs
        .get(&key)
        .expect("tombstone survives restart");
    assert!(!reference.in_library);
    assert_eq!(reference.title, "The Long Road");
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
fn a_stale_auth_reply_cannot_restore_a_signed_out_account() {
    let dir = TempDir::new("stale-auth");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.request_stamp = 7;
    let stale = rt.state.request_stamp;
    rt.state.sign_out();
    let reply = crate::net::SyncReply {
        username: "wren".into(),
        token: Some("stale-token".into()),
        progress: Vec::new(),
        library: Vec::new(),
        synced_at: 0,
    };
    assert!(!rt.state.finish_request(stale, Ok(reply)));
    assert!(rt.state.profile.token.is_none());
    assert!(rt.state.profile.username.is_none());
}

#[test]
fn sign_out_revokes_the_self_hosted_session() {
    let server_dir = TempDir::new("logout-server");
    let server =
        SyncServer::start("127.0.0.1:0", server_dir.path().join("sync.json")).expect("sync server");
    let dir = TempDir::new("logout-client");
    let mut rt = runtime(State::new(Store::at(dir.path()), Some(server.url())));
    sign_in(&mut rt, "wren", "lanternlight", true);
    let token = rt.state.profile.token.clone().expect("signed-in token");
    rt.state.sign_out();
    let api = crate::net::Api::new(server.url(), Some(token));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if api.sync("probe", Vec::new(), Vec::new()).is_err() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "logout never revoked the session"
        );
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn deleting_an_account_removes_the_self_hosted_login() {
    let server_dir = TempDir::new("delete-server");
    let server =
        SyncServer::start("127.0.0.1:0", server_dir.path().join("sync.json")).expect("sync server");
    let dir = TempDir::new("delete-client");
    let mut rt = runtime(State::new(Store::at(dir.path()), Some(server.url())));
    sign_in(&mut rt, "wren", "lanternlight", true);
    rt.state.delete_account();
    assert!(
        pump_until(&mut rt, Duration::from_secs(15), |s| s
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("deleted"))),
        "account deletion never answered: {:?}",
        rt.state.notice
    );
    assert!(rt.state.profile.token.is_none());
    let api = crate::net::Api::new(server.url(), None);
    assert!(
        api.login("wren", "lanternlight", "probe", Vec::new(), Vec::new())
            .is_err(),
        "the deleted account must not sign in"
    );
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
fn auth_fits_a_narrow_desktop_without_clipping() {
    let dir = TempDir::new("auth-narrow");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Auth;
    rt.set_viewport((800.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    for key in [
        "auth-username",
        "auth-password",
        "auth-submit",
        "auth-server-toggle",
    ] {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is laid out"));
        assert!(
            rect[0] >= -0.5 && rect[0] + rect[2] <= 800.5,
            "{key} stays inside the narrow desktop: {rect:?}"
        );
    }
}

#[test]
fn library_source_card_back_returns_to_library() {
    let dir = TempDir::new("library-source-back");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Library;
    rt.state
        .profile
        .sources
        .installed_mut()
        .push(InstalledPlugin {
            id: "fixture-source".into(),
            name: "Fixture Source".into(),
            site: "example.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: 1,
            path: String::new(),
            target: PluginTarget::Native,
            wasm: None,
            hosts: Vec::new(),
            ..InstalledPlugin::default()
        });
    rt.set_viewport((1180.0, 1500.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "library-source-fixture-source");
    assert_eq!(rt.state.screen, Screen::SourceBrowse);
    assert_eq!(rt.state.source.origin, Some(Screen::Library));
    tap(&mut rt, "header-back");
    assert_eq!(rt.state.screen, Screen::Library);
}

#[test]
fn phone_reader_aa_sheet_changes_theme() {
    let dir = TempDir::new("reader-aa-theme");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-theme-light");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Light);
    tap(&mut rt, "reader-theme-dark");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Dark);
}

#[test]
fn notice_dismiss_is_labelled_and_focusable() {
    let dir = TempDir::new("notice-dismiss");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.notice = Some("Saved your change".into());
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let dismiss = a11y_node(&tree, "notice-dismiss").expect("notice close is exposed");
    assert_eq!(dismiss["name"], "Dismiss notice");
    tap(&mut rt, "notice-dismiss");
    assert!(rt.state.notice.is_none());
}

#[test]
fn account_sign_out_requires_confirmation() {
    let dir = TempDir::new("account-signout");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.profile.username = Some("wren".into());
    rt.state.profile.token = Some("token".into());
    rt.state.screen = Screen::Account;
    rt.set_viewport((1180.0, 900.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "account-signout");
    assert!(rt.state.profile.token.is_some(), "first press only arms");
    assert!(rt.find("account-signout-confirm").is_some());
    tap(&mut rt, "account-signout-cancel");
    assert!(rt.state.profile.token.is_some());

    tap(&mut rt, "account-signout");
    tap(&mut rt, "account-signout-confirm");
    assert!(rt.state.profile.token.is_none());
    assert_eq!(rt.state.screen, Screen::Auth);
}

#[test]
fn chapter_search_empty_state_is_clearable() {
    let dir = TempDir::new("chapter-search-empty");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));

    type_text(&mut rt, "chapter-search", "no such chapter");
    assert!(rt.find("chapter-search-clear").is_some());
    tap(&mut rt, "chapter-search-clear");
    assert!(rt.find("source-chapter-0").is_some());
}

#[test]
fn library_offers_source_cards_and_find_sources() {
    let dir = TempDir::new("library-sources");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Library;
    rt.state
        .profile
        .sources
        .installed_mut()
        .push(InstalledPlugin {
            id: "fixture-source".into(),
            name: "Fixture Source".into(),
            site: "example.com".into(),
            lang: "en".into(),
            version: "1.0.0".into(),
            abi: 1,
            path: String::new(),
            target: PluginTarget::Native,
            wasm: None,
            hosts: Vec::new(),
            ..InstalledPlugin::default()
        });
    rt.set_viewport((1180.0, 1500.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("library-source-fixture-source").is_some());
    tap(&mut rt, "library-find-sources");
    assert_eq!(rt.state.screen, Screen::Discover);
}

#[test]
fn phone_touch_scroll_settles_like_a_browser() {
    let dir = TempDir::new("touch-momentum");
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
                in_library: true,
                added_at: i as u64,
                ..SourceRef::default()
            },
        );
    }
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt.find("library-scroll").expect("phone library scroll");
    let before = rt.state.scroll.borrow().offset;

    rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
    rt.frame(0.0);
    assert!(
        rt.selection().is_none(),
        "the touch press starts no selection phase"
    );
    assert_eq!(
        rt.selected_text(),
        None,
        "no text is highlighted while the thumb is down"
    );
    for i in 1..=5 {
        rt.touch(
            1,
            rune::TouchPhase::Moved,
            x,
            y - i as f32 * 24.0,
            i as f64 * 0.01,
        );
    }
    rt.touch(1, rune::TouchPhase::Ended, x, y - 120.0, 0.055);
    rt.frame(1.0 / 60.0);
    let lifted = rt.state.scroll.borrow().offset;
    assert!(
        lifted > before + 100.0,
        "the finger moved the list: {before} -> {lifted}"
    );

    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let coasted = rt.state.scroll.borrow().offset;
    assert!(coasted > lifted, "the lift coasts: {lifted} -> {coasted}");
    assert!(
        coasted - lifted < 900.0,
        "a phone flick settles like a browser, not a long trackpad coast: {coasted} after {lifted}"
    );
}

#[test]
fn touch_double_tap_still_selects_a_word() {
    let dir = TempDir::new("touch-reader-tap-selection");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.0);
    let text_key = format!("{key}-text-0");
    let (x, y) = rt.find(&text_key).expect("the first paragraph is hittable");

    for (start, end) in [(0.0, 0.05), (0.1, 0.15)] {
        rt.touch(1, rune::TouchPhase::Started, x, y, start);
        rt.touch(1, rune::TouchPhase::Ended, x, y, end);
        rt.frame(0.0);
    }

    assert!(
        rt.selection().is_some(),
        "a double tap leaves a placed selection"
    );
    assert!(
        rt.selected_text().is_some(),
        "a double tap selects a word when the second finger lifts"
    );
}

#[test]
fn touch_scrolling_chapter_text_does_not_select_it() {
    let dir = TempDir::new("touch-reader-selection");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.0);
    let text_key = format!("{key}-text-0");
    let (text, _) = rt
        .presented(&text_key)
        .expect("the first paragraph is on screen");
    let (x, y) = rt.find(&text_key).expect("the first paragraph is hittable");
    let before = text[1];

    // A reader who has already tapped the page (the scroll region holds focus) then drags.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.update(|_, tx| tx.select_text(text_key.clone(), 0..9));
    rt.frame(0.0);
    assert!(
        rt.selected_text().is_some(),
        "the reader starts with a visible selection"
    );

    rt.touch(1, rune::TouchPhase::Started, x, y, 0.0);
    for i in 1..=5 {
        rt.touch(
            1,
            rune::TouchPhase::Moved,
            x,
            y - i as f32 * 20.0,
            i as f64 * 0.01,
        );
    }
    rt.touch(1, rune::TouchPhase::Ended, x, y - 100.0, 0.06);
    rt.frame(0.0);

    let after = rt
        .presented(&format!("{key}-text-0"))
        .expect("the first paragraph is still mounted")
        .0[1];
    assert!(
        after < before - 20.0,
        "the touch pans the chapter: {before} -> {after}"
    );
    assert!(
        rt.selection().is_none(),
        "the pan leaves no selection phase"
    );
    assert_eq!(
        rt.selected_text(),
        None,
        "a touch pan scrolls the chapter without selecting its text"
    );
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
                in_library: true,
                added_at: i as u64,
                ..SourceRef::default()
            },
        );
    }
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt.find("library-scroll").expect("library scroll");
    let before = rt.state.scroll.borrow().offset;
    rt.wheel_event(WheelEvent::new(0.0, -12.0).precise(true).at(x, y));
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

#[cfg(not(target_os = "macos"))]
#[test]
fn notched_wheel_scrolls_one_native_step_without_coasting() {
    let dir = TempDir::new("wheel-notch");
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
                in_library: true,
                added_at: i as u64,
                ..SourceRef::default()
            },
        );
    }
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt.find("library-scroll").expect("library scroll");
    let before = rt.state.scroll.borrow().offset;
    rt.wheel_event(WheelEvent::new(0.0, -40.0).at(x, y));
    rt.frame(1.0 / 60.0);
    let after = rt.state.scroll.borrow().offset;
    assert!(
        (after - before - 40.0).abs() < 0.01,
        "one notch moves one native step: {before} -> {after}"
    );
    assert!(
        !rt.state.scroll.borrow().coasting,
        "a notched wheel does not synthesize momentum"
    );

    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        (rt.state.scroll.borrow().offset - after).abs() < 0.01,
        "the notch does not coast after release"
    );

    // Browser wheel events are pixel-precise even for a notched mouse.
    let before = rt.state.scroll.borrow().offset;
    rt.wheel_event(WheelEvent::new(0.0, -100.0).precise(true).at(x, y));
    rt.frame(1.0 / 60.0);
    let after = rt.state.scroll.borrow().offset;
    assert!(
        (after - before - 100.0).abs() < 0.01,
        "a large precise delta moves one native step: {before} -> {after}"
    );
    assert!(
        !rt.state.scroll.borrow().coasting,
        "a large precise delta does not synthesize momentum"
    );
}

#[cfg(unix)]
#[test]
fn one_source_link_adds_the_repository_and_installs_the_source() {
    let repo = TempDir::new("source-link-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("source-link-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    let link = format!("file://{}#fixture", manifest.display());
    type_text(&mut rt, "source-link", &link);
    tap(&mut rt, "source-link-install");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));
    assert_eq!(
        rt.state.profile.sources.repositories(),
        vec![format!("file://{}", manifest.display())],
        "the link adds its repository once"
    );

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    type_text(&mut rt, "source-link", &link);
    tap(&mut rt, "source-link-install");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.1.0")
    }));
    assert_eq!(rt.state.profile.sources.repositories().len(), 1);
    assert!(
        rt.state
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("updated to 1.1.0"))
    );
}

#[cfg(unix)]
#[test]
fn installed_source_shows_available_update() {
    let repo = TempDir::new("update-detection-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("update-detection-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    tap(&mut rt, "repo-refresh");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);

    assert!(
        rt.find("source-update-status-fixture-1.0.0-1.1.0")
            .is_some(),
        "the installed row shows both versions"
    );
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");
}

#[cfg(unix)]
#[test]
fn source_update_versions_compare_numerically() {
    let repo = TempDir::new("update-version-repo");
    let manifest = write_plugin_repo(repo.path(), "1.9.0", "Fixture 1.9");
    let data = TempDir::new("update-version-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.9.0")
    }));

    write_plugin_repo(repo.path(), "1.10.0", "Fixture 1.10");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.10.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-1.9.0-1.10.0")
            .is_some(),
        "1.10.0 is newer than 1.9.0"
    );

    write_plugin_repo(repo.path(), "1.9", "Fixture 1.9");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.9")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-1.9.0-1.9").is_none(),
        "missing segments compare equal"
    );

    write_plugin_repo(repo.path(), "1.8.0", "Fixture 1.8");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.8.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-1.9.0-1.8.0")
            .is_none(),
        "an older catalog version is not an update"
    );

    write_plugin_repo(repo.path(), "not-a-version", "Fixture invalid");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "not-a-version")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-1.9.0-not-a-version")
            .is_none(),
        "a malformed catalog version is ignored"
    );

    rt.state.profile.sources.installed_mut()[0].version = "v1".into();
    rt.state.persist();
    write_plugin_repo(repo.path(), "0.0.0", "Fixture 0");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "0.0.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-v1-0.0.0").is_some(),
        "a malformed installed version is older than any valid version"
    );
}

#[cfg(unix)]
#[test]
fn source_update_replaces_binary_and_keeps_reader_data() {
    let repo = TempDir::new("update-apply-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("update-apply-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    let key = crate::source_key("fixture", "/n1");
    rt.state
        .set_source_membership(&key, "fixture", "/n1", "Fixture Story", None, 0, true);
    rt.state.set_progress(&key, 0, 0.4);
    rt.state.persist();

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("source-update-fixture").is_some());

    rt.set_viewport((390.0, 1400.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    assert!(
        rt.find("source-update-fixture").is_some(),
        "the update action works at phone width"
    );
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.1.0")
    }));
    assert!(rt.state.profile.source_refs[&key].in_library);
    let progress = rt.state.profile.progress.get(&key).expect("progress kept");
    assert_eq!(progress.place().chapter(), 0);
    assert!((progress.place().offset() - 0.4).abs() < 0.01);
    assert!(
        rt.state
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("updated to 1.1.0"))
    );
    assert!(rt.find("source-update-fixture").is_none());

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v2")
    }));

    drop(rt);
    let reopened = State::new(Store::at(data.path()), None);
    assert_eq!(reopened.profile.sources.installed()[0].version, "1.1.0");
    assert!(reopened.profile.source_refs[&key].in_library);
    let progress = reopened.profile.progress.get(&key).expect("progress kept");
    assert_eq!(progress.place().chapter(), 0);
    assert!((progress.place().offset() - 0.4).abs() < 0.01);
}

#[cfg(unix)]
#[test]
fn failed_source_updates_keep_the_old_source() {
    let repo = TempDir::new("update-failure-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("update-failure-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    let empty = repo.path().join("empty");
    std::fs::write(&empty, b"").expect("write empty binary");
    write_manifest(repo.path(), "1.1.0", Some(&empty), 1);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("empty binary"))
    }));
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");
    assert!(rt.find("source-update-fixture").is_some());

    write_manifest(repo.path(), "1.1.5", None, 1);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.5")
    }));
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("has no binary"))
    }));
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");
    assert!(rt.find("source-update-fixture").is_some());

    let missing = repo.path().join("missing-binary");
    write_manifest(repo.path(), "1.2.0", Some(&missing), 1);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.2.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Could not read"))
    }));
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");
    assert!(rt.find("source-update-fixture").is_some());

    let abi_binary = repo.path().join("fixture-1.3.0");
    std::fs::write(
        &abi_binary,
        "#!/bin/sh
input=$(cat)
printf '%s' '{\"ok\":true,\"data\":[]}'
",
    )
    .expect("write ABI fixture");
    write_manifest(repo.path(), "1.3.0", Some(&abi_binary), 2);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("needs ABI 2"))
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("source-update-fixture").is_none());
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");

    let staged_binary = repo.path().join("fixture-1.4.0");
    std::fs::write(
        &staged_binary,
        "#!/bin/sh
input=$(cat)
printf '%s' '{\"ok\":true,\"data\":[]}'
",
    )
    .expect("write staging fixture");
    write_manifest(repo.path(), "1.4.0", Some(&staged_binary), 1);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.4.0")
    }));
    use std::os::unix::fs::PermissionsExt;

    let plugin_dir = rt.state.plugin_host.dir().join("fixture");
    let original_mode = std::fs::metadata(&plugin_dir)
        .expect("plugin directory")
        .permissions()
        .mode();
    std::fs::set_permissions(&plugin_dir, std::fs::Permissions::from_mode(0o555))
        .expect("make plugin directory read-only");
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Could not write"))
    }));
    std::fs::set_permissions(&plugin_dir, std::fs::Permissions::from_mode(original_mode))
        .expect("restore plugin directory permissions");
    assert_eq!(rt.state.profile.sources.installed()[0].version, "1.0.0");
    assert!(rt.find("source-update-fixture").is_some());

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v1")
    }));
}

#[cfg(unix)]
#[test]
fn failed_catalog_refresh_keeps_update_state_until_repository_removal() {
    let repo = TempDir::new("catalog-refresh-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("catalog-refresh-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("source-update-fixture").is_some());
    assert!(
        rt.find("source-install-fixture").is_none(),
        "installed sources stay out of the available list"
    );

    std::fs::write(&manifest, b"not a manifest").expect("corrupt manifest");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Invalid manifest"))
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-fixture").is_some(),
        "a failed refresh keeps the last known catalog"
    );
    assert!(
        rt.find("source-update-status-fixture-1.0.0-1.1.0")
            .is_some()
    );

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v1")
    }));

    rt.state.screen = Screen::Discover;
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "repo-remove-0");
    assert!(rt.state.profile.sources.repositories().is_empty());
    assert!(rt.state.profile.sources.view().available().next().is_none());
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-fixture").is_none(),
        "removing the only repository drops its candidates"
    );
    assert!(rt.find("source-install-fixture").is_none());

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v1")
    }));
}

#[cfg(unix)]
#[test]
fn startup_refresh_populates_the_update_catalog() {
    let repo = TempDir::new("startup-refresh-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("startup-refresh-app");
    let mut state = State::new(Store::at(data.path()), Some("http://127.0.0.1:1".into()));
    state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    crate::setup(&mut state, waker);
    let mut rt = runtime(state);
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
}

#[cfg(unix)]
#[test]
fn duplicate_source_update_requests_are_ignored() {
    let repo = TempDir::new("update-duplicate-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("update-duplicate-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.state.update_catalog_plugin("fixture");
    assert_eq!(rt.state.updating.as_deref(), Some("fixture"));
    rt.state.update_catalog_plugin("fixture");
    assert_eq!(rt.state.updating.as_deref(), Some("fixture"));
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.1.0")
    }));
    assert!(rt.state.updating.is_none());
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
        wasm_abi: 0,
        wasm: None,
        hosts: Vec::new(),
        sha256: None,
    };
    let installed = rt
        .state
        .plugin_host
        .install_bytes(&meta, script.as_bytes())
        .expect("install fixture plugin");
    rt.state
        .profile
        .sources
        .installed_mut()
        .push(installed.clone());
    rt.state.source.plugin = Some(installed);
    rt.state.screen = Screen::SourceBrowse;
    rt.state.source.ask(Ask::Popular);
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
    assert_eq!(reader.paragraph_count(), 2);

    rt.state.reader.set_place(0.4);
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
    assert_eq!(progress.place().chapter(), 0);
    assert!((progress.place().offset() - 0.4).abs() < 0.05);
}

#[test]
fn reader_chrome_hides_while_scrolling_down_and_returns_on_scroll_up() {
    let dir = TempDir::new("reader-chrome");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let reader = state.source.reader.as_mut().expect("reader");
    reader.set_paragraphs(vec![
        "Mira followed the road until the map forgot it, then kept walking because the page kept turning."
            .into();
        28
    ]);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.0);

    let (rect, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    let [x, y, w, h] = rect;
    let shown = rt.presented("source-reader-back").expect("back button").0[1];
    rt.wheel(x + w / 2.0, y + h / 2.0, -260.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let hidden = rt.presented("source-reader-back").expect("back button").0[1];
    assert!(
        hidden < shown - 20.0,
        "the header slides away while reading: {shown} -> {hidden}"
    );

    rt.wheel(x + w / 2.0, y + h / 2.0, 160.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let returned = rt.presented("source-reader-back").expect("back button").0[1];
    assert!(
        returned > hidden + 20.0,
        "scrolling back up returns the header: {hidden} -> {returned}"
    );
}

#[test]
fn reader_arrow_keys_scroll_and_reveal_chrome_at_the_chapter_end() {
    let dir = TempDir::new("reader-arrows");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let reader = state.source.reader.as_mut().expect("reader");
    reader.set_paragraphs(vec![
        "Mira followed the road until the map forgot it, then kept walking because the page kept turning."
            .into();
        28
    ]);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.on_key = Some(on_key);
    rt.invalidate();
    rt.frame(0.0);

    let start = rt.state.scroll.borrow().offset;
    let max = rt.state.scroll.borrow().max;
    let shown_top = rt.presented("source-reader-back").expect("back button").0[1];
    let shown_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(max > 200.0, "the fixture chapter scrolls");
    assert!(shown_top > -1.0, "the title bar starts visible");

    rt.state.scroll.borrow_mut().coasting = true;
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(
        (rt.state.scroll.borrow().offset - start - 40.0).abs() < 0.01,
        "down moves one reading step"
    );
    assert!(
        !rt.state.scroll.borrow().coasting,
        "a reading key stops any wheel coast first"
    );
    assert_eq!(
        rt.state.source.reader.as_ref().unwrap().chapter_index,
        3,
        "scrolling never changes the chapter"
    );

    let after_down = rt.state.scroll.borrow().offset;
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.scroll.borrow().offset,
        after_down,
        "only unmodified arrows scroll the reader"
    );

    for _ in 0..8 {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let hidden_top = rt.presented("source-reader-back").expect("back button").0[1];
    let hidden_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(
        hidden_top < shown_top - 20.0 && hidden_footer > shown_footer + 20.0,
        "chrome hides in the middle: top {shown_top} -> {hidden_top}, footer {shown_footer} -> {hidden_footer}"
    );

    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let after_up = rt.presented("source-reader-back").expect("back button").0[1];
    assert!(
        after_up > hidden_top + 20.0,
        "up returns the chrome in the middle: {hidden_top} -> {after_up} at {}",
        rt.state.scroll.borrow().offset
    );

    let mut presses = 0;
    loop {
        let (offset, limit) = {
            let k = rt.state.scroll.borrow();
            (k.offset, k.max)
        };
        if offset >= limit - 1.0 || presses >= 200 {
            break;
        }
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        presses += 1;
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.scroll.borrow().offset >= rt.state.scroll.borrow().max - 0.01,
        "down clamps at the chapter end"
    );
    let end_top = rt.presented("source-reader-back").expect("back button").0[1];
    let end_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(
        end_top > hidden_top + 20.0 && end_footer < hidden_footer - 20.0,
        "the chapter end reveals chrome: top {hidden_top} -> {end_top}, footer {hidden_footer} -> {end_footer}"
    );

    let end_max = rt.state.scroll.borrow().max;
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(
        (end_max - rt.state.scroll.borrow().offset - 40.0).abs() < 0.01,
        "up moves one reading step"
    );
    assert!(
        rt.presented("source-reader-back").expect("back button").0[1] > -1.0,
        "up keeps the chrome visible at the chapter end"
    );
}

#[test]
fn phone_reader_arrow_keys_and_chrome_use_the_same_boundaries() {
    let dir = TempDir::new("phone-reader-arrows");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let reader = state.source.reader.as_mut().expect("reader");
    reader.set_paragraphs(vec![
        "Mira followed the road until the map forgot it, then kept walking because the page kept turning."
            .into();
        28
    ]);
    let mut rt = Runtime::new(
        state,
        view,
        (390.0, 844.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.on_key = Some(on_key);
    rt.invalidate();
    rt.frame(0.0);

    let start = rt.state.scroll.borrow().offset;
    let max = rt.state.scroll.borrow().max;
    let shown_top = rt.presented("source-reader-back").expect("back button").0[1];
    let shown_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(max > 200.0, "the phone fixture chapter scrolls");

    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(
        (rt.state.scroll.borrow().offset - start - 40.0).abs() < 0.01,
        "the phone reader takes the same reading step"
    );

    for _ in 0..8 {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let hidden_top = rt.presented("source-reader-back").expect("back button").0[1];
    let hidden_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(
        hidden_top < shown_top - 20.0 && hidden_footer > shown_footer + 20.0,
        "phone chrome hides in the middle: top {shown_top} -> {hidden_top}, footer {shown_footer} -> {hidden_footer}"
    );

    let mut presses = 0;
    loop {
        let (offset, limit) = {
            let k = rt.state.scroll.borrow();
            (k.offset, k.max)
        };
        if offset >= limit - 1.0 || presses >= 200 {
            break;
        }
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        presses += 1;
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.scroll.borrow().offset >= rt.state.scroll.borrow().max - 0.01,
        "the phone reader clamps at the chapter end"
    );
    let end_top = rt.presented("source-reader-back").expect("back button").0[1];
    let end_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(
        end_top > hidden_top + 20.0 && end_footer < hidden_footer - 20.0,
        "the phone chapter end reveals chrome: top {hidden_top} -> {end_top}, footer {hidden_footer} -> {end_footer}"
    );
}

#[test]
fn short_reader_chapter_keeps_chrome_visible() {
    let dir = TempDir::new("short-reader");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    state
        .source
        .reader
        .as_mut()
        .unwrap()
        .set_paragraphs(vec!["A short chapter.".into()]);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.on_key = Some(on_key);
    rt.invalidate();
    rt.frame(0.0);

    assert_eq!(rt.state.scroll.borrow().max, 0.0);
    let shown_top = rt.presented("source-reader-back").expect("back button").0[1];
    let shown_footer = rt.presented("source-next-chapter").expect("next").0[1];
    assert!(shown_top > -1.0, "the title bar starts visible");
    assert!(shown_footer < 421.0, "the footer starts visible");

    for key in [Key::Down, Key::Up] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.scroll.borrow().offset, 0.0);
        assert!(
            rt.presented("source-reader-back").expect("back button").0[1] > -1.0,
            "away from the only boundary the chrome would hide"
        );
    }
}

#[test]
fn restored_reader_position_keeps_chrome_visible_until_the_first_manual_scroll() {
    let dir = TempDir::new("reader-restore-chrome");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let reader = state.source.reader.as_mut().expect("reader");
    reader.set_paragraphs(vec![
        "Mira followed the road until the map forgot it, then kept walking because the page kept turning."
            .into();
        28
    ]);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.invalidate();
    rt.frame(0.0);

    let max = rt.state.scroll.borrow().max;
    assert!(max > 200.0, "the fixture chapter scrolls");
    rt.state.reader.seek(0.6);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.scroll.borrow().offset > max * 0.5,
        "the restore moved the viewport"
    );
    assert!(
        rt.presented("source-reader-back").expect("back button").0[1] > -1.0,
        "a restored mid-chapter position starts with the title bar visible"
    );

    for _ in 0..8 {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.presented("source-reader-back").expect("back button").0[1] < -20.0,
        "the first manual scroll after a restore still hides chrome"
    );
}

#[test]
fn arrow_keys_do_not_scroll_outside_the_reader() {
    let dir = TempDir::new("library-arrows");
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
                in_library: true,
                added_at: i as u64,
                ..SourceRef::default()
            },
        );
    }
    rt.invalidate();
    rt.frame(0.0);
    rt.find("library-scroll").expect("library scroll");
    let before = rt.state.scroll.borrow().offset;

    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.scroll.borrow().offset,
        before,
        "the reader shortcut stays in the reader"
    );
}

#[cfg(unix)]
#[test]
fn reader_chapter_buttons_navigate_and_disable_at_bounds() {
    let dir = TempDir::new("reader-nav");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    tap(&mut rt, "source-start");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceReader));
    assert_eq!(rt.state.source.reader.as_ref().unwrap().chapter_index, 0);

    let (next, _) = rt
        .presented("source-next-chapter")
        .expect("next chapter button");
    assert!(next[3] >= 40.0, "next chapter is a touch target: {next:?}");
    let (prev, _) = rt
        .presented("source-prev-chapter")
        .expect("previous chapter button");
    assert!(
        prev[3] >= 40.0,
        "previous chapter is a touch target: {prev:?}"
    );

    let focusable = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element `{key}`"))
            .focusable
    };
    assert!(
        !focusable(&rt, "source-prev-chapter"),
        "previous is disabled on the first chapter"
    );
    assert!(
        focusable(&rt, "source-next-chapter"),
        "next is enabled on the first chapter"
    );

    tap(&mut rt, "source-next-chapter");
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| {
            s.source
                .reader
                .as_ref()
                .is_some_and(|r| r.chapter_index == 1)
        }),
        "next opens the following chapter"
    );
    assert!(
        focusable(&rt, "source-prev-chapter"),
        "previous is enabled on the last loaded chapter"
    );
    assert!(
        !focusable(&rt, "source-next-chapter"),
        "next is disabled on the last loaded chapter"
    );

    tap(&mut rt, "source-prev-chapter");
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| {
            s.source
                .reader
                .as_ref()
                .is_some_and(|r| r.chapter_index == 0)
        }),
        "previous opens the preceding chapter"
    );

    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| {
            s.source
                .reader
                .as_ref()
                .is_some_and(|r| r.chapter_index == 1)
        }),
        "right still opens the next chapter"
    );
    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| {
            s.source
                .reader
                .as_ref()
                .is_some_and(|r| r.chapter_index == 0)
        }),
        "left still opens the previous chapter"
    );
}

#[cfg(unix)]
#[test]
fn source_novel_membership_is_explicit_and_keeps_progress() {
    let dir = TempDir::new("source-membership");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    let key = rt.state.source.novel.as_ref().expect("novel").key.clone();
    let reference = rt
        .state
        .profile
        .source_refs
        .get(&key)
        .expect("opening caches the source ref");
    assert!(!reference.in_library, "opening does not add the novel");
    assert!(rt.find("source-add").is_some());
    assert!(rt.find("source-remove").is_none());

    tap(&mut rt, "source-start");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceReader));
    rt.state.reader.set_place(0.4);
    rt.frame(1.0);
    tap(&mut rt, "source-reader-back");
    assert_eq!(rt.state.screen, Screen::SourceNovel);
    let saved = rt
        .state
        .profile
        .progress
        .get(&key)
        .cloned()
        .expect("reading saved progress");
    assert!((saved.place().offset() - 0.4).abs() < 0.05);

    tap(&mut rt, "source-add");
    assert_eq!(rt.state.screen, Screen::SourceNovel);
    assert!(rt.state.profile.source_refs[&key].in_library);
    assert!(rt.find("source-remove").is_some());

    rt.state.screen = Screen::Library;
    rt.set_viewport((1180.0, 1000.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let card = format!("library-book-{key}");
    assert!(rt.find(&card).is_some(), "added novel appears immediately");
    tap(&mut rt, &card);
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    assert_ne!(
        rt.state.screen,
        Screen::SourceReader,
        "a library card opens the story, not the reader"
    );

    assert_eq!(rt.state.source.origin, Some(Screen::Library));
    tap(&mut rt, "header-back");
    assert_eq!(
        rt.state.screen,
        Screen::Library,
        "back returns to the shelf"
    );
    tap(&mut rt, &card);
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));

    tap(&mut rt, "source-remove");
    assert!(!rt.state.profile.source_refs[&key].in_library);
    assert!(
        rt.state.profile.progress.contains_key(&key),
        "progress is kept"
    );
    assert!(rt.find("source-add").is_some());
    rt.state.screen = Screen::Library;
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find(&card).is_none(), "removal updates the shelf");
    assert!(rt.find("library-empty").is_some());

    // Removal persists across a restart.
    drop(rt);
    let mut reopened = runtime(State::new(Store::at(dir.path()), None));
    assert!(!reopened.state.profile.source_refs[&key].in_library);
    let kept = reopened
        .state
        .profile
        .progress
        .get(&key)
        .cloned()
        .expect("progress survives removal and restart");
    assert!((kept.place().offset() - saved.place().offset()).abs() < 0.01);

    // Re-adding after the restart restores the same place.
    reopened.state.open_source_ref(&key);
    reopened.invalidate();
    reopened.frame(0.0);
    assert_eq!(reopened.state.screen, Screen::SourceNovel);
    tap(&mut reopened, "source-add");
    assert!(reopened.state.profile.source_refs[&key].in_library);
    let restored = reopened
        .state
        .profile
        .progress
        .get(&key)
        .cloned()
        .expect("re-add keeps progress");
    assert_eq!(restored.place().chapter(), saved.place().chapter());
    assert!((restored.place().offset() - saved.place().offset()).abs() < 0.01);

    // The same controls work at phone width.
    reopened.set_viewport((390.0, 844.0), 2.0);
    reopened.frame(1.0 / 120.0);
    reopened.frame(1.0 / 120.0);
    tap(&mut reopened, "source-remove");
    assert!(!reopened.state.profile.source_refs[&key].in_library);
    tap(&mut reopened, "source-add");
    assert!(reopened.state.profile.source_refs[&key].in_library);

    drop(reopened);
    let final_state = State::new(Store::at(dir.path()), None);
    assert!(final_state.profile.source_refs[&key].in_library);
    assert!(final_state.profile.progress.contains_key(&key));
}

#[cfg(unix)]
#[test]
fn refreshing_source_chapters_never_changes_membership() {
    let dir = TempDir::new("source-refresh-membership");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    rt.set_viewport((1180.0, 1200.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let key = rt.state.source.novel.as_ref().expect("novel").key.clone();
    assert_eq!(
        rt.state.source.novel.as_ref().unwrap().total_pages,
        2,
        "the fixture has paged chapters"
    );
    assert_eq!(rt.state.profile.source_refs[&key].chapters.len(), 2);
    assert!(!rt.state.profile.source_refs[&key].in_library);

    tap(&mut rt, "novel-next-page");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        !s.source.loading && s.source.novel.as_ref().is_some_and(|novel| novel.page == 2)
    }));
    assert!(
        !rt.state.profile.source_refs[&key].in_library,
        "a page refresh does not add the novel"
    );
    assert_eq!(
        rt.state.profile.source_refs[&key].chapters.len(),
        3,
        "the cache follows the source page"
    );

    tap(&mut rt, "source-add");
    assert!(rt.state.profile.source_refs[&key].in_library);
    tap(&mut rt, "novel-prev-page");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        !s.source.loading && s.source.novel.as_ref().is_some_and(|novel| novel.page == 1)
    }));
    assert!(
        rt.state.profile.source_refs[&key].in_library,
        "refreshing an added novel keeps membership"
    );
    assert_eq!(
        rt.state.profile.source_refs[&key].chapters.len(),
        2,
        "the added novel's cached chapter count updates"
    );
}

#[cfg(unix)]
#[test]
fn source_browse_toggle_adds_without_opening_the_story() {
    let dir = TempDir::new("source-browse-membership");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    assert_eq!(rt.state.screen, Screen::SourceBrowse);

    tap(&mut rt, "source-library-toggle-0");
    assert_eq!(
        rt.state.screen,
        Screen::SourceBrowse,
        "the toggle consumes its press"
    );
    assert!(
        rt.state.profile.source_refs.values().any(|r| r.in_library),
        "the toggle adds the novel"
    );
    assert!(rt.find("source-in-library-0").is_some());
    assert!(rt.find("source-library-toggle-0").is_some());

    tap(&mut rt, "source-library-toggle-0");
    assert_eq!(rt.state.screen, Screen::SourceBrowse);
    assert!(
        !rt.state.profile.source_refs.values().any(|r| r.in_library),
        "the toggle removes the novel"
    );

    tap(&mut rt, "source-library-toggle-0");
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    tap(&mut rt, "header-back");
    assert_eq!(rt.state.screen, Screen::SourceBrowse);
    assert!(
        rt.find("source-in-library-0").is_some(),
        "returning from the story keeps the in-library state"
    );
}

#[test]
fn continue_rail_does_not_invent_a_place() {
    let dir = TempDir::new("continue-unstarted");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.profile.source_refs.insert(
        "unopened".into(),
        SourceRef {
            key: "unopened".into(),
            plugin_id: "fixture".into(),
            path: "/unopened".into(),
            title: "Unopened Story".into(),
            chapters: (1..=3)
                .map(|index| SourceChapterRef {
                    name: format!("Chapter {index}"),
                    path: format!("/unopened/{index}"),
                    page: None,
                })
                .collect(),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );
    rt.state.screen = Screen::Library;
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("library-book-unopened").is_some());
    assert!(
        rt.find("library-continue").is_none(),
        "a story with no saved place cannot continue"
    );
}

#[test]
fn a_fresh_install_opens_on_a_dark_empty_library() {
    let dir = TempDir::new("fresh-install");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    assert_eq!(
        rt.state.screen,
        Screen::Library,
        "the shelf is the front door"
    );
    assert!(rt.state.profile.dark, "first run starts dark");
    assert!(rt.state.profile.source_refs.is_empty());
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("library-search").is_some());
    assert!(rt.find("library-empty").is_some());
    assert!(rt.find("library-find-sources").is_some());
    assert!(rt.find("book-lantern-road").is_none(), "no demo books");
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    assert!(rt.find("library-empty").is_some(), "phone empty state");
    tap(&mut rt, "library-find-sources");
    assert_eq!(rt.state.screen, Screen::Discover);
}

#[test]
fn legacy_source_refs_load_outside_the_library_and_keep_progress() {
    let dir = TempDir::new("legacy-member");
    let legacy = serde_json::json!({
        "source_refs": {
            "legacy": {
                "key": "legacy",
                "plugin_id": "fixture",
                "path": "/legacy",
                "title": "Legacy Story",
                "chapters": [
                    {"name": "One", "path": "/legacy/1"}
                ],
                "updated_at": 1
            }
        },
        "progress": {
            "legacy": {"chapter": 1, "offset": 0.4, "updated_at": 2}
        }
    });
    std::fs::write(
        Store::at(dir.path()).path(),
        serde_json::to_vec_pretty(&legacy).unwrap(),
    )
    .expect("write legacy profile");

    let state = Store::at(dir.path()).load().profile;
    let reference = state.source_refs.get("legacy").expect("legacy source ref");
    assert!(!reference.in_library, "old cached refs stay off the shelf");
    let progress = state.progress.get("legacy").expect("progress");
    assert_eq!(progress.place().chapter(), 1);
    assert!((progress.place().offset() - 0.4).abs() < 0.01);
}

#[test]
fn corrupt_profile_is_kept_aside_and_replaced() {
    let dir = TempDir::new("corrupt-profile");
    let store = Store::at(dir.path());
    std::fs::write(store.path(), b"{not json").expect("write corrupt profile");
    let loaded = store.load();
    assert!(
        loaded
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("unreadable"))
    );
    assert!(!loaded.profile.device_id.is_empty());
    let aside = std::fs::read_dir(dir.path())
        .expect("data dir")
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains("corrupt"));
    assert!(aside, "the bad profile is kept aside");
}

#[test]
fn newer_profile_is_not_overwritten() {
    let dir = TempDir::new("forward-profile");
    let store = Store::at(dir.path());
    let original = serde_json::json!({
        "schema": 99,
        "theme_set": true,
        "dark": false
    });
    std::fs::write(store.path(), serde_json::to_vec_pretty(&original).unwrap())
        .expect("write newer profile");
    let before = std::fs::read(store.path()).expect("read before");
    let loaded = store.load();
    assert!(loaded.notice.is_some());
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    assert!(store.save(&loaded.profile).is_err());
}

#[test]
fn a_library_member_without_its_plugin_stays_on_the_shelf() {
    let dir = TempDir::new("missing-plugin-card");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.profile.source_refs.insert(
        "orphan".into(),
        SourceRef {
            key: "orphan".into(),
            plugin_id: "missing-source".into(),
            path: "/orphan".into(),
            title: "Orphan Story".into(),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );
    rt.state.screen = Screen::Library;
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("library-book-orphan").is_some());
    tap(&mut rt, "library-book-orphan");
    assert_eq!(rt.state.screen, Screen::Library);
    assert!(rt.find("notice").is_some(), "the reason is visible");
    assert!(
        rt.state
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Install missing-source")),
        "the missing plugin is explained"
    );
}

#[test]
fn library_shows_only_explicit_members_and_filters_them() {
    let dir = TempDir::new("library-members");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.profile.source_refs.insert(
        "alpha".into(),
        SourceRef {
            key: "alpha".into(),
            plugin_id: "fixture".into(),
            path: "/alpha".into(),
            title: "Alpha Story".into(),
            author: Some("Ada".into()),
            chapters: vec![
                SourceChapterRef {
                    name: "One".into(),
                    path: "/alpha/1".into(),
                    page: None,
                },
                SourceChapterRef {
                    name: "Two".into(),
                    path: "/alpha/2".into(),
                    page: None,
                },
                SourceChapterRef {
                    name: "Three".into(),
                    path: "/alpha/3".into(),
                    page: None,
                },
            ],
            in_library: true,
            added_at: 10,
            ..SourceRef::default()
        },
    );
    rt.state.profile.source_refs.insert(
        "beta".into(),
        SourceRef {
            key: "beta".into(),
            plugin_id: "fixture".into(),
            path: "/beta".into(),
            title: "Beta Story".into(),
            chapters: vec![SourceChapterRef {
                name: "One".into(),
                path: "/beta/1".into(),
                page: None,
            }],
            in_library: true,
            added_at: 20,
            ..SourceRef::default()
        },
    );
    rt.state.profile.source_refs.insert(
        "gamma".into(),
        SourceRef {
            key: "gamma".into(),
            plugin_id: "fixture".into(),
            path: "/gamma".into(),
            title: "Gamma Story".into(),
            chapters: vec![SourceChapterRef {
                name: "One".into(),
                path: "/gamma/1".into(),
                page: None,
            }],
            in_library: false,
            added_at: 30,
            ..SourceRef::default()
        },
    );
    rt.state
        .profile
        .progress
        .insert("alpha".into(), Progress::first(Place::new(1, 0.0, 1), None));
    rt.state.screen = Screen::Library;
    rt.set_viewport((1180.0, 1200.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("library-book-alpha").is_some());
    assert!(rt.find("library-book-beta").is_some());
    assert!(rt.find("library-book-gamma").is_none());
    assert!(rt.find("library-unread-alpha-1").is_some());
    assert!(rt.find("library-count").is_some());

    // Newest addition first: beta was added after alpha.
    let (alpha, _) = rt.presented("library-book-alpha").expect("alpha card");
    let (beta, _) = rt.presented("library-book-beta").expect("beta card");
    assert!(beta[1] <= alpha[1], "newer member comes first");

    type_text(&mut rt, "library-search", "Alpha");
    assert!(rt.find("library-book-alpha").is_some());
    assert!(rt.find("library-book-beta").is_none());
    assert!(rt.find("library-book-gamma").is_none());

    rt.state.library_query.clear();
    rt.invalidate();
    rt.frame(0.0);
    rt.state
        .profile
        .source_refs
        .get_mut("alpha")
        .unwrap()
        .in_library = false;
    rt.state
        .profile
        .source_refs
        .get_mut("beta")
        .unwrap()
        .in_library = false;
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("library-empty").is_some());
    assert!(rt.find("library-find-sources").is_some());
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
        wasm_abi: 0,
        wasm: None,
        hosts: Vec::new(),
        sha256: None,
    };
    let installed = rt
        .state
        .plugin_host
        .install_bytes(&meta, script.as_bytes())
        .expect("install fixture plugin");
    rt.state
        .profile
        .sources
        .installed_mut()
        .push(installed.clone());
    rt.state.source.plugin = Some(installed);
    rt.state.screen = Screen::SourceBrowse;
    rt.state.source.ask(Ask::Popular);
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

#[cfg(unix)]
fn curated_entry(manifest: &std::path::Path, id: &str, status: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "name": "Fixture Source",
        "link": format!("file://{}#{id}", manifest.display()),
        "site": "https://example.invalid",
        "lang": "en",
        "lang_label": "English",
        "description": "A fixture source for discovery.",
        "tags": ["fixture", "test"],
        "version": "1.0.0",
        "platforms": ["linux-x86_64"],
        "status": status
    })
}

#[cfg(unix)]
fn write_curated_index(
    dir: &std::path::Path,
    entries: Vec<serde_json::Value>,
) -> std::path::PathBuf {
    let path = dir.join("sources.json");
    let body = serde_json::json!({
        "schema": "taishan.sources.v1",
        "updated_at": "2026-11-13T22:00:00Z",
        "sources": entries
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&body).unwrap()).expect("write curated index");
    path
}

#[cfg(unix)]
fn browse_index(rt: &mut Runtime<State>, index: &std::path::Path) {
    rt.state.source_index_url = format!("file://{}", index.display());
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(rt, "curated-browse");
    assert!(
        pump_until(rt, Duration::from_secs(5), |s| {
            s.source_index.is_some() && !s.source_index_loading
        }),
        "the curated index never loaded: {:?}",
        rt.state.source_index_error
    );
}

#[cfg(unix)]
#[test]
fn curated_index_lists_entries_and_statuses() {
    let repo = TempDir::new("curated-list-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-list-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![
            curated_entry(&manifest, "fixture", "active"),
            curated_entry(&manifest, "deprecated-fixture", "deprecated"),
            curated_entry(&manifest, "broken-fixture", "broken"),
        ],
    );
    let data = TempDir::new("curated-list-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    assert!(rt.find("curated-entry-fixture").is_some());
    assert!(rt.find("curated-install-fixture").is_some());
    assert!(rt.find("curated-entry-deprecated-fixture").is_some());
    assert!(rt.find("curated-install-deprecated-fixture").is_some());
    assert!(rt.find("curated-entry-broken-fixture").is_some());
    assert!(
        rt.find("curated-install-broken-fixture").is_none(),
        "broken entries have no install action"
    );
    assert!(rt.find("curated-unavailable-broken-fixture").is_some());
}

#[test]
fn curated_index_is_fetched_only_on_demand() {
    let dir = TempDir::new("curated-on-demand");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1100.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(
        rt.find("curated-browse").is_some(),
        "Discover offers a browse action before any fetch"
    );
    assert!(
        rt.state.source_index.is_none(),
        "opening Discover never fetches the curated index"
    );
}

#[cfg(unix)]
#[test]
fn installing_a_curated_entry_uses_the_source_link_path() {
    let repo = TempDir::new("curated-install-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-install-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-install-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    tap(&mut rt, "curated-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));
    assert_eq!(
        rt.state.profile.sources.repositories(),
        vec![format!("file://{}", manifest.display())],
        "the curated link adds its repository"
    );
    assert!(
        rt.find("curated-entry-fixture").is_none(),
        "the installed entry disappears from the curated list"
    );

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v1")
    }));
}

#[cfg(unix)]
#[test]
fn curated_index_survives_restart_and_refresh_failure() {
    let repo = TempDir::new("curated-cache-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-cache-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-cache-app");
    {
        let mut rt = runtime(State::new(Store::at(data.path()), None));
        browse_index(&mut rt, &index);
        assert!(rt.state.source_index.is_some());
        assert_eq!(
            rt.state.source_index_fetched_url,
            format!("file://{}", index.display())
        );
    }
    drop(index_dir);

    let mut reopened = runtime(State::new(Store::at(data.path()), None));
    assert!(
        reopened.state.source_index.is_some(),
        "the last successful index loads without a fetch"
    );
    assert_eq!(
        reopened.state.source_index_fetched_url,
        format!("file://{}", index.display()),
        "the cache remembers the URL it came from"
    );
    reopened.state.source_index_url = format!("file://{}", index.display());
    reopened.state.screen = Screen::Discover;
    reopened.set_viewport((1180.0, 1400.0), 2.0);
    reopened.invalidate();
    reopened.frame(0.0);
    tap(&mut reopened, "curated-refresh");
    assert!(pump_until(&mut reopened, Duration::from_secs(5), |s| {
        s.source_index_error.is_some() && !s.source_index_loading
    }));
    assert!(
        reopened.find("curated-entry-fixture").is_some(),
        "a failed refresh keeps the last successful list"
    );
    assert!(
        reopened.find("curated-refresh").is_some(),
        "the stale list still offers a retry"
    );

    std::fs::create_dir_all(index.parent().unwrap()).expect("recreate index directory");
    std::fs::write(&index, b"not json").expect("write invalid index");
    tap(&mut reopened, "curated-refresh");
    assert!(pump_until(&mut reopened, Duration::from_secs(5), |s| {
        s.source_index_error
            .as_deref()
            .is_some_and(|e| e.contains("Invalid curated index"))
            && !s.source_index_loading
    }));
    assert!(
        reopened.find("curated-entry-fixture").is_some(),
        "an invalid refresh does not replace the cache"
    );
}

#[cfg(unix)]
fn rejected_curated_index(body: &str) -> String {
    let index_dir = TempDir::new("curated-reject-index");
    let index = index_dir.path().join("sources.json");
    std::fs::write(&index, body).expect("write rejected index");
    let data = TempDir::new("curated-reject-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    rt.state.source_index_url = format!("file://{}", index.display());
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1200.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "curated-browse");
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| {
            s.source_index_error.is_some() && !s.source_index_loading
        }),
        "the invalid index was accepted"
    );
    assert!(
        rt.state.source_index.is_none(),
        "no partial index is shown or cached"
    );
    rt.state.source_index_error.clone().unwrap()
}

#[cfg(unix)]
#[test]
fn curated_index_rejects_invalid_documents_as_a_whole() {
    let unsupported =
        r#"{"schema":"taishan.sources.v2","updated_at":"2026-11-13T22:00:00Z","sources":[]}"#;
    assert!(rejected_curated_index(unsupported).contains("Unsupported"));

    let duplicate_ids = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[
            {"id":"fixture","name":"One","link":"file:///tmp/a.json#fixture","status":"active"},
            {"id":"fixture","name":"Two","link":"file:///tmp/b.json#fixture","status":"active"}
        ]
    }"#;
    assert!(rejected_curated_index(duplicate_ids).contains("Duplicate source id"));

    let unsafe_id = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[{"id":"../evil","name":"Evil","link":"file:///tmp/a.json#../evil","status":"active"}]
    }"#;
    assert!(rejected_curated_index(unsafe_id).contains("Invalid plugin id"));

    let missing_id = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[{"name":"Missing","link":"file:///tmp/a.json#fixture"}]
    }"#;
    assert!(rejected_curated_index(missing_id).contains("Invalid plugin id"));

    let bad_link = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[{"id":"fixture","name":"Bad","link":"javascript:alert(1)"}]
    }"#;
    assert!(rejected_curated_index(bad_link).contains("invalid source link"));

    let duplicate_links = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[
            {"id":"fixture","name":"One","link":"file:///tmp/a.json#fixture","status":"active"},
            {"id":"fixture","name":"Two","link":"file:///tmp/a.json#fixture","status":"active"}
        ]
    }"#;
    assert!(rejected_curated_index(duplicate_links).contains("Duplicate source link"));

    let missing_status = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[{"id":"fixture","name":"Missing status","link":"file:///tmp/a.json#fixture"}]
    }"#;
    assert!(rejected_curated_index(missing_status).contains("missing its status"));

    let missing_name = r#"{
        "schema":"taishan.sources.v1",
        "updated_at":"2026-11-13T22:00:00Z",
        "sources":[{"id":"fixture","link":"file:///tmp/a.json#fixture"}]
    }"#;
    assert!(rejected_curated_index(missing_name).contains("missing its name"));
}

#[cfg(unix)]
#[test]
fn unknown_curated_status_is_unavailable_not_installable() {
    let repo = TempDir::new("curated-status-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let mut entry = curated_entry(&manifest, "fixture", "unknown");
    entry["id"] = serde_json::json!("fixture");
    let index_dir = TempDir::new("curated-status-index");
    let index = write_curated_index(index_dir.path(), vec![entry]);
    let data = TempDir::new("curated-status-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    assert!(rt.find("curated-entry-fixture").is_some());
    assert!(rt.find("curated-install-fixture").is_none());
    assert!(rt.find("curated-unavailable-fixture").is_some());
}

#[cfg(unix)]
#[test]
fn curated_install_fails_cleanly_when_the_manifest_lacks_the_source() {
    let repo = TempDir::new("curated-missing-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-missing-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "missing", "active")],
    );
    let data = TempDir::new("curated-missing-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    let installed = install_fixture_source(&mut rt);
    rt.state.profile.sources.installed_mut().push(installed);
    browse_index(&mut rt, &index);

    tap(&mut rt, "curated-install-missing");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("not in that repository"))
    }));
    assert!(
        rt.state
            .profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture"),
        "the failed curated install leaves installed sources alone"
    );
    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        !s.source.browse.is_empty()
    }));
}

#[cfg(unix)]
#[test]
fn curated_install_fails_cleanly_for_an_incompatible_abi() {
    let repo = TempDir::new("curated-abi-repo");
    let binary = repo.path().join("fixture");
    std::fs::write(&binary, b"#!/bin/sh\n").expect("write binary");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
            .expect("make executable");
    }
    let manifest = write_manifest(repo.path(), "1.0.0", Some(&binary), 2);
    let index_dir = TempDir::new("curated-abi-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-abi-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    tap(&mut rt, "curated-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("needs ABI 2"))
    }));
    assert!(rt.state.profile.sources.installed().is_empty());
    assert!(rt.state.profile.sources.repositories().is_empty());
}

#[cfg(unix)]
#[test]
fn curated_install_failure_rolls_back_repository_and_catalog() {
    let repo = TempDir::new("curated-rollback-repo");
    let missing_binary = repo.path().join("missing-binary");
    let manifest = write_manifest(repo.path(), "1.0.0", Some(&missing_binary), 1);
    let index_dir = TempDir::new("curated-rollback-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-rollback-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    tap(&mut rt, "curated-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Could not read"))
    }));
    assert!(
        rt.state.profile.sources.repositories().is_empty(),
        "a failed curated install does not leave its repository behind"
    );
    assert!(
        rt.state.profile.sources.view().available().next().is_none(),
        "a failed curated install does not leave its catalog entry behind"
    );
    assert!(rt.state.profile.sources.view().available().next().is_none());
    assert!(rt.state.profile.sources.installed().is_empty());
}

#[cfg(unix)]
#[test]
fn curated_index_does_not_drive_updates_or_removal() {
    let repo = TempDir::new("curated-update-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-update-index");
    let mut entry = curated_entry(&manifest, "fixture", "active");
    entry["version"] = serde_json::json!("9.9.9");
    let index = write_curated_index(index_dir.path(), vec![entry.clone()]);
    let data = TempDir::new("curated-update-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);
    tap(&mut rt, "curated-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture")
    }));
    assert!(
        rt.find("source-update-fixture").is_none(),
        "index version metadata does not create an update"
    );

    write_plugin_repo(repo.path(), "1.1.0", "Fixture v2");
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("source-update-status-fixture-1.0.0-1.1.0")
            .is_some(),
        "the manifest still drives the update candidate"
    );

    write_curated_index(index_dir.path(), vec![]);
    tap(&mut rt, "curated-refresh");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        !s.source_index_loading && s.source_index.is_some()
    }));
    assert!(
        rt.state
            .profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture"),
        "removing the entry never uninstalls the source"
    );
    assert!(
        rt.state
            .profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    );
    assert!(
        rt.find("source-update-status-fixture-1.0.0-1.1.0")
            .is_some()
    );
    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        !s.source.browse.is_empty()
    }));
}

#[cfg(unix)]
#[test]
fn curated_index_refresh_does_not_touch_the_source_catalog() {
    let repo = TempDir::new("curated-catalog-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-catalog-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-catalog-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    rt.state
        .apply_catalog(crate::source_catalog::CatalogChange::AddRepository(
            format!("file://{}", manifest.display()),
        ));
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    let catalog = rt
        .state
        .profile
        .sources
        .view()
        .available()
        .cloned()
        .collect::<Vec<_>>();
    browse_index(&mut rt, &index);

    std::fs::write(&index, b"not json").expect("corrupt index");
    tap(&mut rt, "curated-refresh");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source_index_error.is_some() && !s.source_index_loading
    }));
    assert_eq!(
        rt.state
            .profile
            .sources
            .view()
            .available()
            .cloned()
            .collect::<Vec<_>>(),
        catalog
    );
}

#[cfg(unix)]
#[test]
fn curated_sources_fit_phone_and_desktop_widths() {
    let repo = TempDir::new("curated-layout-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let index_dir = TempDir::new("curated-layout-index");
    let index = write_curated_index(
        index_dir.path(),
        vec![curated_entry(&manifest, "fixture", "active")],
    );
    let data = TempDir::new("curated-layout-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);

    let (wide, _) = rt
        .presented("curated-entry-fixture")
        .expect("desktop entry");
    assert!(wide[2] > 500.0, "desktop entry uses the content width");

    rt.set_viewport((390.0, 844.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);
    let (phone, _) = rt.presented("curated-entry-fixture").expect("phone entry");
    assert!(
        phone[2] <= 358.5,
        "phone entry fits the mobile gutter: {phone:?}"
    );
    assert!(rt.find("curated-install-fixture").is_some());
}

#[cfg(unix)]
#[test]
fn curated_first_failure_and_empty_index_are_distinct() {
    let data = TempDir::new("curated-first-failure-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    rt.state.source_index_url = format!(
        "file://{}",
        data.path().join("missing-index.json").display()
    );
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1200.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "curated-browse");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source_index_error.is_some() && !s.source_index_loading
    }));
    assert!(rt.state.source_index.is_none());
    assert!(rt.find("curated-error").is_some());
    assert!(rt.find("curated-retry").is_some());

    let index_dir = TempDir::new("curated-empty-index");
    let index = write_curated_index(index_dir.path(), vec![]);
    let data = TempDir::new("curated-empty-app");
    let mut rt = runtime(State::new(Store::at(data.path()), None));
    browse_index(&mut rt, &index);
    assert!(rt.state.source_index.is_some());
    assert!(rt.state.source_index_error.is_none());
    assert!(rt.find("curated-empty").is_some());
}

#[test]
fn a_source_cover_survives_a_profile_roundtrip() {
    let dir = TempDir::new("cover-roundtrip");
    let mut state = State::new(Store::at(dir.path()), None);
    state.profile.source_refs.insert(
        "cover-key".into(),
        SourceRef {
            key: "cover-key".into(),
            plugin_id: "fixture".into(),
            path: "/cover".into(),
            title: "Cover Story".into(),
            cover: Some("https://cdn.example.com/cover.webp".into()),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );
    state.persist();
    let reopened = State::new(Store::at(dir.path()), None);
    assert_eq!(
        reopened
            .profile
            .source_refs
            .get("cover-key")
            .and_then(|reference| reference.cover.as_deref()),
        Some("https://cdn.example.com/cover.webp")
    );
}

#[test]
fn opening_a_library_story_keeps_its_stored_cover() {
    let dir = TempDir::new("library-cover-header");
    let mut state = State::new(Store::at(dir.path()), None);
    state
        .profile
        .sources
        .replace_installed(vec![fixture_plugin()]);
    state.profile.source_refs.insert(
        "fixture::/one".into(),
        SourceRef {
            key: "fixture::/one".into(),
            plugin_id: "fixture".into(),
            path: "/one".into(),
            title: "The Long Road".into(),
            cover: Some("https://cdn.example.com/cover.webp".into()),
            chapters: vec![SourceChapterRef {
                name: "One".into(),
                path: "/one/1".into(),
                page: None,
            }],
            page: "1".into(),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );

    state.open_source_ref("fixture::/one");

    let novel = state.source.novel.expect("story view");
    assert_eq!(
        novel.meta.cover.as_deref(),
        Some("https://cdn.example.com/cover.webp"),
        "the story header must use the shelf's stored cover before the source answers"
    );
    assert_eq!(novel.plugin_id, "fixture");
}

#[test]
fn unusable_plugin_covers_never_reach_the_browse_list() {
    let dir = TempDir::new("plugin-cover-sanitize");
    let mut state = State::new(Store::at(dir.path()), None);
    state.source.deliver_browse(
        serde_json::from_value(serde_json::json!([
            {"name": "Relative", "path": "/relative", "cover": "/covers/relative.jpg"},
            {"name": "Badge", "path": "/badge", "cover": "data:image/gif;base64,AAAA"},
            {"name": "Placeholder", "path": "/placeholder", "cover": "https://cdn.example.com/cover-not-available.png"},
            {"name": "Plain", "path": "/plain", "cover": "http://cdn.example.com/cover.jpg"},
            {"name": "Missing", "path": "/missing", "cover": null}
        ]))
        .expect("novels"),
    );

    let covers: Vec<Option<String>> = state
        .source
        .browse
        .iter()
        .map(|novel| novel.cover.clone())
        .collect();
    assert_eq!(
        covers,
        vec![
            None,
            None,
            None,
            Some("https://cdn.example.com/cover.jpg".into()),
            None,
        ]
    );
}

#[test]
fn a_story_page_without_a_cover_keeps_the_shelved_one() {
    let dir = TempDir::new("story-cover-preserve");
    let mut state = State::new(Store::at(dir.path()), None);
    state
        .profile
        .sources
        .replace_installed(vec![fixture_plugin()]);
    state.profile.source_refs.insert(
        "fixture::/one".into(),
        SourceRef {
            key: "fixture::/one".into(),
            plugin_id: "fixture".into(),
            path: "/one".into(),
            title: "The Long Road".into(),
            cover: Some("https://cdn.example.com/cover.webp".into()),
            in_library: true,
            added_at: 1,
            ..SourceRef::default()
        },
    );
    state.source.plugin = Some(fixture_plugin());
    state.source.novel = Some(SourceNovelView {
        meta: SourceNovel {
            name: "The Long Road".into(),
            path: "/one".into(),
            ..SourceNovel::default()
        },
        chapters: Vec::new(),
        page: 1,
        total_pages: 1,
        key: "fixture::/one".into(),
        plugin_id: "fixture".into(),
    });

    state.remember_source_ref();

    assert_eq!(
        state
            .profile
            .source_refs
            .get("fixture::/one")
            .and_then(|reference| reference.cover.as_deref()),
        Some("https://cdn.example.com/cover.webp")
    );
}

#[test]
fn library_view_sort_filter_and_continue_rail_persist() {
    let dir = TempDir::new("library-prefs");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    let chapters = (1..=3)
        .map(|index| SourceChapterRef {
            name: format!("Chapter {index}"),
            path: format!("/chapter/{index}"),
            page: None,
        })
        .collect::<Vec<_>>();
    rt.state.profile.source_refs.insert(
        "alpha".into(),
        SourceRef {
            key: "alpha".into(),
            plugin_id: "fixture".into(),
            path: "/alpha".into(),
            title: "Alpha Story".into(),
            author: Some("Ada".into()),
            chapters: chapters.clone(),
            read_chapters: (0..3).collect(),
            in_library: true,
            added_at: 10,
            ..SourceRef::default()
        },
    );
    rt.state.profile.source_refs.insert(
        "beta".into(),
        SourceRef {
            key: "beta".into(),
            plugin_id: "fixture".into(),
            path: "/beta".into(),
            title: "Beta Story".into(),
            author: Some("Bo".into()),
            chapters,
            read_chapters: [1].into_iter().collect(),
            in_library: true,
            added_at: 20,
            ..SourceRef::default()
        },
    );
    rt.state.profile.progress.insert(
        "beta".into(),
        Progress::first(Place::new(1, 0.25, 10), None),
    );
    rt.state.screen = Screen::Library;
    rt.set_viewport((1180.0, 1200.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("library-continue").is_some());
    tap(&mut rt, "library-view-list");
    assert_eq!(
        rt.state.profile.library_view,
        crate::store::LibraryView::List
    );
    assert!(rt.find("library-view-list").is_some());

    tap(&mut rt, "library-filter");
    assert_eq!(
        rt.state.profile.library_filter,
        crate::store::LibraryFilter::Unread
    );
    assert!(rt.find("library-book-beta").is_some());
    assert!(
        rt.find("library-book-alpha").is_none(),
        "finished stories leave the unread filter"
    );

    tap(&mut rt, "library-sort");
    assert_eq!(
        rt.state.profile.library_sort,
        crate::store::LibrarySort::Title
    );
    drop(rt);

    let reopened = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    assert_eq!(
        reopened.state.profile.library_view,
        crate::store::LibraryView::List
    );
    assert_eq!(
        reopened.state.profile.library_filter,
        crate::store::LibraryFilter::Unread
    );
    assert_eq!(
        reopened.state.profile.library_sort,
        crate::store::LibrarySort::Title
    );
}

#[test]
fn theme_mode_resolves_system_and_explicit_choices() {
    assert!(!ThemeMode::System.resolve(false));
    assert!(ThemeMode::System.resolve(true));
    assert!(!ThemeMode::Light.resolve(true));
    assert!(ThemeMode::Dark.resolve(false));
}

#[test]
fn legacy_theme_choice_migrates_to_a_theme_mode() {
    let dir = TempDir::new("legacy-theme");
    let legacy = serde_json::json!({
        "dark": false,
        "theme_set": true
    });
    std::fs::write(
        Store::at(dir.path()).path(),
        serde_json::to_vec_pretty(&legacy).unwrap(),
    )
    .expect("write legacy profile");

    let state = Store::at(dir.path()).load().profile;
    assert_eq!(state.theme_mode(), ThemeMode::Light);
    assert!(!state.dark);
}

#[test]
fn settings_theme_and_library_controls_persist() {
    let dir = TempDir::new("settings");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.screen = Screen::Settings;
    rt.set_viewport((1180.0, 1600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(rt.find("settings-theme-system").is_some());
    tap(&mut rt, "settings-theme-light");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Light);
    assert!(!rt.state.profile.dark);

    tap(&mut rt, "settings-theme-system");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::System);
    tap(&mut rt, "settings-theme-dark");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Dark);
    assert!(rt.state.profile.dark);

    tap(&mut rt, "settings-view-list");
    assert_eq!(
        rt.state.profile.library_view,
        crate::store::LibraryView::List
    );
    tap(&mut rt, "settings-sort-title");
    assert_eq!(
        rt.state.profile.library_sort,
        crate::store::LibrarySort::Title
    );
    tap(&mut rt, "settings-filter-reading");
    assert_eq!(
        rt.state.profile.library_filter,
        crate::store::LibraryFilter::Reading
    );

    let before = rt.state.profile.font_scale;
    tap(&mut rt, "reader-typography-font-up");
    assert!(rt.state.profile.font_scale > before);
    drop(rt);

    let reopened = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    assert_eq!(reopened.state.profile.theme_mode(), ThemeMode::Dark);
    assert_eq!(
        reopened.state.profile.library_view,
        crate::store::LibraryView::List
    );
    assert_eq!(
        reopened.state.profile.library_sort,
        crate::store::LibrarySort::Title
    );
    assert_eq!(
        reopened.state.profile.library_filter,
        crate::store::LibraryFilter::Reading
    );
}

#[test]
fn account_theme_switch_sets_an_explicit_mode() {
    let dir = TempDir::new("account-theme");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.state.screen = Screen::Account;
    rt.set_viewport((1180.0, 900.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "account-theme-light");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Light);
    assert!(!rt.state.profile.dark);
    tap(&mut rt, "account-theme-dark");
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Dark);
    assert!(rt.state.profile.dark);
}

#[test]
fn settings_and_account_share_reader_typography_values() {
    let dir = TempDir::new("settings-account-typography");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    state.profile.set_theme_mode(ThemeMode::Light);
    state.profile.progress.insert(
        source_key("fixture", "/one"),
        Progress::first(Place::new(3, 0.25, 7), None),
    );
    let mut rt = runtime(state);
    rt.set_viewport((1180.0, 1500.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "source-typography");
    for key in [
        "reader-typography-leading-relaxed",
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
    ] {
        scroll_control_into_view(&mut rt, "reader-typography-panel", key);
        tap(&mut rt, key);
    }

    rt.state.screen = Screen::Settings;
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    for key in [
        "reader-typography-leading-relaxed",
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
    ] {
        assert!(
            has_a11y_state(
                a11y_node(&tree, key).unwrap_or_else(|| panic!("settings exposes {key}")),
                "checked"
            ),
            "Settings shows the reader value for {key}"
        );
    }
    assert_eq!(
        a11y_node(&tree, "reader-typography-font-up").expect("settings text size")["name"],
        "Larger text"
    );

    tap(&mut rt, "reader-typography-measure-narrow");
    rt.state.screen = Screen::Account;
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    assert!(has_a11y_state(
        a11y_node(&tree, "reader-typography-measure-narrow").expect("account measure"),
        "checked"
    ));
    tap(&mut rt, "reader-typography-typeface-sans");
    tap(&mut rt, "reader-typography-measure-wide");
    assert_eq!(
        rt.state.profile.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Sans
    );
    assert_eq!(
        rt.state.profile.reader_prefs.measure,
        crate::reader_prefs::Measure::Wide
    );

    rt.state.screen = Screen::SourceReader;
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        (rt.presented("reader-body-column").expect("reader body").0[2] - 760.0).abs() < 0.75,
        "the Account change drives the next reader view"
    );

    rt.state.screen = Screen::Settings;
    rt.invalidate();
    rt.frame(0.0);
    scroll_control_into_view(&mut rt, "settings-scroll", "reader-typography-reset");
    tap(&mut rt, "reader-typography-reset");
    assert_eq!(
        rt.state.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
    assert_eq!(rt.state.profile.font_scale, 1.0);
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Light);
    assert_eq!(
        rt.state
            .profile
            .progress
            .get(&source_key("fixture", "/one"))
            .expect("progress")
            .place()
            .offset(),
        0.25
    );

    rt.state.screen = Screen::Account;
    rt.invalidate();
    rt.frame(0.0);
    scroll_control_into_view(
        &mut rt,
        "account-scroll",
        "reader-typography-typeface-serif",
    );
    tap(&mut rt, "reader-typography-typeface-serif");
    scroll_control_into_view(&mut rt, "account-scroll", "reader-typography-reset");
    tap(&mut rt, "reader-typography-reset");
    assert_eq!(
        rt.state.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default(),
        "Account reset restores the same defaults"
    );
    assert_eq!(rt.state.profile.font_scale, 1.0);
    assert_eq!(rt.state.profile.theme_mode(), ThemeMode::Light);
}

#[test]
fn settings_typography_controls_fit_phone_and_desktop_widths() {
    let dir = TempDir::new("settings-account-phone");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.state.screen = Screen::Settings;
    rt.invalidate();
    rt.frame(0.0);
    for key in [
        "reader-typography-font-down",
        "reader-typography-leading-standard",
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
        "reader-typography-reset",
    ] {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is present"));
        assert!(
            rect[0] >= -0.5 && rect[0] + rect[2] <= 390.5,
            "{key} fits the phone width: {rect:?}"
        );
    }

    rt.state.screen = Screen::Account;
    rt.invalidate();
    rt.frame(0.0);
    for key in [
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
        "reader-typography-reset",
    ] {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is present"));
        assert!(
            rect[0] >= -0.5 && rect[0] + rect[2] <= 390.5,
            "{key} fits the phone width: {rect:?}"
        );
    }

    rt.set_viewport((1180.0, 1000.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    for key in [
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
        "reader-typography-reset",
    ] {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is present"));
        assert!(
            rect[0] >= -0.5 && rect[0] + rect[2] <= 1180.5,
            "{key} fits the desktop width: {rect:?}"
        );
    }
}

#[test]
fn release_contract_lists_every_native_scene() {
    let contract: serde_json::Value =
        serde_json::from_str(include_str!("../release.json")).expect("release contract");
    let expected: Vec<&str> = scenes().iter().map(|(name, _)| *name).collect();
    let listed: Vec<&str> = contract["native_scenes"]
        .as_array()
        .expect("native_scenes")
        .iter()
        .map(|value| value.as_str().expect("scene name"))
        .collect();
    assert_eq!(listed, expected);
}

#[test]
fn settings_and_shell_show_the_package_version() {
    let dir = TempDir::new("settings-version");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));

    rt.state.screen = Screen::Settings;
    rt.set_viewport((1180.0, 1600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let settings =
        a11y_node(&tree, "settings-version").expect("Settings shows the version")["name"]
            .as_str()
            .expect("version name")
            .to_string();
    assert!(settings.contains(env!("CARGO_PKG_VERSION")));

    rt.state.screen = Screen::Library;
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        keyed_text(&rt, "shell-version").as_deref(),
        settings.strip_prefix("Version: ")
    );
}

#[test]
fn settings_is_reachable_from_the_phone_header() {
    let dir = TempDir::new("settings-phone");
    let mut rt = runtime(State::new(Store::at(dir.path()), None));
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "header-settings");
    assert_eq!(rt.state.screen, Screen::Settings);
    assert!(rt.find("settings-scroll").is_some());
}

#[cfg(unix)]
#[test]
fn chapter_search_bulk_mark_read_and_opening_mark_read_state() {
    let dir = TempDir::new("chapter-controls");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-item-0");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));

    type_text(&mut rt, "chapter-search", "Chapter 2");
    assert!(rt.find("source-chapter-0").is_none());
    assert!(rt.find("source-chapter-1").is_some());
    rt.state.source.chapter_query.clear();
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "source-start");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceReader));
    tap(&mut rt, "source-reader-back");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| s.screen
        == Screen::SourceNovel));
    let key = rt.state.source.novel.as_ref().expect("novel").key.clone();
    let total = rt.state.chapter_total(&key);
    assert!(
        rt.state.profile.source_refs[&key]
            .read_chapters
            .contains(0, total, None),
        "opening a chapter marks it read"
    );
    tap(&mut rt, "source-mark-all-read");
    tap(&mut rt, "source-mark-all-confirm");
    rt.frame(0.0);
    assert_eq!(
        rt.state
            .reading_of(&rt.state.profile.source_refs[&key])
            .unread(),
        0
    );
    assert!(rt.find("source-read-1").is_some());
    assert!(
        rt.find("source-mark-all-read").is_none(),
        "the action disappears when nothing is unread"
    );
}

#[cfg(unix)]
#[test]
fn source_preferences_persist_per_plugin() {
    let dir = TempDir::new("source-prefs");
    let mut rt = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    open_fixture_source(&mut rt);
    tap(&mut rt, "source-popular");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source_prefs("fixture").latest
    }));
    tap(&mut rt, "source-sort");
    assert_eq!(
        rt.state.source_prefs("fixture").sort,
        crate::store::SourceSort::Title
    );
    tap(&mut rt, "source-filter");
    assert_eq!(
        rt.state.source_prefs("fixture").filter,
        crate::store::SourceFilter::InLibrary
    );
    drop(rt);

    let reopened = runtime(State::new(
        Store::at(dir.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    let prefs = reopened.state.source_prefs("fixture");
    assert!(prefs.latest);
    assert_eq!(prefs.sort, crate::store::SourceSort::Title);
    assert_eq!(prefs.filter, crate::store::SourceFilter::InLibrary);
}

#[cfg(unix)]
#[test]
fn source_rollback_restores_the_previous_binary_and_version() {
    use std::os::unix::fs::PermissionsExt;

    let repo = TempDir::new("rollback-repo");
    let manifest = write_plugin_repo(repo.path(), "1.0.0", "Fixture v1");
    let data = TempDir::new("rollback-app");
    let mut rt = runtime(State::new(
        Store::at(data.path()),
        Some("http://127.0.0.1:1".into()),
    ));
    rt.state.apply_catalog(CatalogChange::AddRepository(format!(
        "file://{}",
        manifest.display()
    )));
    rt.state.screen = Screen::Discover;
    rt.set_viewport((1180.0, 1400.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .available()
            .any(|plugin| plugin.id == "fixture")
    }));
    tap(&mut rt, "source-install-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));

    let next = repo.path().join("fixture-1.1.0");
    std::fs::write(
        &next,
        "#!/bin/sh\ninput=$(cat)\nprintf '%s' '{\"ok\":true,\"data\":[]}'\n",
    )
    .expect("write next fixture");
    std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755))
        .expect("make next fixture executable");
    write_manifest(repo.path(), "1.1.0", Some(&next), 1);
    rt.state.request_manifest();
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .view()
            .meta("fixture")
            .is_some_and(|plugin| plugin.version == "1.1.0")
    }));
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-update-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.1.0")
    }));
    let plugin = rt
        .state
        .profile
        .sources
        .installed()
        .iter()
        .find(|p| p.id == "fixture")
        .unwrap();
    assert_eq!(
        plugin
            .previous
            .as_ref()
            .map(|previous| previous.version.as_str()),
        Some("1.0.0")
    );
    assert!(
        plugin
            .history
            .last()
            .is_some_and(|version| version == "1.0.0")
    );
    assert!(rt.find("source-rollback-fixture").is_some());

    tap(&mut rt, "source-rollback-fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.profile
            .sources
            .installed()
            .iter()
            .any(|plugin| plugin.id == "fixture" && plugin.version == "1.0.0")
    }));
    let plugin = rt
        .state
        .profile
        .sources
        .installed()
        .iter()
        .find(|p| p.id == "fixture")
        .unwrap();
    assert!(plugin.previous.is_none());
    assert!(rt.find("source-rollback-fixture").is_none());

    rt.state.open_source_by_id("fixture");
    assert!(pump_until(&mut rt, Duration::from_secs(5), |s| {
        s.source
            .browse
            .first()
            .is_some_and(|novel| novel.name == "Fixture v1")
    }));

    drop(rt);
    let reopened = State::new(Store::at(data.path()), None);
    assert_eq!(reopened.profile.sources.installed()[0].version, "1.0.0");
}

#[test]
fn published_web_sources_and_curated_index_list_every_implemented_source() {
    let manifest = crate::plugins::parse_manifest(include_str!("../web/sources/plugins.min.json"))
        .expect("published web manifest");
    let ids = manifest
        .iter()
        .map(|plugin| plugin.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    for expected in [
        "asurascans",
        "royalroad",
        "scribblehub",
        "novelbin",
        "novelbuddy",
        "novelhall",
        "novelhi",
        "wanderinginn",
        "skythewoodtranslations",
        "tensurafan",
        "asianhobbyist",
    ] {
        assert!(ids.contains(expected), "missing web source {expected}");
    }
    for plugin in &manifest {
        assert_eq!(plugin.wasm_abi, 1, "{} web ABI", plugin.id);
        assert!(
            plugin
                .wasm
                .as_deref()
                .is_some_and(|url| url.starts_with("https://"))
        );
        crate::plugins::validate_hosts(&plugin.hosts).expect("source hosts");
    }

    let index = crate::source_index::SourceIndex::parse(include_str!("../web/sources/index.json"))
        .expect("published curated index");
    let curated = index
        .sources
        .iter()
        .map(|entry| entry.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        curated, ids,
        "the curated index lists the same implemented web sources"
    );
    for entry in &index.sources {
        assert_eq!(entry.targets, ["web"]);
        assert_eq!(entry.status, crate::source_index::IndexStatus::Active);
    }
}

#[test]
fn artifact_hashes_reject_tampered_manifest_downloads() {
    use sha2::{Digest, Sha256};

    let mut meta = crate::plugins::PluginMeta {
        id: "fixture".into(),
        name: "Fixture".into(),
        version: "1.0.0".into(),
        abi: 1,
        sha256: Some(
            Sha256::digest(b"trusted")
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        ),
        ..crate::plugins::PluginMeta::default()
    };
    crate::plugins::verify_artifact(&meta, b"trusted").expect("matching artifact");
    assert!(
        crate::plugins::verify_artifact(&meta, b"tampered")
            .unwrap_err()
            .contains("SHA-256")
    );
    meta.sha256 = Some("not-a-hash".into());
    assert!(
        crate::plugins::verify_artifact(&meta, b"trusted")
            .unwrap_err()
            .contains("invalid SHA-256")
    );
}

#[test]
fn long_reader_fixture_has_three_thousand_paragraphs() {
    let dir = TempDir::new("long-reader-fixture");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);

    let reader = state.source.reader.as_ref().expect("long reader");
    assert_eq!(reader.paragraph_count(), 3_000);
    assert_eq!(state.screen, Screen::SourceReader);
    assert!(
        reader.paragraph(0).len() > 40,
        "the fixture paragraphs are long enough to wrap"
    );
}

#[test]
fn long_chapter_mounts_only_a_viewport_window_and_scrolls_to_the_end() {
    let dir = TempDir::new("long-reader-window");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.0);

    let mounted = mounted_paragraph_rows(&rt);
    assert!(
        (4..80).contains(&mounted),
        "a 3,000-paragraph chapter mounts a viewport window, not the chapter: {mounted}"
    );
    assert!(
        rt.elements().len() < 300,
        "the semantic tree stays bounded to mounted rows: {}",
        rt.elements().len()
    );

    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    for _ in 0..8 {
        rt.wheel(
            scroll[0] + scroll[2] / 2.0,
            scroll[1] + scroll[3] / 2.0,
            -200_000.0,
        );
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    }
    let max = rt.state.scroll.borrow().max;
    assert!(max > 100_000.0, "the fixture is a long chapter: {max}");
    assert!(
        rt.state.scroll.borrow().offset >= max - 1.0,
        "scrolling reaches the chapter end: {} / {max}",
        rt.state.scroll.borrow().offset
    );
    assert!(
        mounted_paragraph_rows(&rt) < 80,
        "the mounted window stays bounded at the end"
    );
}

#[test]
fn mounted_text_can_be_selected_without_unvirtualizing_the_chapter() {
    let dir = TempDir::new("long-reader-selection");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.0);

    let text_key = format!("{key}-text-0");
    rt.update(|_, tx| tx.select_text(text_key.clone(), 0..9));
    rt.frame(0.0);
    let selected = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(text_key.as_str()))
        .and_then(|e| e.selected);
    assert_eq!(selected.as_deref(), Some("Paragraph"));
    assert!(
        mounted_paragraph_rows(&rt) < 80,
        "selecting a mounted paragraph does not mount the whole chapter"
    );
}

#[test]
fn long_chapter_navigation_saves_progress_and_opens_the_next_chapter() {
    let dir = TempDir::new("long-reader-navigation");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = runtime(state);
    let installed = install_fixture_source(&mut rt);
    rt.state.source.plugin = Some(installed);
    rt.invalidate();
    rt.frame(0.0);

    rt.state.reader.set_place(0.5);
    rt.state.source_step_chapter(1);
    assert!(
        pump_until(&mut rt, Duration::from_secs(5), |s| s
            .source
            .reader
            .as_ref()
            .is_some_and(|r| r.chapter_index == 4)),
        "next chapter did not open: {:?}",
        rt.state.source.error
    );
    let progress = rt.state.profile.progress.get(&key).expect("saved progress");
    assert_eq!(
        progress.place().chapter(),
        4,
        "the new chapter becomes the saved place"
    );
    let total = rt.state.chapter_total(&key);
    assert!(
        rt.state.profile.source_refs[&key]
            .read_chapters
            .contains(3, total, None),
        "the chapter left behind is marked read"
    );
}

#[test]
fn reader_body_reuses_its_memo_and_keeps_the_place_across_typography_changes() {
    use crate::screens::READER_BODY_BUILDS;

    let dir = TempDir::new("reader-memo");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = Runtime::new(
        state,
        view,
        (900.0, 420.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.0);

    let before = READER_BODY_BUILDS.with(|builds| builds.replace(0));
    assert!(before >= 1, "the first frame built the reader body");
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        READER_BODY_BUILDS.with(|builds| builds.get()),
        0,
        "an unrelated commit reuses the memoized reader body"
    );

    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -20_000.0,
    );
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let place = rt.state.reader.offset();
    assert!(
        place > 0.05,
        "the fixture scrolled away from the top: {place}"
    );

    rt.state.notice = Some("sync finished".into());
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        READER_BODY_BUILDS.with(|builds| builds.get()),
        0,
        "a notice commit reuses the body"
    );

    rt.state.profile.font_scale = 1.1;
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        READER_BODY_BUILDS.with(|builds| builds.get()),
        1,
        "a font change builds the body once"
    );
    assert!(
        (rt.state.reader.offset() - place).abs() < 0.05,
        "a font change keeps the reading place: {place} -> {}",
        rt.state.reader.offset()
    );
}

#[test]
fn reading_progress_saves_the_visible_paragraph_anchor() {
    let dir = TempDir::new("reader-anchor-save");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 420.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -20_000.0,
    );
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let key = rt.state.source.reader.as_ref().unwrap().key.clone();
    rt.state.save_reading_place();
    let place = rt.state.profile.progress.get(&key).expect("saved place");
    let anchor = place.anchor(3_000).expect("paragraph anchor").paragraph;
    assert!(
        (4..3_000).contains(&anchor),
        "the anchor names a visible paragraph: {anchor}"
    );
    assert_eq!(place.place().chapter(), 3);
    assert!(place.place().offset() > 0.01);
}

#[test]
fn restoring_a_paragraph_anchor_reveals_that_row() {
    let dir = TempDir::new("reader-anchor-restore");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 420.0), 2.0);
    rt.state.profile.progress.insert(
        key.clone(),
        Progress::first(Place::new(3, 0.2, 1), Some(Anchor { paragraph: 500 })),
    );
    rt.state.restore_reader_place(&key, 3);
    rt.invalidate();
    rt.frame(0.0);
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    let row_key = format!("{key}-para-500");
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(row_key.as_str()))
        .unwrap_or_else(|| {
            panic!(
                "paragraph 500 is not mounted; window starts at {}",
                rt.state.reader.visible()
            )
        });
    assert!(
        row.visible[2] > 0.0 && row.visible[3] > 0.0,
        "the restore reveals paragraph 500: {:?}",
        row.visible
    );
}

#[test]
fn restoring_without_an_anchor_falls_back_to_the_fraction() {
    let dir = TempDir::new("reader-anchor-fallback");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 420.0), 2.0);
    rt.state
        .profile
        .progress
        .insert(key.clone(), Progress::first(Place::new(3, 0.5, 1), None));
    rt.state.restore_reader_place(&key, 3);
    rt.invalidate();
    rt.frame(0.0);
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        (rt.state.reader.offset() - 0.5).abs() < 0.05,
        "fractional restore lands within one screen: {}",
        rt.state.reader.offset()
    );
}

#[test]
fn leaving_the_reader_saves_the_place_and_drops_the_chapter() {
    let dir = TempDir::new("reader-exit");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    state.reader.set_place(0.42);
    state.leave_reader();

    assert_eq!(state.screen, Screen::SourceNovel);
    assert!(
        state.source.reader.is_none(),
        "the chapter text is released"
    );
    let place = state.profile.progress.get(&key).expect("saved place");
    assert_eq!(place.place().chapter(), 3);
    assert!((place.place().offset() - 0.42).abs() < 0.01);
}

#[test]
fn wasm_memory_pressure_has_a_soft_limit() {
    assert!(!over_memory_soft_limit(WASM_SOFT_LIMIT_BYTES));
    assert!(over_memory_soft_limit(WASM_SOFT_LIMIT_BYTES + 1));
    let over = WASM_SOFT_LIMIT_BYTES + 1;
    assert!(
        !should_shed_covers(over, 0, Screen::Library),
        "the shelf's visible covers survive pressure"
    );
    assert!(should_shed_covers(over, 0, Screen::SourceReader));
    assert!(
        !should_shed_covers(over, over, Screen::SourceReader),
        "one growth step sheds once"
    );
}

#[test]
fn a_page_hide_save_request_persists_the_reader_place() {
    let dir = TempDir::new("reader-pagehide");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = runtime(state);
    rt.state.reader.set_place(0.31);
    rt.state.reader.request_save();
    rt.frame(1.0 / 60.0);
    let place = rt.state.profile.progress.get(&key).expect("saved place");
    assert!((place.place().offset() - 0.31).abs() < 0.01);
    assert!(!rt.state.reader.save_requested(), "the request is consumed");
}

fn keyed_text(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

fn a11y_node<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node.get("key").and_then(|value| value.as_str()) == Some(key) {
        return Some(node);
    }
    node.get("children")?
        .as_array()?
        .iter()
        .find_map(|child| a11y_node(child, key))
}

fn has_a11y_state(node: &serde_json::Value, state: &str) -> bool {
    node.get("states")
        .and_then(|states| states.as_array())
        .is_some_and(|states| states.iter().any(|value| value == state))
}

#[test]
fn reader_typography_defaults_and_leading_reflow_live() {
    let dir = TempDir::new("reader-typography-live");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    assert_eq!(
        state.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
    assert_eq!(state.profile.font_scale, 1.0);
    let key = state.source.reader.as_ref().unwrap().key.clone();
    let mut rt = runtime(state);
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    assert!(
        rt.find("source-font-down").is_some() && rt.find("source-theme").is_some(),
        "desktop keeps the existing reader quick actions"
    );
    let paragraph = format!("{key}-text-1");
    let standard_height = rt.presented(&paragraph).expect("body paragraph").0[3];
    let title_height = rt
        .presented("reader-chapter-title")
        .expect("chapter title")
        .0[3];

    tap(&mut rt, "source-typography");
    assert!(rt.find("reader-typography-panel").is_some());
    assert_eq!(
        keyed_text(&rt, "reader-typography-size-value").as_deref(),
        Some("100%")
    );
    let tree = rt.accessibility_json();
    let standard = a11y_node(&tree, "reader-typography-leading-standard")
        .expect("standard leading is exposed");
    assert_eq!(standard["role"], "radio-button");
    assert_eq!(standard["name"], "Standard");
    assert!(has_a11y_state(standard, "checked"));
    assert!(has_a11y_state(
        a11y_node(&tree, "reader-typography-leading-relaxed").expect("relaxed leading"),
        "unchecked"
    ));
    assert_eq!(
        a11y_node(&tree, "reader-typography-font-down").expect("smaller text")["name"],
        "Smaller text"
    );
    for key in [
        "reader-typography-typeface-sans",
        "reader-typography-measure-standard",
        "reader-typography-alignment-start",
    ] {
        let node = a11y_node(&tree, key).unwrap_or_else(|| panic!("{key} is exposed"));
        assert!(has_a11y_state(node, "checked"), "{key} is the default");
    }

    tap(&mut rt, "reader-typography-leading-compact");
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let compact_height = rt.presented(&paragraph).expect("body paragraph").0[3];

    tap(&mut rt, "reader-typography-leading-standard");
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let standard_again = rt.presented(&paragraph).expect("body paragraph").0[3];

    tap(&mut rt, "reader-typography-leading-relaxed");
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let relaxed_height = rt.presented(&paragraph).expect("body paragraph").0[3];

    assert!(
        compact_height < standard_again && standard_again < relaxed_height,
        "leading choices grow the body paragraph: {compact_height} < {standard_again} < {relaxed_height}"
    );
    assert!(
        compact_height < standard_height,
        "compact leading is tighter than the default: {compact_height} < {standard_height}"
    );
    assert_eq!(
        rt.presented("reader-chapter-title")
            .expect("chapter title")
            .0[3],
        title_height,
        "the chapter title keeps its display leading"
    );
    assert_eq!(
        rt.state.profile.reader_prefs.line_height,
        crate::reader_prefs::LineHeight::Relaxed
    );
    assert_eq!(
        rt.state.source.reader.as_ref().unwrap().chapter_index,
        3,
        "changing leading keeps the same chapter"
    );
    assert_eq!(
        Store::at(dir.path())
            .load()
            .profile
            .reader_prefs
            .line_height,
        crate::reader_prefs::LineHeight::Relaxed,
        "the choice is written immediately"
    );
}

#[test]
fn reader_typography_survives_restart_and_reset_keeps_reading_state() {
    let dir = TempDir::new("reader-typography-restart");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    let key = source_key("fixture", "/one");
    state
        .profile
        .progress
        .insert(key.clone(), Progress::first(Place::new(3, 0.42, 77), None));
    scene_source_reader(&mut state);
    state.profile.set_theme_mode(ThemeMode::Light);
    if let Some(reference) = state.profile.source_refs.get_mut(&key) {
        reference.in_library = true;
        reference.added_at = 9;
    }
    state.profile.username = Some("wren".into());
    state.profile.token = Some("token".into());
    state.profile.last_sync_at = Some(1234);
    state.profile.last_sync_device = Some("studio".into());

    let mut rt = runtime(state);
    let paragraph = format!("{key}-text-1");
    let before_size = rt.presented(&paragraph).expect("body paragraph").0[3];
    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-typography-font-up");
    let after_size = rt.presented(&paragraph).expect("body paragraph").0[3];
    assert!(
        after_size > before_size,
        "a text-size step reflows the open chapter: {before_size} -> {after_size}"
    );
    tap(&mut rt, "reader-typography-leading-relaxed");
    tap(&mut rt, "reader-typography-typeface-serif");
    tap(&mut rt, "reader-typography-measure-wide");
    tap(&mut rt, "reader-typography-alignment-justify");
    assert!((rt.state.profile.font_scale - 1.05).abs() < 0.001);
    assert_eq!(
        rt.state.profile.reader_prefs.line_height,
        crate::reader_prefs::LineHeight::Relaxed
    );
    assert_eq!(
        rt.state.profile.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Serif
    );
    assert_eq!(
        rt.state.profile.reader_prefs.measure,
        crate::reader_prefs::Measure::Wide
    );
    assert_eq!(
        rt.state.profile.reader_prefs.alignment,
        crate::reader_prefs::Alignment::Justify
    );

    let saved = Store::at(dir.path()).load().profile;
    assert!((saved.font_scale - 1.05).abs() < 0.001);
    assert_eq!(
        saved.reader_prefs.line_height,
        crate::reader_prefs::LineHeight::Relaxed
    );
    assert_eq!(
        saved.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Serif
    );
    assert_eq!(
        saved.reader_prefs.measure,
        crate::reader_prefs::Measure::Wide
    );
    assert_eq!(
        saved.reader_prefs.alignment,
        crate::reader_prefs::Alignment::Justify
    );
    drop(rt);

    let mut restarted = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut restarted);
    let mut rt = runtime(restarted);
    assert!((rt.state.profile.font_scale - 1.05).abs() < 0.001);
    assert_eq!(
        rt.state.profile.reader_prefs.line_height,
        crate::reader_prefs::LineHeight::Relaxed
    );
    assert_eq!(
        rt.state.profile.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Serif
    );
    assert_eq!(
        rt.state.profile.reader_prefs.measure,
        crate::reader_prefs::Measure::Wide
    );
    assert_eq!(
        rt.state.profile.reader_prefs.alignment,
        crate::reader_prefs::Alignment::Justify
    );
    tap(&mut rt, "source-typography");
    assert_eq!(
        keyed_text(&rt, "reader-typography-size-value").as_deref(),
        Some("105%"),
        "the reopened panel shows the persisted text size"
    );
    let tree = rt.accessibility_json();
    assert!(has_a11y_state(
        a11y_node(&tree, "reader-typography-leading-relaxed").expect("relaxed leading"),
        "checked"
    ));
    for key in [
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
    ] {
        assert!(
            has_a11y_state(
                a11y_node(&tree, key).unwrap_or_else(|| panic!("{key} is exposed")),
                "checked"
            ),
            "{key} keeps its persisted value"
        );
    }

    let before_place = rt
        .state
        .profile
        .progress
        .get(&key)
        .expect("reading progress")
        .place();
    let before_theme = rt.state.profile.theme_mode();
    let membership = rt.state.profile.source_refs.get(&key).cloned();
    let before_sync = (
        rt.state.profile.username.clone(),
        rt.state.profile.token.clone(),
        rt.state.profile.last_sync_at,
        rt.state.profile.last_sync_device.clone(),
        rt.state.sync_label(),
    );

    tap(&mut rt, "reader-typography-reset");
    assert_eq!(
        rt.state.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
    assert_eq!(rt.state.profile.font_scale, 1.0);
    assert_eq!(
        rt.state.profile.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Sans
    );
    assert_eq!(
        rt.state.profile.reader_prefs.measure,
        crate::reader_prefs::Measure::Standard
    );
    assert_eq!(
        rt.state.profile.reader_prefs.alignment,
        crate::reader_prefs::Alignment::Start
    );
    assert_eq!(
        keyed_text(&rt, "reader-typography-size-value").as_deref(),
        Some("100%")
    );
    assert_eq!(
        rt.state.profile.progress.get(&key).unwrap().place(),
        before_place
    );
    assert_eq!(rt.state.profile.theme_mode(), before_theme);
    let after_membership = rt.state.profile.source_refs.get(&key).expect("source ref");
    let membership = membership.expect("source ref");
    assert_eq!(after_membership.in_library, membership.in_library);
    assert_eq!(after_membership.added_at, membership.added_at);
    assert_eq!(
        (
            rt.state.profile.username.clone(),
            rt.state.profile.token.clone(),
            rt.state.profile.last_sync_at,
            rt.state.profile.last_sync_device.clone(),
            rt.state.sync_label(),
        ),
        before_sync,
        "reset leaves sync state and credentials alone"
    );
    let saved = Store::at(dir.path()).load().profile;
    assert_eq!(
        saved.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
    assert_eq!(saved.font_scale, 1.0);
}

#[test]
fn reader_typography_change_keeps_the_scrolled_fraction() {
    let dir = TempDir::new("reader-typography-scroll");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -20_000.0,
    );
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        300.0,
    );
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let before = rt.state.reader.offset();
    assert!(
        (0.05..0.95).contains(&before),
        "the fixture is scrolled into the chapter: {before}"
    );
    assert!(
        !rt.state.reader.chrome_hidden(),
        "scrolling up reveals the Aa control before the change"
    );

    tap(&mut rt, "source-typography");
    for key in [
        "reader-typography-leading-relaxed",
        "reader-typography-typeface-serif",
        "reader-typography-measure-wide",
        "reader-typography-alignment-justify",
    ] {
        scroll_control_into_view(&mut rt, "reader-typography-panel", key);
        tap(&mut rt, key);
    }
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let after = rt.state.reader.offset();
    assert!(
        (after - before).abs() < 0.03,
        "typography changes keep the chapter fraction: {before} -> {after}"
    );
    assert!(after > 0.01 && after < 0.99, "the reader is not at an edge");
    assert_eq!(
        rt.state.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs {
            typeface: crate::reader_prefs::Typeface::Serif,
            line_height: crate::reader_prefs::LineHeight::Relaxed,
            measure: crate::reader_prefs::Measure::Wide,
            alignment: crate::reader_prefs::Alignment::Justify,
        }
    );
}

#[test]
fn reader_typography_panel_fits_a_phone_and_exposes_state() {
    let dir = TempDir::new("reader-typography-phone");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((390.0, 844.0), 2.0);
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 120.0);

    assert!(
        rt.find("source-font-down").is_none() && rt.find("source-theme").is_none(),
        "the phone toolbar collapses to Aa"
    );
    let (aa, _) = rt.presented("source-typography").expect("Aa control");
    assert!(aa[0] >= 0.0 && aa[0] + aa[2] <= 390.0, "Aa fits: {aa:?}");

    tap(&mut rt, "source-typography");
    let (panel, _) = rt
        .presented("reader-typography-panel")
        .expect("typography sheet");
    assert!(
        panel[0] >= 0.0 && panel[0] + panel[2] <= 390.0,
        "phone sheet stays inside the viewport: {panel:?}"
    );
    assert!(
        panel[1] >= 0.0 && panel[1] + panel[3] <= 844.0,
        "phone sheet stays inside the viewport: {panel:?}"
    );
    assert_eq!(
        keyed_text(&rt, "reader-typography-size-value").as_deref(),
        Some("100%")
    );
    let tree = rt.accessibility_json();
    let dialog = a11y_node(&tree, "reader-typography-panel").expect("dialog is exposed");
    assert_eq!(dialog["role"], "dialog");
    assert_eq!(dialog["name"], "Typography");
    for key in [
        "reader-typography-typeface-sans",
        "reader-typography-typeface-serif",
        "reader-typography-measure-narrow",
        "reader-typography-measure-standard",
        "reader-typography-measure-wide",
        "reader-typography-alignment-start",
        "reader-typography-alignment-justify",
    ] {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is visible"));
        assert!(
            rect[1] >= panel[1] - 0.5 && rect[1] + rect[3] <= panel[1] + panel[3] + 0.5,
            "{key} fits the phone sheet: {rect:?} in {panel:?}"
        );
    }

    tap(&mut rt, "reader-typography-leading-compact");
    assert_eq!(
        rt.state.profile.reader_prefs.line_height,
        crate::reader_prefs::LineHeight::Compact
    );
    tap(&mut rt, "reader-typography-close");
    assert!(
        rt.find("reader-typography-panel").is_none(),
        "the close control dismisses the sheet"
    );

    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-typography-scrim");
    assert!(
        rt.find("reader-typography-panel").is_none(),
        "tapping outside dismisses the sheet"
    );

    tap(&mut rt, "source-typography");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(
        rt.find("reader-typography-panel").is_none(),
        "Escape dismisses the sheet"
    );
    assert_eq!(
        rt.state.screen,
        Screen::SourceReader,
        "Escape keeps reading"
    );
}

#[test]
fn reader_shows_live_chapter_percentage() {
    let dir = TempDir::new("reader-percent");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(
        keyed_text(&rt, "source-chapter-percent").as_deref(),
        Some("0%"),
        "the chapter starts at zero"
    );

    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -80_000.0,
    );
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        300.0,
    );
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let mid_offset = rt.state.reader.offset();
    let mid = keyed_text(&rt, "source-chapter-percent").expect("mid percentage");
    let mid_value: u32 = mid
        .trim_end_matches('%')
        .parse()
        .expect("numeric percentage");
    assert!(
        (5..95).contains(&mid_value),
        "mid-chapter percentage is bounded: {mid}"
    );
    assert!(
        (mid_value as f32 - mid_offset * 100.0).abs() <= 1.0,
        "percentage follows the saved fraction: {mid} vs {mid_offset}"
    );

    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-typography-leading-relaxed");
    tap(&mut rt, "reader-typography-measure-wide");
    tap(&mut rt, "reader-typography-close");
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let after = keyed_text(&rt, "source-chapter-percent").expect("percentage after reflow");
    let after_value: u32 = after
        .trim_end_matches('%')
        .parse()
        .expect("numeric percentage");
    assert!(
        after_value.abs_diff(mid_value) <= 3,
        "reflow keeps the percentage near the preserved place: {mid} -> {after}"
    );
    assert!(
        (1..100).contains(&after_value),
        "reflow does not jump to an edge: {after}"
    );

    for _ in 0..20 {
        rt.wheel(
            scroll[0] + scroll[2] / 2.0,
            scroll[1] + scroll[3] / 2.0,
            -200_000.0,
        );
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        keyed_text(&rt, "source-chapter-percent").as_deref(),
        Some("100%"),
        "the chapter ends at one hundred"
    );
}

#[test]
fn reader_chapter_percent_fits_phone_and_desktop() {
    let dir = TempDir::new("reader-percent-layout");
    let mut phone_state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut phone_state);
    let mut phone = runtime(phone_state);
    phone.set_viewport((390.0, 844.0), 2.0);
    for _ in 0..8 {
        phone.frame(1.0 / 120.0);
    }
    let (rect, _) = phone
        .presented("source-chapter-percent")
        .expect("phone percentage");
    assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= 390.0);
    drop(phone);

    let mut desktop_state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut desktop_state);
    let mut desktop = runtime(desktop_state);
    desktop.set_viewport((1180.0, 780.0), 2.0);
    desktop.invalidate();
    desktop.frame(0.0);
    let (rect, _) = desktop
        .presented("source-chapter-percent")
        .expect("desktop percentage");
    assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= 1180.0);
}

#[test]
fn reader_focus_mode_hides_chrome_and_preserves_the_place() {
    let dir = TempDir::new("reader-focus");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    state.profile.reader_prefs = crate::reader_prefs::ReaderPrefs {
        typeface: crate::reader_prefs::Typeface::Serif,
        line_height: crate::reader_prefs::LineHeight::Relaxed,
        measure: crate::reader_prefs::Measure::Wide,
        alignment: crate::reader_prefs::Alignment::Justify,
    };
    let mut rt = runtime(state);
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -80_000.0,
    );
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        300.0,
    );
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let before = rt.state.reader.offset();
    assert!(
        (0.05..0.95).contains(&before),
        "scrolled into the chapter: {before}"
    );
    let chapter = keyed_text(&rt, "reader-chapter-title").expect("chapter title");
    let prefs = rt.state.profile.reader_prefs;

    tap(&mut rt, "source-focus");
    assert!(rt.state.focus_mode, "focus mode is on");
    assert!(
        rt.find("source-reader-back").is_none(),
        "top chrome is hidden"
    );
    assert!(
        rt.find("source-progress-track").is_none(),
        "bottom chrome is hidden"
    );
    assert!(
        rt.find("reader-focus-exit").is_some(),
        "exit control remains"
    );
    assert!(
        rt.presented("reader-paragraphs").is_some(),
        "chapter remains visible"
    );
    assert_eq!(
        keyed_text(&rt, "reader-chapter-title").as_deref(),
        Some(chapter.as_str())
    );
    assert_eq!(rt.state.profile.reader_prefs, prefs);
    assert!(
        (rt.state.reader.offset() - before).abs() < 0.03,
        "focus keeps the place: {before} -> {}",
        rt.state.reader.offset()
    );

    tap(&mut rt, "reader-focus-exit");
    assert!(!rt.state.focus_mode, "exit control leaves focus");
    assert!(
        rt.find("source-reader-back").is_some(),
        "top chrome returns"
    );
    assert!(
        rt.find("source-progress-track").is_some(),
        "bottom chrome returns"
    );
    assert!(
        (rt.state.reader.offset() - before).abs() < 0.03,
        "exiting focus keeps the place"
    );
}

#[test]
fn reader_exiting_focus_reveals_the_chrome_after_scroll() {
    let dir = TempDir::new("reader-focus-reveal");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader_long(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((900.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "source-focus");
    assert!(rt.state.focus_mode);
    let (scroll, _) = rt
        .presented("source-reader-scroll-3")
        .expect("reader scroll");
    rt.wheel(
        scroll[0] + scroll[2] / 2.0,
        scroll[1] + scroll[3] / 2.0,
        -4_000.0,
    );
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    tap(&mut rt, "reader-focus-exit");
    assert!(!rt.state.focus_mode);
    let (back, _) = rt
        .presented("source-reader-back")
        .expect("back after focus");
    assert!(
        back[1] >= -0.5,
        "exiting focus reveals the top chrome: {back:?}"
    );
}

#[test]
fn reader_focus_escape_exits_before_leaving_the_reader() {
    let dir = TempDir::new("reader-focus-escape");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, "source-focus");
    assert!(rt.state.focus_mode);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(!rt.state.focus_mode, "Escape leaves focus first");
    assert_eq!(
        rt.state.screen,
        Screen::SourceReader,
        "the reader stays open"
    );
    assert!(rt.find("source-reader-back").is_some());

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.screen,
        Screen::SourceNovel,
        "the next Escape leaves"
    );
    assert!(!rt.state.focus_mode, "leaving the reader ends focus");
}

#[test]
fn reader_focus_control_fits_phone_and_desktop_and_is_transient() {
    let dir = TempDir::new("reader-focus-layout");
    let mut phone_state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut phone_state);
    let mut phone = runtime(phone_state);
    phone.set_viewport((390.0, 844.0), 2.0);
    for _ in 0..8 {
        phone.frame(1.0 / 120.0);
    }
    let (control, _) = phone.presented("source-focus").expect("focus control");
    assert!(control[0] >= 0.0 && control[0] + control[2] <= 390.0);
    let tree = phone.accessibility_json();
    assert_eq!(
        a11y_node(&tree, "source-focus").expect("focus label")["name"],
        "Enter focus mode"
    );
    tap(&mut phone, "source-focus");
    let tree = phone.accessibility_json();
    assert_eq!(
        a11y_node(&tree, "reader-focus-exit").expect("exit label")["name"],
        "Exit focus mode"
    );
    let (exit, _) = phone.presented("reader-focus-exit").expect("exit control");
    assert!(exit[0] >= 0.0 && exit[0] + exit[2] <= 390.0);
    assert!(exit[1] >= 0.0 && exit[1] + exit[3] <= 844.0);
    drop(phone);

    let mut desktop_state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut desktop_state);
    let mut desktop = runtime(desktop_state);
    desktop.set_viewport((1180.0, 780.0), 2.0);
    desktop.invalidate();
    desktop.frame(0.0);
    let (control, _) = desktop.presented("source-focus").expect("focus control");
    assert!(control[0] >= 0.0 && control[0] + control[2] <= 1180.0);
    tap(&mut desktop, "source-focus");
    assert!(desktop.state.focus_mode);
    drop(desktop);

    let mut reopened = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut reopened);
    assert!(!reopened.focus_mode, "focus mode is not persisted");
}

#[test]
fn reader_measure_controls_set_column_geometry() {
    let dir = TempDir::new("reader-typography-measure");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let mut rt = runtime(state);
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let column = |rt: &Runtime<State>| rt.presented("reader-body-column").expect("body column").0;

    let standard = column(&rt);
    assert!(
        (standard[2] - 700.0).abs() < 0.75,
        "standard measure: {standard:?}"
    );
    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-typography-measure-narrow");
    let narrow = column(&rt);
    assert!(
        (narrow[2] - 620.0).abs() < 0.75,
        "narrow measure: {narrow:?}"
    );
    tap(&mut rt, "reader-typography-measure-wide");
    let wide = column(&rt);
    assert!((wide[2] - 760.0).abs() < 0.75, "wide measure: {wide:?}");
    assert!(
        narrow[2] < standard[2] && standard[2] < wide[2],
        "measure grows the column: {narrow:?} < {standard:?} < {wide:?}"
    );
    assert_eq!(
        rt.state.profile.reader_prefs.measure,
        crate::reader_prefs::Measure::Wide
    );
    let tree = rt.accessibility_json();
    assert!(has_a11y_state(
        a11y_node(&tree, "reader-typography-measure-wide").expect("wide measure"),
        "checked"
    ));

    let phone_dir = TempDir::new("reader-typography-measure-phone");
    let mut phone_state = State::new(
        Store::at(phone_dir.path()),
        Some("http://127.0.0.1:1".into()),
    );
    scene_source_reader(&mut phone_state);
    let mut phone = runtime(phone_state);
    phone.set_viewport((390.0, 844.0), 2.0);
    phone.invalidate();
    phone.frame(0.0);
    phone.frame(0.0);
    tap(&mut phone, "source-typography");
    let standard = column(&phone);
    assert!(
        (standard[2] - 350.0).abs() < 0.75,
        "phone standard: {standard:?}"
    );
    assert!(
        standard[0] >= 19.5 && standard[0] + standard[2] <= 370.5,
        "standard measure keeps phone padding: {standard:?}"
    );
    tap(&mut phone, "reader-typography-measure-narrow");
    let narrow = column(&phone);
    assert!((narrow[2] - 326.0).abs() < 0.75, "phone narrow: {narrow:?}");
    assert!(
        narrow[0] >= 31.5 && narrow[0] + narrow[2] <= 358.5,
        "narrow measure keeps phone padding: {narrow:?}"
    );
    tap(&mut phone, "reader-typography-measure-wide");
    let wide = column(&phone);
    assert!((wide[2] - 358.0).abs() < 0.75, "phone wide: {wide:?}");
    assert!(
        wide[0] >= 15.5 && wide[0] + wide[2] <= 374.5,
        "wide measure keeps phone padding: {wide:?}"
    );
    assert!(
        narrow[2] < standard[2] && standard[2] < wide[2],
        "phone measure grows the column: {narrow:?} < {standard:?} < {wide:?}"
    );
}

#[test]
fn reader_serif_changes_body_line_widths() {
    let dir = TempDir::new("reader-typography-typeface");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let key = source_key("fixture", "/one");
    let body = format!("{key}-text-1");
    let mut rt = runtime_recording(state);
    rt.set_viewport((900.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);

    tap(&mut rt, &body);
    let sans = selection_rects(&mut rt);
    let sans_width: f32 = sans.iter().map(|rect| rect[2]).sum();

    tap(&mut rt, "source-typography");
    tap(&mut rt, "reader-typography-typeface-serif");
    tap(&mut rt, "reader-typography-close");
    tap(&mut rt, &body);
    let serif = selection_rects(&mut rt);
    let serif_width: f32 = serif.iter().map(|rect| rect[2]).sum();
    assert!(
        (serif_width - sans_width).abs() > 1.0,
        "the serif face changes the selected body lines: {sans_width} -> {serif_width}"
    );

    assert_eq!(
        rt.state.profile.reader_prefs.typeface,
        crate::reader_prefs::Typeface::Serif
    );
}

/// Justification is checked through the public `Cx::selection_rects` seam: it returns the same
/// per-line glyph boxes the headless PNG smoke inspects, without a production test hook.
#[test]
fn reader_justification_fills_body_lines() {
    let dir = TempDir::new("reader-justification");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    scene_source_reader(&mut state);
    let mut rt = runtime_recording(state);
    rt.set_viewport((900.0, 600.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let key = source_key("fixture", "/one");
    let body = format!("{key}-text-1");
    tap(&mut rt, &body);

    let start = selection_rects(&mut rt);
    assert!(!start.is_empty(), "the chapter text is selectable");
    let start_sum: f32 = start.iter().map(|rect| rect[2]).sum();

    tap(&mut rt, "source-typography");
    scroll_control_into_view(
        &mut rt,
        "reader-typography-panel",
        "reader-typography-alignment-justify",
    );
    tap(&mut rt, "reader-typography-alignment-justify");
    tap(&mut rt, "reader-typography-close");
    let justified = selection_rects(&mut rt);
    assert_eq!(
        justified.len(),
        start.len(),
        "justifying never rewraps the selected text"
    );
    let justified_sum: f32 = justified.iter().map(|rect| rect[2]).sum();
    assert!(
        justified_sum > start_sum + 10.0,
        "justified lines fill the column: {start_sum} -> {justified_sum}"
    );
}

#[test]
fn reader_serif_falls_back_to_sans_when_literata_is_absent() {
    let dir = TempDir::new("reader-typography-fallback");
    let mut state = State::new(Store::at(dir.path()), Some("http://127.0.0.1:1".into()));
    state.profile.reader_prefs.typeface = crate::reader_prefs::Typeface::Serif;
    scene_source_reader(&mut state);
    let key = source_key("fixture", "/one");
    let mut rt = runtime_recording_with_text(
        state,
        rune::text::TextSystem::new(&[], crate::fonts::FAMILIES),
    );
    rt.set_viewport((1180.0, 780.0), 2.0);
    rt.invalidate();
    rt.frame(0.0);
    let paragraph = format!("{key}-text-1");
    assert!(
        rt.presented(&paragraph).is_some(),
        "the body still lays out without the Literata asset"
    );
    tap(&mut rt, &paragraph);
    assert!(
        !selection_rects(&mut rt).is_empty(),
        "the fallback face still selects and renders the chapter text"
    );
}

#[test]
fn legacy_and_malformed_typography_load_safe_values() {
    let dir = TempDir::new("reader-typography-legacy");
    let store = Store::at(dir.path());

    std::fs::write(
        store.path(),
        serde_json::json!({
            "device_id": "legacy",
            "device_name": "Legacy",
            "font_scale": 1.0
        })
        .to_string(),
    )
    .expect("write legacy profile");
    let loaded = store.load();
    assert!(
        loaded.notice.is_none(),
        "a legacy profile loads without a warning: {:?}",
        loaded.notice
    );
    assert_eq!(
        loaded.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
    assert_eq!(loaded.profile.font_scale, 1.0);

    std::fs::write(
        store.path(),
        serde_json::json!({
            "device_id": "malformed",
            "device_name": "Malformed",
            "font_scale": 99.0,
            "reader_prefs": {
                "typeface": "cursive",
                "line_height": "airy",
                "measure": 17,
                "alignment": "sideways"
            }
        })
        .to_string(),
    )
    .expect("write malformed profile");
    let loaded = store.load();
    assert!(
        loaded.notice.is_none(),
        "malformed preferences do not reject the profile: {:?}",
        loaded.notice
    );
    assert_eq!(loaded.profile.font_scale, 1.45, "text size clamps");
    assert_eq!(
        loaded.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default(),
        "each invalid enum value falls back to its default"
    );

    std::fs::write(
        store.path(),
        serde_json::json!({
            "device_id": "wrong-shape",
            "device_name": "Wrong",
            "font_scale": -4.0,
            "reader_prefs": "tall"
        })
        .to_string(),
    )
    .expect("write wrong-shaped profile");
    let loaded = store.load();
    assert_eq!(loaded.profile.font_scale, 0.85, "text size clamps upward");
    assert_eq!(
        loaded.profile.reader_prefs,
        crate::reader_prefs::ReaderPrefs::default()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn bundled_sources_install_from_sibling_directory_once() {
    let dir = TempDir::new("bundled-sources");
    let sources = dir.path().join("sources");
    std::fs::create_dir_all(&sources).expect("sources directory");
    let binary = format!("taishan-source-asurascans{}", std::env::consts::EXE_SUFFIX);
    std::fs::write(sources.join(binary), b"plugin-bytes").expect("bundled plugin");
    let mut profile = crate::store::Profile::default();
    let host = crate::plugins::PluginHost::new(dir.path().join("plugins"));

    let (changed, notice) = crate::plugins::seed_bundled_sources(&mut profile, &host, &sources);
    assert!(changed);
    assert!(notice.is_none());
    assert!(profile.bundled_sources_seeded);

    let installed = profile.sources.installed();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].id, "asurascans");
    assert_eq!(installed[0].name, "Asura Scans");
    assert_eq!(
        std::fs::read(host.plugin_path("asurascans")).expect("installed plugin"),
        b"plugin-bytes"
    );

    let (changed, notice) = crate::plugins::seed_bundled_sources(&mut profile, &host, &sources);
    assert!(!changed);
    assert!(notice.is_none());
    assert_eq!(profile.sources.installed().len(), 1);
}
