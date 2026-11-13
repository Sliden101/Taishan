//! Exercises the native plugin process boundary and repository install path.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use taishan::plugins::{PluginHost, PluginMeta};
use taishan_plugin_api::Request;

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("taishan-plugin-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_native_plugin_answers_browse_story_and_chapter() {
    let dir = temp_dir("protocol");
    let host = PluginHost::new(dir.join("plugins"));
    let demo = PathBuf::from(env!("CARGO_BIN_EXE_taishan-source-demo"));
    let meta = PluginMeta {
        id: "demo".into(),
        name: "Demo".into(),
        site: "https://example.invalid".into(),
        lang: "English".into(),
        version: "1.0.0".into(),
        abi: 1,
        binary: None,
        binaries: BTreeMap::new(),
    };
    host.install_bytes(&meta, &fs::read(demo).unwrap()).unwrap();

    let popular = host
        .call(
            "demo",
            &Request::Popular {
                page: 1,
                latest: false,
            },
        )
        .unwrap();
    assert_eq!(popular.as_array().unwrap().len(), 3);

    let novel = host
        .call(
            "demo",
            &Request::Novel {
                path: "/lantern".into(),
            },
        )
        .unwrap();
    assert_eq!(novel["name"], "The Lantern Keepers");
    assert_eq!(novel["chapters"].as_array().unwrap().len(), 4);

    let chapter = host
        .call(
            "demo",
            &Request::Chapter {
                path: "/lantern/2".into(),
            },
        )
        .unwrap();
    assert!(chapter.as_str().unwrap().contains("chapter 2"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_manifest_can_install_a_plugin_from_a_file_url() {
    let dir = temp_dir("manifest");
    let host = PluginHost::new(dir.join("plugins"));
    let demo = PathBuf::from(env!("CARGO_BIN_EXE_taishan-source-demo"));
    let manifest = format!(
        r#"[{{"id":"demo","name":"Demo","site":"https://example.invalid","lang":"English","version":"1.0.0","abi":1,"binary":"file://{}"}}]"#,
        demo.display()
    );
    let manifest_path = dir.join("plugins.min.json");
    fs::write(&manifest_path, manifest).unwrap();

    let result = host.fetch_manifests(&[format!("file://{}", manifest_path.display())]);
    assert_eq!(result.plugins.len(), 1);
    assert!(result.errors.is_empty());
    let installed = host.install(&result.plugins[0]).unwrap();
    assert_eq!(installed.id, "demo");
    assert!(host.plugin_path("demo").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_http_repository_installs_and_runs_a_plugin() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let dir = temp_dir("http-repo");
    let demo = fs::read(PathBuf::from(env!("CARGO_BIN_EXE_taishan-source-demo"))).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let manifest = format!(
        r#"[{{"id":"httpdemo","name":"HTTP Demo","site":"https://example.invalid","lang":"English","version":"1.0.0","abi":1,"binary":"http://{addr}/plugin"}}]"#
    );
    let server = std::thread::spawn({
        let manifest = manifest.clone();
        let demo = demo.clone();
        move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let body = if request.starts_with("GET /plugins.min.json") {
                    manifest.as_bytes()
                } else {
                    &demo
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
    assert_eq!(installed.id, "httpdemo");
    let popular = host
        .call(
            "httpdemo",
            &Request::Popular {
                page: 1,
                latest: false,
            },
        )
        .unwrap();
    assert_eq!(popular.as_array().unwrap().len(), 3);
    server.join().unwrap();
    let _ = fs::remove_dir_all(&dir);
}
