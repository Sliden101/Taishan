# Taishan web reader

The web reader is the same Rune UI compiled to WebAssembly. It uses the Cloudflare Worker for
accounts, progress sync, and the authenticated source fetch proxy. Native plugins are not
executed in the browser; browser sources are WebAssembly modules running in a Web Worker.

## Build

```sh
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --dev'
python3 -m http.server 8000 -d target/web
```

Release:

```sh
nix-shell --run 'PATH="$HOME/.cargo/bin:$PATH" scripts/web-build-taishan.sh --out target/web-release'
```

The wrapper runs Rune's `web-build.sh`, installs the page shell and fonts, and copies
`web/sources/` beside the app.

## Configuration

`web/config.js` sets `window.TAISHAN_CONFIG` before the wasm app starts:

```js
window.TAISHAN_CONFIG = {
  syncUrl: "https://taishan-sync.chessplayz11.workers.dev",
  indexUrl: "https://taishan-ckw.pages.dev/sources/index.json"
};
```

`syncUrl` is both the sync backend and the fetch-proxy origin. `indexUrl` is the curated index
shown by Discover.

## Deployed source

`web/sources/plugins.min.json` points at the Asura Scans wasm artifact. Install it from the
deployed site with:

```text
https://taishan-ckw.pages.dev/sources/plugins.min.json#asurascans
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

Create the `taishan` Pages project once, then:

```sh
cd target/web-release
../../worker/node_modules/.bin/wrangler pages deploy . --project-name taishan --branch main --commit-dirty=true
```

The Worker must allow the Pages origin in `WEB_ORIGINS`.
