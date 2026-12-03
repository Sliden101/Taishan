# Taishan

A self-hosted web-serial reader with accounts, cross-device library and progress sync, and native
Rust source plugins. Built with [Rune](https://github.com/anomalyco/rune).

> **Public beta.** Rune is pre-release and the hosted web reader is a small beta. Run the
> self-hosted sync server over TLS before exposing it; Cloudflare terminates TLS for the hosted
> Worker.

## Features

- **Local-first library and reader.** The library starts empty; browse a source, add the stories
  you want, and continue where you stopped. Sort and filter the shelf, switch between cover grid
  and compact list, search chapters, mark chapters read, change type size, typeface, leading,
  measure, and paragraph alignment, and switch between paper and dark themes. Enter a chrome-free
  focus mode from the reader. Arrow keys scroll the chapter; reading chrome slides away as you
  scroll, returns when you scroll up, and is always visible at the start or end of a chapter. The
  footer shows a live chapter percentage.
- **Accounts and sync.** `taishan-sync` stores one last-write-wins progress row per story per
  account, plus shelf membership and lightweight story metadata. Signing in elsewhere restores the
  chapter, scroll offset, and shelf. Sessions expire after 30 days; signing out revokes the server
  session, and deleting the account removes its synced rows. Chapter lists and plugin binaries stay
  local and are fetched from the source again.
- **Self-hosted.** The app talks only to the sync server and source repositories you choose.
- **Native source plugins.** Each source is a Rust executable speaking one JSON request over
  stdin/stdout. Add a repository, install a source, browse or search it, and read its chapters
  with the same progress sync as any other source.
- **Curated discovery.** Discover can fetch a reviewed source index on demand, cache the last
  successful list for offline browsing, and install an entry through the same source-link path.
  The deployed index lists every bundled source as a browser wasm build. The index is discovery
  only: manifests remain the source of truth for versions, binaries, and updates.
- **Source controls and rollback.** Source results persist per-source sort, library filter, and
  popular/latest mode. Installed sources keep a version history and one-step rollback to the
  previous build.
- **No JavaScript runtime and no WebView.**

## Requirements

- Rust 1.99.1 (pinned by `rust-toolchain.toml`)
- A sibling Rune checkout at `../rune`; `scripts/ci-rune.sh` creates it from the pinned commit and
  applies `patches/rune-touch-fling.patch`, `patches/rune-touch-pan-clears-selection.patch`, and
  `patches/rune-touch-selection-on-tap.patch`
- Linux: `libxkbcommon`, `libwayland-client`, and Vulkan loader development packages
- NixOS: use the included `shell.nix`
- A Vulkan-capable GPU or a software Vulkan driver
- Android release builds: JDK 17, Android SDK platform 36, build tools, and the release keystore
  supplied through secrets

## Install a release

Published releases contain Windows, Linux, macOS, and Android together. Every asset has a
SHA-256 sidecar; [docs/INSTALL.md](docs/INSTALL.md) has the platform requirements, checksum
commands, and Android sideload steps.

- **Windows:** portable `taishan-<version>-windows-x86_64.zip`; keep `taishan.exe`,
  `taishan-sync.exe`, and `sources/` together.
- **Linux:** `taishan-<version>-linux-x86_64.tar.gz`, built on an Ubuntu 22.04/glibc 2.35 baseline.
- **macOS:** `taishan-<version>-macos-aarch64.tar.gz`; unsigned and not notarized.
- **Android:** signed universal APK; a Trusted Web Activity around the hosted reader for Android 8+
  with a WebGPU-capable Chrome.

Desktop binaries are unsigned. Android is the only signed artifact; its signing key is not in this
repository.

## Build

```sh
git clone <repository-url> taishan
cd taishan
scripts/ci-rune.sh
cargo build --release -p taishan
```

The reader and its helper binaries are written to `target/release/`.

On NixOS, build inside the development shell:

```sh
nix-shell shell.nix --run 'cargo build --release -p taishan'
```

## Web

The Rune web reader is deployed at:

```text
https://taishan.barei.cc
```

It uses the Cloudflare Worker for accounts and sync, and the authenticated fetch proxy for
browser sources. A WebGPU-capable browser is required.

The Pages deployment sends a Content-Security-Policy with HSTS, nosniff, Referrer-Policy, and
frame-ancestors headers. The boot stylesheet, boot module, and runtime config are same-origin
external files; the shell no longer carries inline script or style.

Discover → **Browse curated sources** lists all bundled web sources. The same manifest also
installs individual sources:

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

That command also rebuilds every bundled wasm source with
`scripts/build-web-sources.py` and regenerates `web/sources/plugins.min.json` and
`web/sources/index.json`.

### Performance baseline

The dev-only web performance harness drives headless Chromium over CDP at 1.5 Mbps, 400 ms RTT,
and 4× CPU throttling. It records the boot payload, first usable frame, warm-repeat wasm behavior,
wasm heap before and after sign-in, DOM mirror and mounted-paragraph counts, idle frames, scroll
frame-time p95/p99, decoded-cover memory, readback calls/bytes, and GPU allocation estimates:

```sh
node scripts/web-perf.mjs
```

It writes `target/web-perf/baseline.json` and `baseline.md`. Pass `--url` to measure a local
build, `--profile` to seed a browser profile (for example, a 20-cover library), or `--out` to
choose another directory. It adds no production telemetry. The committed acceptance gate is
re-baselined to a 30 s primary / 35 s fallback cold boot; the last historical run measured 26.6 s
desktop and 26.1 s phone. `scripts/check-web-dist.sh` verifies that the committed `web-dist/`
references every asset the gate expects.

The web build precompresses the app wasm with Brotli and keeps a plain fallback, versions plugin
wasm by content hash, and declares a wasm memory ceiling. Sign-in derives its Argon2id verifier in
a short-lived worker, and installed browser sources keep a warm Worker and binary bytes in the
Cache API instead of decoding base64 from localStorage.

See [`web/README.md`](web/README.md) for runtime configuration and deployment.

### Deploy from GitHub

`.github/workflows/ci.yml` runs formatting, clippy, the wasm check, Rust tests, a dev web build,
the committed `web-dist` integrity check, and the Worker typecheck/tests on every push and pull
request. The native release workflow runs the Rust tests before packaging, verifies every artifact, and
publishes the complete platform set with SHA-256 checksums.

The reader is deployed by the Git-connected Cloudflare Pages project `taishan-reader`. It serves
the committed `web-dist/` directory at `taishan.barei.cc`; run `scripts/update-web-dist.sh` before
committing app changes. The project only builds `web-dist/` and has preview deployments disabled.

### Release contract

`release.json` is the shared release contract: bundled source plugins, native scene names, and the
Android package, launch host, scope, SDK levels, and Digital Asset Links path. A release is one tag
`v<package version>`; the version comes only from `Cargo.toml` and is shown by
`taishan --version`, `taishan-sync --version`, and in Settings.

The release workflow runs tests, builds the native archives and signed APK, verifies the exact
artifacts with `scripts/release-verify.py`, and only then publishes one GitHub release. A manual
workflow dispatch builds and verifies without publishing. The verifier checks the asset set and
checksums, archive contents and executable modes, the Linux reader's version/scene smoke, and the
APK manifest, signing certificate, zip alignment, and Digital Asset Links identity.

Android signing is a maintainer prerequisite. Create the release keystore, back it up, and add the
keystore bytes, store password, key alias, and key password as `TAISHAN_ANDROID_KEYSTORE_BASE64`,
`TAISHAN_ANDROID_KEYSTORE_PASSWORD`, `TAISHAN_ANDROID_KEY_ALIAS`, and
`TAISHAN_ANDROID_KEY_PASSWORD` repository secrets. Then record its public fingerprint and deploy the
Digital Asset Links document before tagging:

```sh
TAISHAN_ANDROID_KEYSTORE_PASSWORD=... \
  scripts/android-identity.sh /path/to/release.keystore --alias taishan
scripts/update-web-dist.sh
```

The Android APK is a Trusted Web Activity shell, not a native Rune Android renderer. If the deployed
asset-links document does not yet match the APK certificate, Android may show the address bar; the
app still opens. Losing the keystore means installed APKs cannot be updated under the same identity.

The sync Worker and curated source index are separate Cloudflare projects:

```sh
cd worker && pnpm db:migrate:remote && pnpm deploy
cd worker && pnpm catalog:deploy
```

The custom domains are one-time Cloudflare configuration, not part of the build:
`taishan.barei.cc` is a Pages custom domain on project `taishan-reader`, and
`taishan-sync.barei.cc` is a Workers custom domain on `taishan-sync`. The source index remains on
its Pages project at `https://taishan-sources.pages.dev/sources.min.json`.

## Run

Start the sync server in one terminal:

```sh
cargo run -p taishan --bin taishan-sync
```

It listens on `http://127.0.0.1:8787`. Start the reader in another:

```sh
cargo run -p taishan
```

On NixOS, prefix both commands with the shell:

```sh
nix-shell shell.nix --run 'cargo run -p taishan --bin taishan-sync'
nix-shell shell.nix --run 'cargo run -p taishan'
```

Reading is local-first and works without an account. Create one (8+ character password) only when
you want to sync your shelf and reading position between devices.

To simulate a second device, use a separate data directory:

```sh
nix-shell shell.nix --run 'TAISHAN_DATA_DIR=/tmp/taishan-phone cargo run -p taishan'
```

Sign in with the same account. The second window restores the same story, chapter, and offset.

## Source plugins

Taishan's plugin ABI is a process boundary, not a shared library: Taishan writes one JSON request
to the plugin's stdin and reads one JSON response from stdout. The SDK and wire format are in
[`plugin-api/README.md`](plugin-api/README.md).

- **Curated sources:** **Discover sources → Curated sources → Browse curated sources** fetches
  the configured index only when pressed. Install a listed entry to add its repository and
  install the source. The last successful index is cached locally; a failed refresh keeps it
  visible with a stale/error notice.
- **One-link install:** paste `https://host/plugins.min.json#source-id` (or
  `https://host/plugins.min.json?source=source-id`) into **Discover sources → Add a source link**.
  Taishan adds the repository and installs the named source in one step. Reusing the link updates
  an installed source when the manifest has a newer version.
- **Asura Scans:** build `cargo build -p taishan-source-asurascans`, copy the binary into
  `plugin-repo/`, serve it, and paste
  `http://127.0.0.1:8788/plugins.min.json#asurascans` into **Add a source link**. It reads live
  chapters from `asurascans.com`.
- **Add a repository:** the advanced path is to serve a manifest with [`plugin-repo/`](plugin-repo/)
  and paste its `plugins.min.json` URL into **Discover sources → Advanced: repositories**.
- **Update sources:** refresh the catalog from **Discover sources**. Installed sources show an
  update when the repository has a newer version. Updating replaces only the source executable and
  keeps the plugin ID, library membership, cached chapters, and reading progress.
- **Write a plugin:** depend on `taishan-plugin-api`, implement `Source`, and call
  `taishan_plugin_api::serve(&MySource)` from `main`. Build one executable per platform; manifest
  keys are `linux-x86_64`, `macos-aarch64`, and `windows-x86_64` (plus `x64` and `arm64` aliases).
- **Trust model:** plugins are arbitrary native code. Install only repositories you trust. The
  process boundary isolates crashes, not malicious code.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `TAISHAN_DATA_DIR` | platform data dir under `dev.taishan.reader` | profile folder |
| `TAISHAN_SYNC_URL` | `https://taishan-sync.barei.cc` | default sync server on the sign-in form |
| `TAISHAN_DEVICE_NAME` | `$HOSTNAME` or `This device` | device name recorded with progress |
| `TAISHAN_SYNC_ADDR` | `127.0.0.1:8787` | `taishan-sync` listen address |
| `TAISHAN_SYNC_DATA` | `taishan-sync.json` | `taishan-sync` account database |
| `TAISHAN_SYNC_ORIGINS` | unset | comma-separated browser origins allowed to call the self-hosted server; unset means same-origin only |
| `TAISHAN_INDEX_URL` | `https://taishan-sources.pages.dev/sources.min.json` | curated source index override |

`taishan-sync` also accepts `--addr` and `--data`. To sync across machines, bind beyond loopback
and enter `http://<host>:8787` on the client. Put it behind TLS before exposing it.

### Cloudflare Workers

`worker/` is a protocol-compatible Cloudflare Workers + D1 implementation for a free deployment.
It serves the same API over HTTPS and uses the same client. See
[`worker/README.md`](worker/README.md) for setup, local development, and deployment.

The curated index is a separate Cloudflare Pages project. See
[`catalog/README.md`](catalog/README.md) for generation, validation, the production smoke check,
and Wrangler deployment.

## Headless

Every screen is a named scene. The binary can render the same tree without a display:

```sh
cargo run -p taishan -- --list-scenes
cargo run -p taishan -- --scene library --snap /tmp/library.png --size 1180x780 --scale 2
cargo run -p taishan -- --scene discover --snap /tmp/discover.png
cargo run -p taishan -- --tree /tmp/library.json --scene library
```

Tests cover account sign-up, two-device shelf and progress sync, native plugin protocol, repository install,
curated-index discovery, and the source-reading UI:

```sh
cargo test
```

On NixOS:

```sh
nix-shell shell.nix --run 'cargo test'
```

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

## Project layout

- `CODING_STANDARDS.md` — test-seam and assertion rules
- `src/lib.rs` — app state, lifecycle, sync merge, and scene setup
- `src/screens/` — one module per screen, from auth and library to each source view
- `src/ui/` — reusable components: buttons, cards, covers, form labels, feedback, and scrolling
- one library language at every width: search, cover shelf, source cards, and readers
- below 760 pt: the sidebar collapses to bottom tabs and content uses phone gutters
- `src/net.rs` — sync protocol and HTTP client
- `src/plugins.rs` — plugin host: manifest fetch, install, process calls
- `src/source_index.rs` — curated index schema, validation, and cache
- `src/catalog.rs` — curated-index generator and publication validator
- `src/server.rs` — `taishan-sync`: accounts, storage, conflict resolution
- `src/store.rs` — local profile, source references, atomic JSON writes
- `plugin-api/` — JSON protocol and SDK for plugin authors
- `plugins/asurascans/` — native Asura Scans source plugin
- `plugin-repo/` — local manifest and serving instructions
- `worker/` — Cloudflare Workers + D1 sync server and fetch proxy
- `worker/src/proxy.ts` — shared authenticated fetch/cover proxy
- `docs/adr/0002-immediate-mode-layers.md` — view, action, and effect boundaries
- `catalog/` — curated source input and generated Pages artifact
- `web/` — browser shell, runtime config, and deployed wasm source assets
- `scripts/check-web-dist.sh` — committed bundle integrity gate
- `plugins/fixture/` — browser fixture source used by the web harness
- `src/tests.rs`, `tests/plugins.rs` — headless UI, sync, and plugin tests

## License

MIT. See [`LICENSE`](LICENSE).
