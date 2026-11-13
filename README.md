# Taishan

A web-serial reader with accounts and cross-device progress, built with Rune. Four original
serials are bundled, so it reads offline out of the box.

![library](proof/library.png)

The reader, and the same account on a second device (headless, 1×) picking up the laptop's place:

![reader](proof/reader.png)
![account](proof/account.png)
![second device](proof/e2e-b.png)

Source plugins are native Rust executables discovered through a JSON manifest:

![discover](proof/discover.png)
![source](proof/source.png)
![source reader](proof/source-reader.png)
![from your sources](proof/source-library.png)

## What it does

- **Library, story pages, and a calm reader.** Continue where you stopped, browse chapters, change
  text size and switch between paper and dark.
- **Local first.** Progress, preferences and the session live in one JSON file. Reading works with
  no network and no account.
- **Accounts and sync.** `taishan-sync` keeps one last-write-wins progress row per story per account.
  Signing in on a second device merges both shelves, and the library's *Continue reading* card
  points at the newest place. Within a chapter, the scroll offset is synced too and restored on
  open.
- **No third-party services.** The app talks only to the sync server and source repositories you
  point it at.
- **Native source plugins.** Each source is a Rust executable that speaks one JSON request over
  stdin/stdout. Add a repository, install a source, browse/search it, and read its chapters with
  the same progress sync as the bundled serials. No JavaScript runtime and no WebView.

## Install

Requires Rust 1.99.1 (2024 edition) and the platform libraries Rune needs. On Linux:
`libxkbcommon` and `libwayland-client` development packages. On NixOS the included
`shell.nix` supplies them.

```sh
git clone <this-repository> taishan
cd taishan
cargo build --release -p taishan
```

The app and its two helper binaries are in `target/release/`.

## Run it

From the repository root:

```sh
cargo build -p taishan                         # also builds the demo source plugin
cargo run -p taishan --bin taishan-sync        # terminal 1: http://127.0.0.1:8787
cargo run -p taishan                           # terminal 2: the reader
```

On NixOS, the Linux link libraries are not in the default linker path. Use the provided
development shell, which also sets the runtime library path:

```sh
nix-shell shell.nix --run 'cargo run -p taishan --bin taishan-sync'
nix-shell shell.nix --run 'cargo run -p taishan'
```

Create an account in the app (8+ character password), read a chapter, then run a second copy with
its own data folder:

```sh
TAISHAN_DATA_DIR=/tmp/taishan-phone cargo run -p taishan
```

Sign in with the same account: the second window's library shows the same story at the same
chapter and offset, and the sync chip in the header reads `Synced just now`.

### Source plugins

Taishan's plugin ABI is a process, not a shared library: Taishan writes one JSON request to the
plugin's stdin and reads one JSON response from stdout. The SDK and wire format are in
[`plugin-api/README.md`](plugin-api/README.md); the demo plugin is
[`src/bin/taishan-source-demo.rs`](src/bin/taishan-source-demo.rs).

- **Try it:** `cargo build -p taishan`, open **Discover sources**, and press **Install demo source**.
  Browse the source, open a story, read a chapter, then go back to Library: the story appears under
  **From your sources** and its progress syncs like any other novel.
- **Add a repository:** serve a manifest (see [`plugin-repo/`](plugin-repo/)) and paste its
  `plugins.min.json` URL into **Discover sources → Repositories**.
- **Write a plugin:** depend on `taishan-plugin-api`, implement `Source`, and call
  `taishan_plugin_api::serve(&MySource)` from `main`. Build one executable per platform; the manifest
  maps `linux-x86_64`, `macos-aarch64`, `windows-x86_64`, and short aliases (`x64`, `arm64`) to
  download URLs.
- **Trust model:** plugins are arbitrary native code. Install only repositories you trust; the
  process boundary isolates crashes, not malicious code.

