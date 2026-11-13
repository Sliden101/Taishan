# Taishan

A self-hosted web-serial reader with accounts, cross-device progress, and native Rust source
plugins. Built with [Rune](https://github.com/anomalyco/rune). Four serials are bundled, so the
reader works offline out of the box.

![Taishan library](proof/library.png)

> **Early software.** Rune is pre-release. Run the sync server over TLS before exposing it beyond a
> trusted network.

## Features

- **Local-first library and reader.** Continue where you stopped, browse chapters, change type
  size, and switch between paper and dark themes.
- **Accounts and sync.** `taishan-sync` stores one last-write-wins progress row per story per
  account. Signing in elsewhere restores the shelf, chapter, and scroll offset.
- **Self-hosted.** The app talks only to the sync server and source repositories you choose.
- **Native source plugins.** Each source is a Rust executable speaking one JSON request over
  stdin/stdout. Add a repository, install a source, browse or search it, and read its chapters
  with the same progress sync as the bundled serials.
- **No JavaScript runtime and no WebView.**

| Reader | Source discovery |
| --- | --- |
| ![Reader](proof/reader.png) | ![Discover sources](proof/discover.png) |

## Requirements

- Rust 1.99.1 (pinned by `rust-toolchain.toml`)
- Linux: `libxkbcommon` and `libwayland-client` development packages
- NixOS: use the included `shell.nix`
- A Vulkan-capable GPU or a software Vulkan driver

## Build

```sh
git clone <repository-url> taishan
cd taishan
cargo build --release -p taishan
```

The reader and its helper binaries are written to `target/release/`.

On NixOS, build inside the development shell:

```sh
nix-shell shell.nix --run 'cargo build --release -p taishan'
```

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

Create an account in the app (8+ character password) to sync progress. The bundled serials are
readable without an account.

To simulate a second device, use a separate data directory:

```sh
nix-shell shell.nix --run 'TAISHAN_DATA_DIR=/tmp/taishan-phone cargo run -p taishan'
```

Sign in with the same account. The second window restores the same story, chapter, and offset.

## Source plugins

Taishan's plugin ABI is a process boundary, not a shared library: Taishan writes one JSON request
to the plugin's stdin and reads one JSON response from stdout. The SDK and wire format are in
[`plugin-api/README.md`](plugin-api/README.md).

- **Try the demo:** open **Discover sources** and press **Install demo source**. Read a chapter,
  then return to **Library → From your sources**.
- **Asura Scans:** build `cargo build -p taishan-source-asurascans`, copy the binary into
  `plugin-repo/`, add the repository URL, and install **Asura Scans**. It reads live chapters from
  `asurascans.com`.
- **Add a repository:** serve a manifest with [`plugin-repo/`](plugin-repo/) and paste its
  `plugins.min.json` URL into **Discover sources → Repositories**.
- **Write a plugin:** depend on `taishan-plugin-api`, implement `Source`, and call
  `taishan_plugin_api::serve(&MySource)` from `main`. Build one executable per platform; manifest
  keys are `linux-x86_64`, `macos-aarch64`, and `windows-x86_64` (plus `x64` and `arm64` aliases).
- **Trust model:** plugins are arbitrary native code. Install only repositories you trust. The
  process boundary isolates crashes, not malicious code.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `TAISHAN_DATA_DIR` | platform data dir under `dev.taishan.reader` | profile folder |
| `TAISHAN_SYNC_URL` | `http://127.0.0.1:8787` | default sync server on the sign-in form |
| `TAISHAN_DEVICE_NAME` | `$HOSTNAME` or `This device` | device name recorded with progress |
| `TAISHAN_SYNC_ADDR` | `127.0.0.1:8787` | `taishan-sync` listen address |
| `TAISHAN_SYNC_DATA` | `taishan-sync.json` | `taishan-sync` account database |

`taishan-sync` also accepts `--addr` and `--data`. To sync across machines, bind beyond loopback
and enter `http://<host>:8787` on the client. Put it behind TLS before exposing it.

### Cloudflare Workers

`worker/` is a protocol-compatible Cloudflare Workers + D1 implementation for a free deployment.
It serves the same API over HTTPS and uses the same client. See
[`worker/README.md`](worker/README.md) for setup, local development, and deployment.

## Headless

Every screen is a named scene. The binary can render the same tree without a display:

```sh
cargo run -p taishan -- --list-scenes
cargo run -p taishan -- --scene library --snap /tmp/library.png --size 1180x780 --scale 2
cargo run -p taishan -- --scene source-reader --snap /tmp/source-reader.png
cargo run -p taishan -- --tree /tmp/library.json --scene library
```

Drive it with a script:

```sh
cargo run -p taishan -- --script scripts/read.json \
  --snap /tmp/after.png --at mark:end --size 1180x780 --scale 2
```

Tests cover the local reader, account sign-up, two-device sync, native plugin protocol, repository
install, and source-reading UI:

```sh
cargo test
```

On NixOS:

```sh
nix-shell shell.nix --run 'cargo test'
```

The checked-in proof ran the real binaries: one device signed up and advanced a chapter, then a
fresh data directory signed in and rendered `proof/e2e-b.png` at the same place.

## Sync design

The client fetches a per-account salt from `POST /api/salt`, derives an Argon2id verifier
(64 MiB, 3 passes) locally, and sends only that verifier to `POST /api/register` or
`POST /api/login`. Servers store a SHA-256 hash of the verifier, never the password or verifier.
Bearer tokens are random 256-bit values and are also stored only as SHA-256 hashes.

Deriving on the client keeps the Cloudflare Worker inside the free-plan CPU budget while still
using a memory-hard KDF. The verifier is password-equivalent on the wire, so TLS is required.
`POST /api/sync` merges progress rows; the newest `updated_at` wins per story.

## Project layout

- `src/catalog.rs` — bundled serials and chapters
- `src/lib.rs` — state, screens, sync merge, source UI, and views
- `src/net.rs` — sync protocol and HTTP client
- `src/plugins.rs` — plugin host: manifest fetch, install, process calls
- `src/server.rs` — `taishan-sync`: accounts, storage, conflict resolution
- `src/store.rs` — local profile, source references, atomic JSON writes
- `src/bin/taishan-source-demo.rs` — demo native source and plugin test fixture
- `plugin-api/` — JSON protocol and SDK for plugin authors
- `plugins/asurascans/` — native Asura Scans source plugin
- `plugin-repo/` — local manifest and serving instructions
- `worker/` — Cloudflare Workers + D1 sync server
- `src/tests.rs`, `tests/plugins.rs` — headless UI, sync, and plugin tests

## License

MIT. See [`LICENSE`](LICENSE).
