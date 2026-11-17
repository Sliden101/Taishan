# Taishan web reader

The web reader is the same Rune UI compiled to WebAssembly. It uses the Cloudflare Worker for
accounts, shelf and progress sync, and the authenticated source fetch proxy. Native plugins are not
executed in the browser; browser sources are WebAssembly modules running in a Web Worker.

## Build

The web target depends on the sibling `../rune` checkout. Prepare it once, then install the wasm
target, the wasm-bindgen CLI version pinned by `Cargo.lock`, and Binaryen's `wasm-opt`:

```sh
scripts/ci-rune.sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
# wasm-opt comes from the nix-shell, or install Binaryen for your platform.
```

Development build:

```sh
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --dev'
python3 -m http.server 8000 -d target/web
```

Release:

```sh
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --out target/web-release'
```

The production reader is the committed `web-dist/` directory. Cloudflare Pages project
`taishan-reader` serves it at `taishan.barei.cc`; rebuild and commit it after app changes:

```sh
scripts/update-web-dist.sh
```

The wrapper runs Rune's `web-build.sh`, installs the page shell and fonts, and copies
`web/sources/` beside the app.

## Configuration

`web/config.js` is the deployment configuration source. The build inlines it into the page shell,
so loading the reader does not make a parser-blocking config request:

```js
window.TAISHAN_CONFIG = {
  syncUrl: "https://taishan-sync.barei.cc",
  indexUrl: "https://taishan.barei.cc/sources/index.json"
};
```

`syncUrl` is both the sync backend and the fetch-proxy origin. `indexUrl` is the curated index
shown by Discover. The build also content-hashes the wasm and emits an immutable cache rule for
the hashed file; old hashed wasm files remain deployable for pages still holding an older app.js.

## Deployed sources

`web/sources/plugins.min.json` lists every bundled source with its wasm artifact and proxy hosts.
`web/sources/index.json` is the curated web index Discover reads. Rebuild both, and every wasm
artifact, with:

```sh
python3 scripts/build-web-sources.py
```

The Worker allowlist and source-specific headers are configured in `worker/wrangler.jsonc`.
Adding a new web source requires a matching `SOURCE_HOSTS` entry and any required headers.

The official `catalog/` index remains native-first and is currently empty because cross-platform
native binaries are an external prerequisite. The deployed site uses the web-target index in
`web/sources/index.json`; it is not the official catalog artifact.

## Browser requirements

WebGPU is required. The page probes for an adapter and shows an actionable unsupported message
instead of starting Rune into a renderer error. Rune's pinned revision has a WebGL2 fallback
feature, but it does not compile because its static `wgpu::Instance` cache requires `Send + Sync`
and the WebGL backend's instance is not. Browser users without a WebGPU adapter need enabled
hardware acceleration/WebGPU; Chrome and Edge expose diagnostics at `chrome://gpu` and the
experimental flag at `chrome://flags/#enable-unsafe-webgpu`.

JSPI is used for network-backed source calls; current Chromium and other current browsers
support it. The app polls pending browser jobs on a short timer because Rune's wasm `Latest`
currently lands answers without invoking its waker.

## Deployment

The `taishan-reader` Cloudflare Pages project is Git-connected to `web-dist/` and deploys on
pushes that change that directory. Manual fallback:

```sh
cd web-dist
../../worker/node_modules/.bin/wrangler pages deploy . --project-name taishan-reader --branch main --commit-dirty=true
```

The Worker must allow the Pages origin in `WEB_ORIGINS`.
