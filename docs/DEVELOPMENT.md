# Development guide

This guide covers local setup, builds, tests, headless rendering, the web development loop, the
sync protocol, and plugin development. For deployment, see [DEPLOYMENT.md](DEPLOYMENT.md); for
release installation, see [INSTALL.md](INSTALL.md).

## Prerequisites

- Rust 1.99.1, pinned by `rust-toolchain.toml`.
- A sibling Rune checkout at `../rune`. Taishan depends on it by path:
  `rune = { path = "../rune/crates/rune" }`.
- Linux development libraries: `libxkbcommon`, `libwayland-client`, and the Vulkan loader, plus a
  Vulkan-capable GPU or a software Vulkan driver (for example Mesa lavapipe).
- NixOS: enter `shell.nix`, which provides the system libraries plus Binaryen, Brotli, Python
  fonttools, and the library path for the shell.

### Preparing Rune

Taishan pins Rune to upstream commit `3cbc9eb53c7aedac2800fa4e6ee9fa1df78b8f0b` and applies the
patches in `patches/`:

- `rune-touch-fling.patch`
- `rune-touch-pan-clears-selection.patch`
- `rune-touch-selection-on-tap.patch`
- `rune-web-image-resize.patch`

Run the same script CI uses:

```sh
scripts/ci-rune.sh
```

The script clones `https://github.com/anomalyco/rune.git` to `../rune` when missing, checks out the
pinned commit, and applies each patch. Set `RUNE_DIR` to place the checkout elsewhere. A cached
checkout that already carries a patch is accepted; a conflicting checkout fails.

## Native build and tests

```sh
cargo build --release -p taishan
cargo run -p taishan --bin taishan-sync
cargo run -p taishan
```

`target/release/` receives `taishan`, `taishan-sync`, and `taishan-catalog`. Bundled plugins are
separate workspace packages built by `scripts/build-plugin-repo.sh` or `scripts/package-native.sh`
(or per-crate `cargo build`). The reader takes `--version`; `taishan-sync` accepts `--addr` and
`--data`.

On NixOS, prefix commands with the shell (or build inside it):

```sh
nix-shell shell.nix --run 'cargo build --release -p taishan'
nix-shell shell.nix --run 'cargo test --workspace'
```

### Checks matching CI

```sh
cargo fmt --all -- --check
cargo clippy -p taishan --all-targets --no-deps -- -D warnings
rustup target add wasm32-unknown-unknown
cargo check --workspace --lib --target wasm32-unknown-unknown
cargo test --workspace
node --test scripts/web-perf.test.mjs scripts/kdf.test.mjs
python3 -m unittest scripts/test_release_verify.py -v
scripts/check-web-dist.sh
```

Clippy runs with `--no-deps` so Rune and other path dependencies compile without being linted; the
app crate is held to `-D warnings`. Plugin crates are covered by `cargo test`.

The Rust tests cover account sign-up, two-device shelf and progress sync, the native plugin
protocol, repository install, curated-index discovery, and the source-reading UI. Worker tests run
separately in `worker/`:

```sh
cd worker
pnpm install
pnpm typecheck
pnpm test
```

Local Worker tests use `workerd`; on NixOS they need `nix-ld` or a patched `workerd` binary.

## Headless scenes

Every screen is a named scene. The native binary can render the same element tree without a
display, which is useful for visual checks and scripting:

```sh
cargo run -p taishan -- --list-scenes
cargo run -p taishan -- --scene library --snap /tmp/library.png --size 1180x780 --scale 2
cargo run -p taishan -- --scene discover --snap /tmp/discover.png
cargo run -p taishan -- --tree /tmp/library.json --scene library
```

`release.json` lists the release's `native_scenes`; packaging smoke checks run the reader with
`--list-scenes`. Headless renders use a throwaway profile unless `TAISHAN_DATA_DIR` is set. The
web bundle does not include demo scenes.

## Environment variables

