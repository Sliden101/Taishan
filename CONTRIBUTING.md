# Contributing to Taishan

Thanks for helping improve Taishan. This guide covers local setup, checks, and pull request
expectations. For full development details, see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Setup

Taishan needs:

- Rust 1.99.1, pinned by `rust-toolchain.toml`
- A sibling Rune checkout at `../rune`, prepared by `scripts/ci-rune.sh`
- Linux: `libxkbcommon`, `libwayland-client`, and Vulkan loader development packages, plus a
  Vulkan-capable GPU or software Vulkan driver
- NixOS: the included `shell.nix`

```sh
git clone https://github.com/Sliden101/Taishan.git taishan
cd taishan
scripts/ci-rune.sh
```

On NixOS, run commands inside the development shell:

```sh
nix-shell shell.nix --run 'cargo build -p taishan'
```

## Build and test

```sh
cargo build --release -p taishan
cargo test --workspace
cargo fmt --all -- --check
cargo clippy -p taishan --all-targets --no-deps -- -D warnings
rustup target add wasm32-unknown-unknown
cargo check --workspace --lib --target wasm32-unknown-unknown
```

The wasm check catches browser-only compilation breakage. CI also runs the script tests and checks
the committed `web-dist` bundle:

```sh
node --test scripts/web-perf.test.mjs scripts/kdf.test.mjs
python3 -m unittest scripts/test_release_verify.py -v
scripts/check-web-dist.sh
```

For web builds, the Worker, and Android, follow the component READMEs linked from the
[README](README.md#documentation).

## Coding standards

Read [CODING_STANDARDS.md](CODING_STANDARDS.md). Tests should exercise behavior at the seam a
production caller uses, assert outcomes rather than internals, and avoid test-only production
hooks. Follow the architecture boundaries recorded in
[docs/adr/0001-deepening-stateful-modules.md](docs/adr/0001-deepening-stateful-modules.md) and
[docs/adr/0002-immediate-mode-layers.md](docs/adr/0002-immediate-mode-layers.md).

## Contributing a plugin

Plugins are standalone Rust executables speaking one JSON request over stdin/stdout. The SDK,
wire protocol, manifest format, and cover rules are in
[plugin-api/README.md](plugin-api/README.md).

1. Depend on `taishan-plugin-api` and implement `Source`.
2. Call `taishan_plugin_api::serve(&MySource)` from `main`.
3. Build release executables for each platform you support and publish them alongside a
   `plugins.min.json` manifest. See [plugin-api/README.md](plugin-api/README.md) for the wire format
   and manifest shape, and [plugin-repo/README.md](plugin-repo/README.md) for the local testing flow.
4. Browser sources are wasm builds; adding one requires a matching host allowlist entry in
   `source-policy.json` and the bundled source list in `scripts/build-web-sources.py`. See
   [web/README.md](web/README.md).

The curated discovery index is reviewed separately. See [catalog/README.md](catalog/README.md)
before proposing an entry.

Plugins run as arbitrary native code on the user's machine. Do not include telemetry, hidden
downloads, or destructive behavior; Taishan's process boundary contains crashes, not malicious code.

## Pull requests

- Keep changes focused and explain the behavior change and how you verified it.
- Add or update tests when behavior changes. Existing tests should keep passing.
- Run formatting, clippy, workspace tests, and the wasm check relevant to your change.
- If you change the web app, rebuild the committed `web-dist/` with `scripts/update-web-dist.sh`
  and keep the bundle and its security headers in the same change.
- Update user-facing documentation when commands, configuration, or behavior change.
- Do not commit secrets, keystores, `taishan-sync.json`, build output, or personal profiles.
- Releases use tags `v<version>` matching the version in `Cargo.toml`; do not bump versions or
  publish releases in ordinary pull requests unless coordinated.

By contributing, you agree that your contributions are licensed under the MIT license in
[LICENSE](LICENSE).

## Reporting issues

Open an issue at <https://github.com/Sliden101/Taishan/issues> and include:

- What you expected and what happened
- Steps to reproduce, or the scene/source and platform involved
- Taishan version (`taishan --version` or Settings) and operating system
- Relevant logs or screenshots, with account details and tokens removed

For security vulnerabilities, do not open a public issue. Follow [SECURITY.md](SECURITY.md).
