//! Exercises the native plugin process boundary and repository install path.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use taishan::plugins::{PluginHost, PluginMeta};
use taishan_plugin_api::Request;

const FIXTURE: &str = r#"#!/bin/sh
input=$(cat)
case "$input" in
  *'"action":"popular"'*) printf '%s' '{"ok":true,"data":[{"name":"Fixture Novel","path":"/n1","cover":null}]}' ;;
  *'"action":"novel"'*) printf '%s' '{"ok":true,"data":{"name":"Fixture Novel","path":"/n1","author":"Fixture Author","chapters":[{"name":"Chapter 1","path":"/c1"},{"name":"Chapter 2","path":"/c2"}],"total_pages":0}}' ;;
  *'"action":"chapter"'*) printf '%s' '{"ok":true,"data":"First paragraph.\n\nSecond paragraph."}' ;;
esac
"#;

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("taishan-plugin-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn meta() -> PluginMeta {
    PluginMeta {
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
    }
}

fn write_fixture(path: &Path) {
    fs::write(path, FIXTURE).unwrap();
}

#[test]
fn a_native_plugin_answers_browse_story_and_chapter() {
    let dir = temp_dir("protocol");
    let host = PluginHost::new(dir.join("plugins"));
    host.install_bytes(&meta(), FIXTURE.as_bytes()).unwrap();

    let popular = host
        .call(
            "fixture",
            &Request::Popular {
                page: 1,
                latest: false,
            },
        )
        .unwrap();
    assert_eq!(popular.as_array().unwrap().len(), 1);
    assert_eq!(popular[0]["name"], "Fixture Novel");

    let novel = host
        .call("fixture", &Request::Novel { path: "/n1".into() })
        .unwrap();
    assert_eq!(novel["name"], "Fixture Novel");
    assert_eq!(novel["chapters"].as_array().unwrap().len(), 2);

    let chapter = host
        .call("fixture", &Request::Chapter { path: "/c1".into() })
        .unwrap();
    assert!(chapter.as_str().unwrap().contains("First paragraph"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_manifest_can_install_a_plugin_from_a_file_url() {
    let dir = temp_dir("manifest");
    let host = PluginHost::new(dir.join("plugins"));
    let binary = dir.join("fixture");
    write_fixture(&binary);
    let manifest = format!(
        r#"[{{"id":"fixture","name":"Fixture","site":"https://example.invalid","lang":"English","version":"1.0.0","abi":1,"binary":"file://{}"}}]"#,
        binary.display()
    );
    let manifest_path = dir.join("plugins.min.json");
    fs::write(&manifest_path, manifest).unwrap();

    let result = host.fetch_manifests(&[format!("file://{}", manifest_path.display())]);
    assert_eq!(result.plugins.len(), 1);
    assert!(result.errors.is_empty());
    let installed = host.install(&result.plugins[0]).unwrap();
    assert_eq!(installed.id, "fixture");
    assert!(host.plugin_path("fixture").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_http_repository_installs_and_runs_a_plugin() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let dir = temp_dir("http-repo");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let manifest = format!(
        r#"[{{"id":"httpfixture","name":"HTTP Fixture","site":"https://example.invalid","lang":"English","version":"1.0.0","abi":1,"binary":"http://{addr}/plugin"}}]"#
    );
    let server = std::thread::spawn({
        let manifest = manifest.clone();
        move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let body = if request.starts_with("GET /plugins.min.json") {
                    manifest.as_bytes()
                } else {
                    FIXTURE.as_bytes()
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        }
    });

    let host = PluginHost::new(dir.join("plugins"));
    let result = host.fetch_manifests(&[format!("http://{addr}/plugins.min.json")]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.plugins.len(), 1);
    let installed = host.install(&result.plugins[0]).unwrap();
    assert_eq!(installed.id, "httpfixture");
    let popular = host
        .call(
            "httpfixture",
            &Request::Popular {
                page: 1,
                latest: false,
            },
        )
        .unwrap();
    assert_eq!(popular.as_array().unwrap().len(), 1);
    server.join().unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn native_install_ignores_web_target_fields() {
    let dir = temp_dir("dual-target");
    let host = PluginHost::new(dir.join("plugins"));
    let binary = dir.join("fixture");
    write_fixture(&binary);
    let manifest = format!(
        r#"[{{"id":"fixture","name":"Fixture","site":"https://example.invalid","lang":"English","version":"1.0.0","abi":1,"binary":"file://{}","wasm_abi":1,"wasm":"https://example.invalid/fixture.wasm","hosts":["example.invalid"]}}]"#,
        binary.display()
    );
    let manifest_path = dir.join("plugins.min.json");
    fs::write(&manifest_path, manifest).unwrap();

    let result = host.fetch_manifests(&[format!("file://{}", manifest_path.display())]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.plugins[0].wasm_abi, 1);
    assert_eq!(
        result.plugins[0].wasm.as_deref(),
        Some("https://example.invalid/fixture.wasm")
    );
    let installed = host.install(&result.plugins[0]).unwrap();
    assert_eq!(installed.target, taishan::plugins::PluginTarget::Native);
    let popular = host
        .call(
            "fixture",
            &Request::Popular {
                page: 1,
                latest: false,
            },
        )
        .unwrap();
    assert_eq!(popular.as_array().unwrap().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}