| Variable | Default | Meaning |
| --- | --- | --- |
| `TAISHAN_DATA_DIR` | platform data dir under `dev.taishan.reader` | profile folder |
| `TAISHAN_SYNC_URL` | `https://taishan-sync.barei.cc` | default sync server on the sign-in form |
| `TAISHAN_DEVICE_NAME` | `$HOSTNAME` or `This device` | device name recorded with progress |
| `TAISHAN_SYNC_ADDR` | `127.0.0.1:8787` | `taishan-sync` listen address |
| `TAISHAN_SYNC_DATA` | `taishan-sync.json` | `taishan-sync` account database |
| `TAISHAN_SYNC_ORIGINS` | unset | comma-separated browser origins allowed to call the server; unset means same-origin only |
| `TAISHAN_INDEX_URL` | `https://taishan-sources.pages.dev/sources.min.json` | curated source index override |
| `RUNE_DIR` | `../rune` | sibling Rune checkout used by `scripts/ci-rune.sh` |

To simulate a second device, start the reader with a separate profile directory:

```sh
TAISHAN_DATA_DIR=/tmp/taishan-phone cargo run -p taishan
```

Sign in with the same account; the second window restores the same story, chapter, and offset.

## Web development

The web reader is the same Rune UI compiled to WebAssembly. It uses the Worker for accounts, sync,
and the authenticated fetch proxy; browser sources are wasm modules in a Web Worker.

Additional prerequisites:

- `wasm32-unknown-unknown` target
- `wasm-bindgen-cli` version `0.2.130` (pinned by `Cargo.lock`)
- Binaryen's `wasm-opt` for optimized builds (provided by `shell.nix`)
- Brotli for precompressed wasm (provided by `shell.nix`)
- Python fonttools for font subsetting (provided by `shell.nix`)

```sh
scripts/ci-rune.sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --dev'
python3 -m http.server 8000 -d target/web
```

`scripts/web-build-taishan.sh` wraps Rune's `web-build.sh`, installs `index.html`, `boot.css`,
`boot.js`, and `config.js`, builds the `taishan-kdf` wasm module, precompresses the app wasm with
Brotli, subsets fonts, and copies `web/sources/`. Pass `--out <dir>` for another output directory;
omit `--dev` for an optimized build requiring `wasm-opt`. Page shell, caching, CSP, and runtime
configuration are documented in [`web/README.md`](../web/README.md).

The production bundle is the committed `web-dist/` directory. After app changes rebuild it with
`scripts/update-web-dist.sh`, which also rebuilds every bundled web source and regenerates
`web/sources/plugins.min.json` and `web/sources/index.json`. `scripts/check-web-dist.sh` verifies
that the committed bundle contains every required asset, the Cloudflare security headers, and any
Android asset-links document.

### Performance harness

The dev-only harness drives headless Chromium over CDP at 1.5 Mbps, 400 ms RTT, and 4× CPU
throttling. It records boot payload, first usable frame, warm-repeat wasm behavior, wasm heap before
and after sign-in, DOM mirror and mounted-paragraph counts, idle frames, scroll frame-time
p95/p99, decoded-cover memory, readback calls/bytes, and GPU allocation estimates:

```sh
node scripts/web-perf.mjs
```

It writes `target/web-perf/baseline.json` and `baseline.md`. Pass `--url` to measure a local build,
`--profile` to seed a browser profile, or `--out` to choose another directory. It adds no
production telemetry. The acceptance gate and last baseline are in
[PERFORMANCE.md](PERFORMANCE.md).

## Sync design

The client fetches a per-account salt from `POST /api/salt`, derives an Argon2id verifier
(64 MiB, 3 passes) locally, and sends only that verifier to `POST /api/register` or
`POST /api/login`. Servers store a SHA-256 hash of the verifier, never the password or verifier.
Bearer tokens are random 256-bit values and are also stored only as SHA-256 hashes. Sessions
expire 30 days after issue. `POST /api/logout` revokes the presented session and
`DELETE /api/account` removes the account with its sessions and synced rows. The Worker's fetch
proxy uses the same session check, so revocation and expiry apply there too.

