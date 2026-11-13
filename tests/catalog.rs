//! Publication pipeline: deterministic output and strict official validation.

use std::fs;
use std::path::{Path, PathBuf};

use taishan::catalog;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "taishan-catalog-test-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_input(dir: &Path, sources: &str) -> PathBuf {
    let path = dir.join("curated.json");
    fs::write(
        &path,
        format!(
            r#"{{"schema":"taishan.sources.v1","updated_at":"2026-11-13T22:00:00Z","sources":[{sources}]}}"#
        ),
    )
    .unwrap();
    path
}

#[test]
fn an_empty_curated_input_generates_a_valid_deterministic_index() {
    let dir = temp_dir("empty");
    let input = write_input(&dir, "");
    let out = dir.join("public");
    let first = catalog::build(&input, &out).unwrap();
    assert_eq!(first.sources, 0);
    let pretty = fs::read_to_string(out.join("sources.json")).unwrap();
    let compact = fs::read_to_string(out.join("sources.min.json")).unwrap();
    assert!(pretty.contains("\"schema\": \"taishan.sources.v1\""));
    assert!(!compact.contains("\n  "), "the served file is compact");
    assert!(out.join("_headers").is_file());
    assert!(!compact.contains("Content-Type"));
    let headers = fs::read_to_string(out.join("_headers")).unwrap();
    assert!(headers.contains("Content-Type: application/json"));
    assert!(headers.contains("Cache-Control: public, max-age=300"));

    let first_pretty = pretty.clone();
    let second = catalog::build(&input, &out).unwrap();
    assert_eq!(second.sources, 0);
    assert_eq!(
        fs::read_to_string(out.join("sources.json")).unwrap(),
        first_pretty
    );

    let checked = catalog::check(&out.join("sources.min.json")).unwrap();
    assert_eq!(checked.sources, 0);
    let smoked = catalog::smoke(&format!(
        "file://{}",
        out.join("sources.min.json").display()
    ))
    .unwrap();
    assert_eq!(smoked.sources, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn official_build_rejects_local_or_plain_http_sources_before_fetching() {
    let dir = temp_dir("reject-link");
    let input = write_input(
        &dir,
        r#"{"id":"fixture","link":"http://example.com/plugins.min.json#fixture"}"#,
    );
    let error = catalog::build(&input, &dir.join("public")).unwrap_err();
    assert!(error.contains("HTTPS"), "{error}");

    let input = write_input(
        &dir,
        r#"{"id":"fixture","link":"https://localhost/plugins.min.json#fixture"}"#,
    );
    let error = catalog::build(&input, &dir.join("public")).unwrap_err();
    assert!(error.contains("local"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}
