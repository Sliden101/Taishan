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

The wrapper runs Rune's `web-build.sh`, installs the page shell (`index.html`, `boot.css`,
`boot.js`, and `config.js`) and fonts, builds the tiny `taishan-kdf` wasm module, precompresses the
app wasm with Brotli, and copies `web/sources/` beside the app. `web/_headers` gives every
content-hashed asset an immutable rule; HTML and `boot.css` revalidate, `boot.js`/`config.js` are
`no-store`, while source manifests use a short TTL with stale-while-revalidate.

## Page shell

`index.html` contains no inline JavaScript or CSS. `boot.css` holds the boot card and progress
styles, and `boot.js` is a module that probes for a WebGPU adapter, streams the wasm download
progress, and imports the content-hashed `app.js`. The build rewrites the `app.js?v=` it imports
to the digest of the current build, so `boot.js` and `config.js` are served with `Cache-Control:
no-store` while hashed app assets stay immutable.

`boot.css` follows `prefers-color-scheme` with a light and dark palette (and matching `theme-color`
metas), supports pinch-zoom, and pads the boot card and page edges with
`env(safe-area-inset-*)`. On failure the page shows a `Reload` button instead of a raw error
string; the unsupported-WebGPU message is a separate, actionable state.

`web/_headers` applies one origin-wide policy: a `Content-Security-Policy` that permits only
same-origin scripts, styles, fonts, and connections (plus `https:` for sync/source proxying,
`blob:` workers, and `data:`/`blob:` images), with `wasm-unsafe-eval` for the wasm module. It also
sets HSTS, `X-Content-Type-Options`, `Referrer-Policy`, and a restrictive `Permissions-Policy`.
No inline script or style is required by the shell.

## Configuration

`web/config.js` is the deployment configuration source. The build copies it beside the page as a
same-origin classic script and `index.html` loads it before the `boot.js` module, so the runtime
config is available without inline JavaScript:

```js
window.TAISHAN_CONFIG = {
  syncUrl: "https://taishan-sync.barei.cc",
  indexUrl: "https://taishan.barei.cc/sources/index.json"
};
```

`syncUrl` is both the sync backend and the fetch-proxy origin. `indexUrl` is the curated index
shown by Discover. Because the file is unhashed, `_headers` serves it with `Cache-Control:
no-store`; change it in `web/config.js` and rebuild to deploy. The build also content-hashes the
wasm and emits an immutable cache rule for the hashed file. It prunes every other
`app_bg.*.wasm` and `.wasm.br` artifact, so the committed bundle contains only the pair the
current `index.html` and `app.js` reference; a page still holding an older cached module should
reload.

## Deployed sources

`web/sources/plugins.min.json` lists every bundled source with its content-hashed wasm artifact
and proxy hosts. The build prunes stale `*.wasm` files in `web/sources/` so only each source's
current content-hashed artifact remains; a page still holding an older cached manifest should
reload to pick up the current artifact.
`web/sources/index.json` is the curated web index Discover reads. Rebuild both, and every wasm
artifact, with:

```sh
python3 scripts/build-web-sources.py
```

The Worker allowlist and source-specific headers are configured in `source-policy.json`, which
`worker/src/source-policy.ts` imports. Adding a new web source requires a matching host entry in
`source-policy.json` and the bundled source list in `scripts/build-web-sources.py`, plus any
required headers.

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
support it. Rune's wasm `Latest` wakes the app when an answer lands, so the reader has no polling
timer; a settled tab schedules no periodic view rebuilds. Sign-in derives its verifier in a
short-lived worker with its own wasm module, keeping the 64 MiB Argon2 workspace out of the
reader's heap. Installed sources keep a warm Worker and reuse its compiled module; their bytes
live in the Cache API and migrate once from the old base64-in-localStorage store.

## Deployment

The `taishan-reader` Cloudflare Pages project is Git-connected to `web-dist/` and deploys on
pushes that change that directory. Manual fallback:

```sh
cd web-dist
../../worker/node_modules/.bin/wrangler pages deploy . --project-name taishan-reader --branch main --commit-dirty=true
```

The Worker must allow the Pages origin in `WEB_ORIGINS`.
