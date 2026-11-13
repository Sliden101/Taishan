# Asura Scans source plugin

Native Rust Asura Scans source for Taishan.

- Site: <https://asurascans.com>
- API: `https://api.asurascans.com/api`
- Calls: popular, search, novel, chapter
- Test novel: <https://asurascans.com/novels/a-regressors-tale-of-cultivation>

## Build

```sh
cargo build -p taishan-source-asurascans
```

The executable is `target/debug/taishan-source-asurascans`.

## Test

Unit tests cover path parsing and HTML cleanup:

```sh
cargo test -p taishan-source-asurascans
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-asurascans -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"novels/a-regressors-tale-of-cultivation"}' \
  | target/debug/taishan-source-asurascans

echo '{"action":"chapter","path":"novels/a-regressors-tale-of-cultivation/chapter/1"}' \
  | target/debug/taishan-source-asurascans
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-asurascans plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#asurascans` into **Discover sources → Add a source
link**; Taishan adds the repository and installs the source. The bare
`http://127.0.0.1:8788/plugins.min.json` URL still works under *Advanced: repositories*.

Asura's API sits behind Cloudflare and requires browser-like headers. The plugin sends a desktop
Chrome user agent, `Accept`, `Origin`, and `Referer`; a challenge page still produces a clear HTTP
error.