Deriving on the client keeps the Cloudflare Worker inside the free-plan CPU budget while still
using a memory-hard KDF. The verifier is password-equivalent on the wire, so TLS is required.
`POST /api/sync` merges progress rows and shelf rows. Progress uses one last-write-wins row per
story. Shelf rows carry two clocks: `updated_at` for title, cover, and chapter count, and
`library_updated_at` for add/remove. That keeps an older removal from rolling back newer metadata,
and vice versa. Removed stories stay as tombstones so a stale device cannot resurrect them.
Chapter lists are not uploaded; a device refreshes them from the source when it opens a story.

The Rust server in `src/server.rs` and the Worker in `worker/` implement the same wire protocol.
Accounts are not migrated between them. The Worker adds D1 storage, the fetch/cover proxy, and
edge rate-limit guidance; see [`worker/README.md`](../worker/README.md).

## Source plugin development

The plugin ABI is a process boundary, not a shared library: Taishan writes one JSON request to the
plugin's stdin and reads one JSON response from stdout. There is no Rust ABI and no JavaScript
runtime. The SDK and wire format are in [`plugin-api/README.md`](../plugin-api/README.md).

Write a plugin:

```rust
use taishan_plugin_api::{Source, serve};

struct MySource;

impl Source for MySource {
    fn popular(&self, page: u32, latest: bool) -> Result<Vec<taishan_plugin_api::NovelItem>, String> { todo!() }
    fn search(&self, query: &str, page: u32) -> Result<Vec<taishan_plugin_api::NovelItem>, String> { todo!() }
    fn novel(&self, path: &str) -> Result<taishan_plugin_api::SourceNovel, String> { todo!() }
    fn chapter(&self, path: &str) -> Result<String, String> { todo!() }
}

fn main() {
    serve(&MySource);
}
```

Depend on `taishan-plugin-api`, build a release executable per platform, and publish a manifest
listing binaries for `linux-x86_64`, `macos-aarch64`, and `windows-x86_64` (short-arch aliases
`x64` and `arm64` are accepted). Local development can use `file://` paths or a local HTTP server:

```sh
# Build all bundled native plugins for the local repository.
scripts/build-plugin-repo.sh
python3 -m http.server 8788 -d plugin-repo
```

Then paste `http://127.0.0.1:8788/plugins.min.json#asurascans` (or another id) into **Discover
sources → Add a source link**. The same link shape works for any manifest; reusing it updates an
installed source when the manifest has a newer version. Install only repositories you trust:
plugins are arbitrary native code, and the process boundary isolates crashes, not malicious code.

Bundled plugins live under `plugins/`; `release.json` lists the plugins included in native
releases and web source builds. Native release archives carry those executables in `sources/`;
on first run the reader installs them from beside the binary using the metadata in
`plugin-repo/plugins.min.json`. Browser sources compile the same plugin crates to wasm and require a
host allowlist entry in `source-policy.json` (imported by the Worker via
`worker/src/source-policy.ts`) and the bundled source list in `scripts/build-web-sources.py`; see
[`web/README.md`](../web/README.md) and [`catalog/README.md`](../catalog/README.md).

## Architecture and boundaries

Taishan uses Rune's immediate-mode loop: one mutable `State`, a `view(&State)` that rebuilds the
element tree, handlers queued between frames, and `Latest<T>` for off-thread work. Domain rules
(reading, shelf, source catalog, source session, reader, covers, store) own their state and
invariants; screens render and emit actions rather than persisting or mutating domain state. See:

- [ADR-0001: Deepening reading, source, and cover state](adr/0001-deepening-stateful-modules.md)
- [ADR-0002: Immediate-mode view, actions, and one effect bus](adr/0002-immediate-mode-layers.md)
- [CODING_STANDARDS.md](../CODING_STANDARDS.md) — test seams and assertion rules

`GLOSSARY.md` defines repository terminology, and `release.json` is the shared release contract for
bundled plugins, native scene names, and Android identity. For deployment and packaging, see
[DEPLOYMENT.md](DEPLOYMENT.md).
