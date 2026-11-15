# taishan-plugin-api

The SDK and wire protocol for Taishan source plugins.

A plugin is an executable. Taishan writes one JSON request to its stdin and reads one JSON response
from its stdout. There is no shared library, no Rust ABI, and no JavaScript runtime.

## Implement a plugin

```toml
[package]
name = "my-taishan-source"
version = "0.1.0"
edition = "2024"

[dependencies]
taishan-plugin-api = { path = "../taishan/plugin-api" } # or a git/path dependency
serde_json = "1"
```

```rust
use taishan_plugin_api::{ChapterItem, NovelItem, Source, SourceNovel, SourcePage, serve};

struct MySource;

impl Source for MySource {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<NovelItem>, String> {
        // fetch and parse the source site
        Ok(vec![])
    }

    fn search(&self, query: &str, page: u32) -> Result<Vec<NovelItem>, String> {
        Ok(vec![])
    }

    fn novel(&self, path: &str) -> Result<SourceNovel, String> {
        Ok(SourceNovel { name: "…".into(), path: path.into(), ..Default::default() })
    }

    fn chapter(&self, path: &str) -> Result<String, String> {
        // return readable plain text; blank lines separate paragraphs
        Ok("Chapter text".into())
    }

    // Optional: only for sources whose chapter list is paged.
    fn page(&self, _path: &str, _page: &str) -> Result<SourcePage, String> {
        Ok(SourcePage::default())
    }
}

fn main() {
    serve(&MySource);
}
```

Build a release binary and publish it next to a manifest:

```sh
cargo build --release
# linux-x86_64, macos-aarch64, windows-x86_64, ...
```

Plugins may use any crates (`ureq`, `scraper`, `serde`, their own caches). The process boundary
means a panic, hang or bad parse cannot crash Taishan; Taishan reports the plugin's error.

## Wire protocol

Request:

```json
{"action":"popular","page":1,"latest":false}
{"action":"search","query":"cultivation","page":1}
{"action":"novel","path":"/book/123"}
{"action":"page","path":"/book/123","page_id":"2"}
{"action":"chapter","path":"/book/123/chapter/4"}
```

Response:

```json
{"ok":true,"data":[],"error":null}
{"ok":false,"data":null,"error":"site returned 403"}
```

`chapter` returns a **string** (plain text). `novel` returns a `SourceNovel`; `page` returns
`{"chapters": [...]}`; `popular`/`search` return arrays of `NovelItem`.

## Covers

`NovelItem.cover` and `SourceNovel.cover` are absolute HTTPS image URLs, or `null` when the source
has no cover. Normalize whatever the page provides with
`taishan_plugin_api::cover::resolve("<site origin>", raw)`: it resolves relative paths, upgrades
`http://`, and returns `None` for `data:` badges and theme placeholders. Taishan applies the same
check to every plugin answer, so a raw relative path can never become the stored cover.

## Manifest

```json
[
  {
    "id": "mySource",
    "name": "My Source",
    "site": "https://example.com",
    "lang": "English",
    "version": "1.0.0",
    "abi": 1,
    "binaries": {
      "linux-x86_64": "https://example.com/plugins/mySource-linux-x86_64",
      "linux-x64": "https://example.com/plugins/mySource-linux-x86_64",
      "macos-aarch64": "https://example.com/plugins/mySource-macos-aarch64",
      "macos-arm64": "https://example.com/plugins/mySource-macos-aarch64",
      "windows-x86_64": "https://example.com/plugins/mySource-windows-x86_64.exe"
    }
  }
]
```

`binary` can be used instead of `binaries` when one executable is enough. Taishan chooses
`<os>-<arch>` then the short-arch aliases (`x64`, `arm64`). A manifest may be an array or
`{"plugins":[...]}`. `file://` and local paths work for development.