Manifest shape:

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
      "macos-aarch64": "https://example.com/plugins/mySource-macos-aarch64",
      "windows-x86_64": "https://example.com/plugins/mySource-windows-x86_64.exe"
    }
  }
]
```

`binary` is accepted instead of `binaries` when one executable is enough. `file://` and plain
paths work for local development. The manifest may be an array or `{"plugins":[...]}`.

### Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `TAISHAN_DATA_DIR` | platform data dir under `dev.taishan.reader` | profile folder |
| `TAISHAN_SYNC_URL` | `http://127.0.0.1:8787` | default server shown on the sign-in form |
| `TAISHAN_DEVICE_NAME` | `$HOSTNAME` or `This device` | name recorded with this device's progress |
| `TAISHAN_SYNC_ADDR` | `127.0.0.1:8787` | `taishan-sync` listen address |
| `TAISHAN_SYNC_DATA` | `taishan-sync.json` | `taishan-sync` account database |

The server also takes `--addr` and `--data`. For a second device, listen beyond loopback
(`taishan-sync --addr 0.0.0.0:8787`) and enter `http://<this-machine>:8787` on the sign-in form; put
it behind TLS before exposing it beyond a trusted network.

## Headless

Every screen is a named scene, and the binary renders the same scene tree headlessly:

```sh
cargo run -p taishan -- --list-scenes
cargo run -p taishan -- --scene library --snap proof/library.png --size 1180x780 --scale 2
cargo run -p taishan -- --scene reader  --snap proof/reader.png
cargo run -p taishan -- --scene discover --snap proof/discover.png
cargo run -p taishan -- --scene source-reader --snap proof/source-reader.png
cargo run -p taishan -- --tree proof/library.json --scene library
```

The interaction script opens the reader, changes type size and theme, and advances a chapter:

```sh
cargo run -p taishan -- --script scripts/read.json \
  --snap proof/after.png --at mark:end --size 1180x780 --scale 2
```

`cargo test` runs the real sign-up, sync and second-device flows against an in-process
`taishan-sync` over TCP, plus the offline reader, native plugin protocol, repository install and
source-reading paths.

The checked-in proof ran the two binaries for real: `taishan-sync` on port 8799, a headless laptop
that signed up, opened *The Lantern Keepers* and advanced a chapter, then a fresh `TAISHAN_DATA_DIR`
that signed in as the same account and rendered `proof/e2e-b.png` showing *Chapter 2 · 25%*.

## How sync works

`POST /api/register` and `POST /api/login` take a username, password, device name and the local
progress rows. They return a bearer token and the merged rows. `POST /api/sync` (Bearer auth)
merges more rows and returns the account's full set. A row is:

```json
{"novel_id":"lantern","chapter":2,"offset":0.51,"updated_at":1762871000123,"device":"laptop"}
```

The newest `updated_at` wins per story. `updated_at` is Unix milliseconds from the device that
read; keep device clocks reasonably in sync. Tokens are stored server-side only as BLAKE3 hashes,
and passwords are salted and stretched with a 4,000-round BLAKE3 chain (demo-grade: put the server
behind TLS and use a memory-hard KDF for a public deployment).

## Layout

- `src/catalog.rs` — the four bundled serials and their chapters.
- `src/lib.rs` — state, screens, the sync merge, source UI and the whole view.
- `src/net.rs` — sync protocol types and a small blocking HTTP client.
- `src/plugins.rs` — native plugin host: manifest fetch, install, process calls.
- `plugin-api/` — `taishan-plugin-api`, the JSON protocol and SDK for plugin authors.
- `src/bin/taishan-source-demo.rs` — the demo native source, also the plugin test fixture.
- `plugin-repo/` — a minimal local manifest + serving instructions.
- `src/server.rs` — `taishan-sync`, including account storage and conflict resolution.
- `src/store.rs` — local profile, source references, atomic JSON writes.
- `src/tests.rs`, `tests/plugins.rs` — headless UI, sync and native plugin tests.

## License

MIT. See [`LICENSE`](LICENSE).
