# Taishan source plugins

Each directory is a native Rust source plugin and, where the source supports it, a wasm plugin for
the browser build. The shared contract is [`plugin-api`](../plugin-api/README.md).

| Plugin id | Crate | Site | Status |
|---|---|---|---|
| `asurascans` | `taishan-source-asurascans` | asurascans.com | native + wasm, live |
| `royalroad` | `taishan-source-royalroad` | royalroad.com | native + wasm; live test blocked by Cloudflare |
| `scribblehub` | `taishan-source-scribblehub` | scribblehub.com | native + wasm; live test blocked by Cloudflare |
| `novelbin` | `taishan-source-novelbin` | novelbin.xyz | native + wasm, live |
| `novelbuddy` | `taishan-source-novelbuddy` | novelbuddy.me | native + wasm, live |
| `novelhall` | `taishan-source-novelhall` | novelhall.com | native + wasm, live |
| `novelhi` | `taishan-source-novelhi` | novelhi.com | native + wasm, live |
| `wanderinginn` | `taishan-source-wanderinginn` | wanderinginn.com | native + wasm, live |
| `skythewoodtranslations` | `taishan-source-skythewood` | skythewood.blogspot.com | native + wasm, live |
| `tensurafan` | `taishan-source-tensurafan` | tensurafan.github.io | native + wasm, live |
| `asianhobbyist` | `taishan-source-asianhobbyist` | asianhobbyist.com | native + wasm, live |

`lightnovelworld` and `chrysanthemumgarden` are retained as parser references; both sites are
closed and their plugins return a clear shutdown error.

Build one plugin:

```sh
cargo build --release -p taishan-source-novelbin
```

Build the local repository's native binaries and serve it:

```sh
scripts/build-plugin-repo.sh
python3 -m http.server 8788 -d plugin-repo
```

Then install `http://127.0.0.1:8788/plugins.min.json#novelbin` from **Discover sources → Add a
source link**. The local manifest is native-only; web sources need a wasm artifact and a Worker
host allowlist entry.
