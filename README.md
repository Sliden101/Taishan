# Taishan

[![CI](https://github.com/Sliden101/Taishan/actions/workflows/ci.yml/badge.svg)](https://github.com/Sliden101/Taishan/actions/workflows/ci.yml)
[![Release](https://github.com/Sliden101/Taishan/actions/workflows/release.yml/badge.svg)](https://github.com/Sliden101/Taishan/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A self-hosted web-serial reader with accounts, cross-device library and progress sync, and native
Rust source plugins. Built with [Rune](https://github.com/anomalyco/rune).

> **Public beta.** Taishan is version 0.1.0, Rune is pre-release, and the hosted web reader is a
> small beta. Run the self-hosted sync server over TLS before exposing it; Cloudflare terminates
> TLS for the hosted Worker.

## Features

- **Local-first library and reader.** Start with an empty shelf, browse a source, and continue
  where you stopped. Sort and filter the shelf, switch between cover grid and compact list, search
  chapters, and track per-chapter read state. Reader settings cover type size, typeface, leading,
  measure, paragraph alignment, and paper/dark themes, plus a chrome-free focus mode, arrow-key
  scrolling, a live chapter percentage, and touch scrolling that does not select text.
- **Accounts and sync.** `taishan-sync` stores one last-write-wins progress row per story per
  account, plus shelf membership and lightweight story metadata. Signing in elsewhere restores
  chapter, scroll offset, and shelf. Sessions expire after 30 days; signing out revokes the server
  session, and deleting the account removes its synced rows. Chapter lists and plugin binaries stay
  local and are fetched from the source again.
- **Native source plugins.** Each source is a Rust executable speaking one JSON request over
  stdin/stdout. Add a repository, install a source, browse or search it, and read its chapters
  with progress sync. Installed sources keep a version history and one-step rollback.
- **Curated discovery.** Discover can fetch a reviewed source index on demand, cache the last
  successful list for offline browsing, and install an entry through the same one-link install
  path. The deployed web index lists every bundled source as a browser wasm build.
- **Self-hosted.** The app talks only to the sync server and source repositories you choose.
- **Web and Android.** The same Rune UI compiles to WebAssembly for the browser reader, and the
  Android release is a Trusted Web Activity around the hosted reader. No JavaScript runtime and no
  WebView in the desktop app.

## Install

Published releases contain Linux, Windows, macOS, and Android together, and every asset has a
SHA-256 sidecar. See [docs/INSTALL.md](docs/INSTALL.md) for platform requirements, checksum
commands, and Android sideload steps, or download from
[Releases](https://github.com/Sliden101/Taishan/releases).

- **Windows:** portable `taishan-<version>-windows-x86_64.zip` containing `taishan.exe`,
  `taishan-sync.exe`, bundled plugin executables under `sources/`, and docs.
- **Linux:** `taishan-<version>-linux-x86_64.tar.gz`, built on an Ubuntu 22.04/glibc 2.35 baseline.
- **macOS:** `taishan-<version>-macos-aarch64.tar.gz`; unsigned and not notarized.
- **Android:** signed universal APK for Android 8+ with a WebGPU-capable Chrome.

On first run, Taishan installs the bundled plugin executables from `sources/` beside the reader
into the local profile, so the bundled native sources are available out of the box. Additional
sources can be installed from Discover or from a trusted manifest.

Desktop binaries are unsigned. Android is the only signed artifact; its signing key is not in this
repository.

## Quick start

Build from source. Taishan requires Rust 1.99.1 (pinned by `rust-toolchain.toml`), a Vulkan-capable
GPU or software Vulkan driver, and a sibling Rune checkout at `../rune`. `scripts/ci-rune.sh` creates
the checkout from the pinned commit and applies the patches in `patches/`.

```sh
git clone https://github.com/Sliden101/Taishan.git taishan
cd taishan
scripts/ci-rune.sh
cargo build --release -p taishan
```

The reader and helper binaries are written to `target/release/`. On NixOS, use the included
development shell (see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for full prerequisites):

```sh
nix-shell shell.nix --run 'cargo build --release -p taishan'
```

Start the sync server in one terminal and the reader in another:

```sh
cargo run -p taishan --bin taishan-sync
cargo run -p taishan
```

The server listens on `http://127.0.0.1:8787`. Reading is local-first and works without an account;
create one (8+ character password) only when you want to sync your shelf and reading position
between devices. To sync across machines, put `taishan-sync` behind TLS and enter its URL on the
sign-in form. See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for environment variables, the sync
protocol, and headless scene commands.

## Web

The Rune web reader is deployed at <https://taishan.barei.cc>. It uses the Cloudflare Worker for
accounts and sync, plus the authenticated fetch proxy for browser sources. A WebGPU-capable browser
is required.

The Pages deployment sends a Content-Security-Policy with HSTS, nosniff, Referrer-Policy, and
frame-ancestors headers. The boot stylesheet, boot module, and runtime config are same-origin
external files; the shell carries no inline script or style.

Discover → **Browse curated sources** lists all bundled web sources. Individual sources can also be
installed from the web manifest:

```text
https://taishan.barei.cc/sources/plugins.min.json#asurascans
```

Build the web target locally with:

```sh
scripts/ci-rune.sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --dev'
python3 -m http.server 8000 -d target/web
```

The deployed reader is the committed `web-dist/` directory, served by the `taishan-reader`
Cloudflare Pages project. Rebuild it after changing the app:

```sh
scripts/update-web-dist.sh
```

See [`web/README.md`](web/README.md) for runtime configuration and the page shell, and
[docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for Pages, Worker, catalog, Android, and release setup.

## Android

The Android APK is a Trusted Web Activity shell around `https://taishan.barei.cc/`, not a native
Rune Android renderer. It loads the current deployed reader, so web fixes arrive without an APK
update. Full-screen mode depends on Android verifying the site's Digital Asset Links document; if
it is missing or not yet deployed, the app still opens with an address bar. See
[`android/README.md`](android/README.md) and [docs/INSTALL.md](docs/INSTALL.md).

## Self-hosting

The sync server is protocol-compatible in two forms:

- **Rust `taishan-sync`** — the binary built with the reader; stores accounts in a local JSON
  database and speaks the same API.
- **Cloudflare Worker + D1** — a free-plan deployment serving the same API over HTTPS. See
  [`worker/README.md`](worker/README.md) for D1 setup, local development, deployment, and rate
  limiting.

The curated source index is a separate static artifact and Cloudflare Pages project; see
[`catalog/README.md`](catalog/README.md). Deployment details for all three live in
[docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

## Documentation

- [docs/INSTALL.md](docs/INSTALL.md) — platform install, checksums, Android sideloading.
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) — local setup, tests, headless scenes, web build,
  environment variables, sync design, and plugin development.
- [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) — web-dist, Cloudflare Pages/Worker/D1, catalog, Android
  identity, and the release workflow.
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) — web performance acceptance gate and baseline.
- [docs/roadmap.md](docs/roadmap.md) — current status and planned work.
- [CONTRIBUTING.md](CONTRIBUTING.md) — development workflow, coding standards, and pull requests.
- [SECURITY.md](SECURITY.md) — vulnerability reporting and the trust model.
- Component docs: [web/README.md](web/README.md), [worker/README.md](worker/README.md),
  [catalog/README.md](catalog/README.md), [android/README.md](android/README.md),
  [plugin-api/README.md](plugin-api/README.md), [plugin-repo/README.md](plugin-repo/README.md).

## Project layout

- `src/lib.rs` — app state, lifecycle, sync merge, and scene setup
- `src/screens/` — one module per screen, from auth and library to each source view
- `src/ui/` — reusable components: buttons, cards, covers, form labels, feedback, scrolling
- `src/net.rs` — sync protocol and HTTP client
- `src/plugins.rs` — plugin host: manifest fetch, install, process calls
- `src/source_index.rs` — curated index schema, validation, and cache
- `src/catalog.rs` — curated-index generator and publication validator
- `src/main.rs` — `taishan` reader entry point
- `src/server.rs` — `taishan-sync`: accounts, storage, conflict resolution
- `src/store.rs` — local profile, source references, atomic JSON writes
- `src/bin/` — `taishan-sync` and `taishan-catalog` entry points
- `plugin-api/` — JSON protocol and SDK for plugin authors
- `plugins/` — bundled native source plugins
- `plugin-repo/` — local manifest and serving instructions
- `worker/` — Cloudflare Workers + D1 sync server and fetch proxy
- `catalog/` — curated source input and generated Pages artifact
- `web/` — browser shell, runtime config, and deployed wasm source assets
- `web-dist/` — committed production web bundle served by Cloudflare Pages
- `android/` — Trusted Web Activity shell
- `scripts/` — build, packaging, release verification, and web harness scripts
- `docs/` — install, development, deployment, performance, roadmap, and ADRs
- `CODING_STANDARDS.md` — test-seam and assertion rules
- `release.json` — shared release contract (plugins, scenes, Android identity)

## Contributing and security

Contributions are welcome; read [CONTRIBUTING.md](CONTRIBUTING.md) and
[CODING_STANDARDS.md](CODING_STANDARDS.md) before opening a pull request. Report security issues
privately as described in [SECURITY.md](SECURITY.md). Native plugins are arbitrary executables:
install only repositories you trust.

## License

MIT. See [`LICENSE`](LICENSE).
