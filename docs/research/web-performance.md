# Taishan web startup cost and memory use

**Status:** research, not an implementation plan  
**Snapshot:** `/home/sliden/Documents/11423878.fxsnapshot` — Firefox DevTools heap core dump (gzip, 552,228 B → 2,811,214 B), captured 2026-11-16T18:09:04Z from `https://taishan.barei.cc/`  
**Deployed build:** `taishan.barei.cc` (measured 2026-11-16), `app.js?v=201eef0b9901`, `web-dist/app_bg.wasm` sha256 `7c531c63…39489a` (byte-identical to the served file)  
**Taishan source:** `taishan@f644a66`  
**Research date:** 2026-11-17

## Summary

- The reader cannot draw a frame until **4,990,394 B of brotli** arrive, and **99.3 % of that is
  `app_bg.wasm`** (11,096,907 B raw → 4,953,899 B br). At 400 kbps that is ~100 s; at 1.5 Mbps,
  ~27 s. The page's own boot card is the only thing on screen until then.
- The wasm request starts only after four serial hops: HTML → blocking `config.js` → inline module →
  `requestAdapter()` → `app.js` → its three snippet imports → wasm. No `preload`/`modulepreload`
  or preconnect exists to shorten that.
- Caching is inverted relative to need: `app.js` and the fonts get `max-age=14400`, while
  `app_bg.wasm` gets `max-age=0, must-revalidate` under an **unversioned URL**, so every visit pays
  a revalidation round trip before the cached 11 MB module may be used.
- After the first frame, three full Inter faces (429,418 B br, 888,696 B raw) are fetched **one
  after another**, competing with covers and source traffic on the same slow link.
- Cover images are fetched at **full resolution** through a Worker that neither resizes nor uses
  the Cache API: a real Asura Scans cover is 1060×1484, 378,898 B. Rune decodes it at native size
  (6.29 MB RGBA) and keeps a full mip chain (8.39 MB) in the wasm heap, up to 192 covers by count.
- In the snapshot the heap totals **52,897,329 B**, of which **48,889,928 B (92.4 %) is the wasm
  linear-memory `ArrayBuffer`**. The module's declared initial memory is 85 pages (5,570,560 B);
  it had grown to 746 pages (48,889,856 B) — **+43.3 MB, grow-only**.
- The JS side is small and not the problem: ~4.0 MB total, of which 1.02 MB is function objects
  (only 2,673 of 16,245 belong to app scripts), 0.37 MB strings, 0.54 MB DOM. The DOM/a11y mirror
  is **111 nodes**; one canvas, one input, one textarea.
- GPU memory is invisible to the snapshot but bounded by code constants: 4 MiB per 2048² R8 glyph
  atlas page (2 steady, 8 max), 4 MiB per 1024² RGBA image-atlas page, plus the swapchain.
- Sign-in runs Argon2id at **64 MiB × 3 iterations on the app's thread** (`net.rs`), which on a grow-
  only wasm heap leaves the tab permanently larger by tens of MB and freezes frames while it runs.
- Each source plugin is a ~1.0 MB wasm stored **base64 in `localStorage`** (1.37× size), decoded and
  re-posted on every call, with a fresh `Worker` and a fresh instantiate per request.

## Method

- **Snapshot.** The file is a gzipped Firefox core dump: a varint-length-prefixed protobuf stream
  whose first message is `Metadata` and whose remainder are `Node` messages
  (`devtools/shared/heapsnapshot/CoreDump.proto`). Parsed with a local reader: 44,123 nodes,
  141,274 edges, 6,540 deduplicated UTF-16 strings, 901 UTF-8 strings; string refs are 0-based.
  Sizes are summed from `Node.size`, and retained sizes come from a dominator tree over the edge
  graph. The metadata timestamp is `1794852544202208` µs = 2026-11-16T18:09:04.202Z.
- **HTTP.** `curl` with `Accept-Encoding: identity`, `gzip`, `br` against the deployed origin; headers
  captured with `-D-`. Repeat-visit behavior verified with `If-None-Match`.
- **Code.** `taishan/src`, `taishan/web-dist`, `taishan/worker/src`, the Rune checkout under
  `/home/sliden/Documents/Code/rune-test/rune` (`crates/rune/src/...`), and the build scripts under
  `taishan/scripts`.
- **Assumption:** the snapshot is the content process of the deployed build. Provenance supports it:
  `web-dist/app_bg.wasm` (built 2026-11-16 10:50Z) is byte-identical to the served file, and the
  snapshot is from 18:09Z the same day. `web-dist/app.js` hashes to the `?v=` in `index.html`.

## 1. What downloads before the first usable frame

Measured from `https://taishan.barei.cc/`, `Accept-Encoding: br`:

| # | Request | Raw | Brotli | Cache-Control | Note |
|---|---|---|---|---|---|
| 1 | `/` | 2,606 | 1,079 | `max-age=0, must-revalidate` (no ETag) | boot card only |
| 2 | `/config.js` | 189 | 141 | `max-age=14400` | **parser-blocking**, `<script src>` in `<head>` |
| 3 | `/app.js?v=201eef0b9901` | 131,823 | 20,181 | `max-age=14400` | 571 wasm imports |
| 4-6 | `snippets/…/bridge.js` | 34,649 | 10,886 | `max-age=14400` | imported by `app.js` |
|  | `snippets/…/platform.js` | 9,592 | 3,297 | `max-age=14400` | |
|  | `snippets/…/health.js` | 1,976 | 911 | `max-age=14400` | |
| 7 | `/app_bg.wasm` | 11,096,907 | **4,953,899** (gzip 5,078,591) | `max-age=0, must-revalidate` | `application/wasm`, W/"9dd8e4d5…" |
| | **Before first frame** | **11,277,742** | **4,990,394** | | wasm = 99.3 % |
| 8-10 | `Inter-Regular/Medium/SemiBold.ttf` | 888,696 | 429,418 | `max-age=14400` | **after** first frame, one at a time |
| | **First session, steady** | | **5,419,812** | | |

On-demand traffic, not in the boot path:

| Asset | Raw | Brotli | Evidence |
|---|---|---|---|
| `sources/index.json` (Discover) | 5,541 | 891 | `src/lib.rs:609` `request_source_index` |
| one source plugin, `sources/asurascans.wasm` | 1,070,448 | 319,283 | `web-dist/sources/*.wasm` (11 files, 11,850,944 B total) |
| one cover through the proxy (Asura) | 378,898 | — (already webp) | measured, 1060×1484 |

Download time for the boot bytes alone (excluding RTT and compile):

| Link | 4.76 MiB boot | + fonts |
|---|---|---|
| 400 kbps | 99.8 s | 108.4 s |
| 1.5 Mbps | 26.6 s | 28.9 s |
| 5 Mbps | 8.0 s | 8.7 s |
| 10 Mbps | 4.0 s | 4.3 s |

Compile is not the bottleneck at these speeds: `WebAssembly.compile` of the deployed 11 MB module
takes **54 ms** on a desktop i9-12900H (Node 22 / V8). The page uses
`WebAssembly.instantiateStreaming` (`web-dist/app.js:2667`), so compile overlaps download — the
cost is bytes, not JIT.

### Serial waterfall

`web-dist/index.html` allows no overlap with the network:

1. The document must arrive (1 RTT).
2. `<script src="./config.js">` is parser-blocking and not deferred (1 RTT).
3. The inline module then runs; `await navigator.gpu.requestAdapter()` must resolve before anything
   else happens in the page.
4. `import('./app.js?v=…')` (1 RTT, 20 KB br).
5. `app.js` imports three snippets in parallel (1 RTT).
6. `init()` fetches `app_bg.wasm` (`web-dist/app.js:2741`), 1 RTT + 4.95 MB.

At 400 ms RTT the wasm request begins ~1.6 s after the HTML, plus adapter time; the 4.95 MB body
then dominates. There is no `<link rel="preload">`, `modulepreload`, or `preconnect` (the sync origin
`taishan-sync.barei.cc` is a different host and is first contacted only when a cover or sync call is
made).

### HTTP caching reality

- `app_bg.wasm`: `cache-control: public, max-age=0, must-revalidate`, ETag W/"9dd8e4d5…",
  `cf-cache-status: DYNAMIC` on the request made. A conditional request returns **304 in 0.13 s**, so
  repeat visits transfer 0 bytes but still block wasm use on a round trip. The URL is
  `new URL('app_bg.wasm', import.meta.url)` with no version — only `app.js` is cache-busted by
  `scripts/web-build-taishan.sh` (the `?v=` digest in `index.html`).
- `app.js`, `config.js`, snippets, fonts: `max-age=14400` (`cf-cache-status: MISS`/`REVALIDATED`),
  so a 4-hour window, then revalidation.
- `sources/*.wasm`: `max-age=0`, `cf-cache-status: DYNAMIC` — no long-lived HTTP cache; the app
  stores the bytes in `localStorage` instead (`src/web_plugins.rs` `store_bytes`).
- Covers: `cache-control: public, max-age=86400`, `vary: Origin`,
  `access-control-allow-origin: <page origin>` (needed for `getImageData`). The Worker has no
  `caches.` usage (`worker/src`), so the 24 h only helps the browser: each miss re-fetches upstream
  (TTFB 0.40 s warm, 1.38 s cold in two samples).
- `index.html` has no ETag, so it is re-downloaded in full (1 KB) each visit.

## 2. What holds memory

Snapshot totals, by `Node.size`, with the wasm buffer isolated:

| Category | Bytes | Share |
|---|---|---|
| wasm linear memory (`ArrayBuffer`) | 48,889,928 | 92.4 % |
| JS functions (`Function`) | 1,016,480 | 1.9 % |
| engine metadata (`PropMap`, `Scope`, `BaseScript`, `GetterSetter`, `Shape`, `BaseShape`) | 1,661,016 | 3.1 % |
| DOM (111 nodes, incl. 2 `Document`) | 542,192 | 1.0 % |
| strings (`JSString`) | 369,208 | 0.7 % |
| `SavedFrame` (648 frames) | 65,408 | 0.1 % |
| everything else | 353,097 | 0.7 % |
| **total** | **52,897,329** | |

Dominators confirm the attribution: the module environment object retains 49,623,984 B (it dominates
the memory buffer through `cachedUint8ArrayMemory0` / `cachedDataViewMemory0`), the first `Window`
retains 941,368 B and its `Document` 478,928 B. Reverse edges from the `ArrayBuffer` name
`WebAssembly.Memory` (`**UNKNOWN SLOT 0**`) and the two cached views — this is unambiguously the wasm
heap, not an app buffer.

### Wasm heap growth

- Binary memory section: 1 memory, flags 0 (**no maximum**), minimum **85 pages = 5,570,560 B**.
- Snapshot: 746 pages = 48,889,856 B (the node adds 72 B of object overhead: 48,889,928).
- Growth: **+43,319,296 B (41.3 MiB, 8.8×)**. Browsers do not shrink a linear memory, so this is the
  tab's floor for its lifetime.

> **Hypothesis (not directly observable):** the snapshot cannot show what is inside the wasm heap, so
> the 43.3 MB is attributed by code constants, not by measurement:
> - glyph atlas pages are `vec![0; 2048*2048]` each (`crates/rune/src/text/atlas.rs:144,297`), i.e.
>   4,194,304 B of wasm memory per page, with `MAX_STEADY_PAGES = 2` and `MAX_OVERFLOW_PAGES = 8`
>   (`atlas.rs:48-50`) → 8 MiB steady, 32 MiB worst case, plus a 16 MiB colour-glyph budget
>   (`atlas.rs:52`);
> - image-atlas pages are 1024² RGBA8 (`crates/rune/src/image/pixels.rs:9`) = 4,194,304 B each, in
>   wasm memory and again on the GPU;
> - each decoded cover keeps its **full-resolution mip chain** (`ImageCache` stores
>   `mips: Option<Arc<Decoded>>`, `image/pixels.rs:129`), up to `prune(192)` covers
>   (`src/covers.rs:178`). A 1060×1484 cover is 6,292,160 B of RGBA plus mips ≈ 8,389,547 B;
> - allocation is through the wasm allocator, which does not return pages to the browser.

A 746-page heap with a small library is consistent with a handful of large covers plus two atlas
pages plus fragmentation; it is not consistent with the bounded text caches alone
(`glyph_cache` `MAX_ENTRIES`, `mask_cache::BUDGET = 1 MiB`, `color_icon::BUDGET = 4 MiB`).

### What the snapshot rules out

- **DOM/a11y mirror**: 111 DOM nodes total — 2 `#document` and 109 `nsIContent`. The content
  nodes carry 53 `#text`, 18 `BUTTON`, 5 `DIV`, 1 `CANVAS`, 1 `INPUT`, 1 `TEXTAREA` and 3 `SCRIPT`
  atoms. 542 KB. The mirror
  (`syncA11y` in `web-dist/snippets/…/bridge.js:501`) is not a memory problem at this scale.
- **App closure churn**: 16,245 `Function` objects sounds alarming, but 13,536 have no owning script
  and sit under `js::GetterSetter` `gettersetter_getter` (5,874) / `gettersetter_setter` (3,546) or
  `Window.protoAndIfaceCache[i]` — browser interface plumbing. Only ~2,673 belong to app scripts
  (`app.js` 1,373, document 1,022, `bridge.js` 208, `platform.js` 57, `health.js` 13).
- **Leaked images in JS**: `ImageBitmap` 0, `OffscreenCanvas` 0 — no decode was in flight; the RGBA
  had already been copied into the wasm heap (or no covers were loaded).
- **Worker wasm**: 1 `WebAssembly.Memory`, 4 `WebAssembly.Instance`, 2 `Window` globals and no
  `WorkerGlobalScope` in this heap. A plugin worker, if one existed, is not represented here, so the
  snapshot says nothing about worker memory; it only confirms the app's own single memory.

### GPU memory (not in the snapshot)

The snapshot only sees JS wrappers: 5 `GPUTexture`, 6 `GPUBuffer`, 1 `GPUTextureView`. Actual VRAM
comes from the code:

- glyph atlas: `R8Unorm`, 2048×2048, `mip_level_count: 1` (`crates/rune/src/render/fill.rs:50,199-209`)
  → 4 MiB per page; 2 steady = 8 MiB, 8 overflow pages = 32 MiB;
- image atlas: 1024×1024 RGBA8 per page → 4 MiB of texture each (plus the same bytes again on the CPU
  side in `page.data`);
- surface: sized by the canvas, not the 1180×780 design size (`AppSpec::new(..., (1180.0, 780.0))`,
  `src/lib.rs:2317`); at that size one RGBA8 image is 3.5 MiB, so a two-image swapchain is ~7 MiB.

## 3. Why a low-speed connection feels worse than the byte count suggests

1. **One 4.95 MB gate, no progressive UI.** Nothing in the app exists until the wasm arrives,
   compiles and `start_web()` presents; the HTML boot card is static and shows no progress. The link
   speed maps directly to time-to-first-frame (table above).
2. **Four serial round trips before the big body even starts.** `config.js` is parser-blocking (189
   bytes for a whole RTT), and `requestAdapter()` is awaited before the module import. On a
   400 ms-RTT link that is ~1.6 s of pure latency ahead of a 100 s download; on a 100 ms-RTT link it
   is still ~0.4 s of avoidable delay.
3. **Unversioned, non-cacheable wasm.** `max-age=0` + no filename hash means the browser may not use
   its cached 11 MB module until a revalidation returns. A flaky link turns a 0-byte visit into a
   stall or a full re-download.
4. **Fonts fetched late but serially.** `crates/rune/src/platform/web/full_faces.rs` awaits each URL
   in a `for` loop before installing the faces: 3 × (RTT + body) right after the first frame, exactly
   when the library starts pulling covers on the same link.
5. **Covers are full-size downloads.** `src/web_config.rs::cover_proxy_url` passes only
   `source` and `url` — no width. The proxy streams the original (378,898 B for one Asura cover) and
   the client decodes it at native resolution (`MAX_SIDE = 8192`,
   `crates/rune/src/image/from_url.rs:11`); `icon_pixels` (`image.rs:429`) only keys the cache and
   sizes SVGs. A 20-card library of that source's covers is ~7.6 MB, each 6.3 MB of transient RGBA on the main
   thread (copied in slices, `land_in_slices`).
6. **Cover requests are not edge-cached.** `worker/src/endpoints/cover.ts` re-fetches upstream on
   every miss (no Cache API), so 0.4–1.4 s TTFB per cover, plus a new TLS connection to
   `taishan-sync.barei.cc` because nothing preconnects that origin.
7. **Source browsing multiplies the cost.** Install downloads a ~1.0 MB wasm (319 KB br). Every call
   then base64-decodes it from `localStorage` (1.37× size), copies it into a fresh `Worker`, and
   instantiates it (`src/web_plugins.rs::run_worker`, `web/plugin_worker.js`); inside the worker the
   proxy call is a **synchronous** `XMLHttpRequest`, so the whole 0.4–1.4 s upstream latency is
   serialized behind each step of browsing.
8. **Sign-in freezes the page and raises the heap floor.** `net.rs:29-30` sets
   `KDF_MEMORY_KIB = 64 * 1024`, `KDF_ITERATIONS = 3`, and `derive_verifier` (called from
   `register`/`login`) runs Argon2id inline on the main thread. On web that allocates 64 MiB inside
   the linear memory being measured above; the memory is freed but the pages are not returned, so a
   single login pushes the tab's floor past 64 MiB for the rest of the session (inference — this
   snapshot's session had not signed in; see §5).
9. **A 100 ms wake-up loop.** `src/lib.rs:1785-1793` installs `set_interval(…, 100)` to poll Rune's
   `Latest` jobs because, as the comment says, wasm `Latest` "lands answers without invoking the
   waker". That is 10 wake-ups/s forever — not a bandwidth issue, but it keeps CPU and timers busy
   on the same devices that are already struggling with decode and shaping work.

## 4. Fixes, ranked

Impact is measured against the two problems: 4.99 MB before first frame, and a 48.9 MB grow-only
wasm heap.

| # | Fix | Impact | Risk / tradeoff |
|---|---|---|---|
| 1 | **Run `wasm-opt -Oz`.** `scripts/update-web-dist.sh:6` calls `web-build-taishan.sh --out web-dist` with no `--opt`, and `../rune/scripts/web-build.sh:9` defaults `opt=false` (the `wasm-opt -Oz` call sits behind `--opt` at `web-build.sh:159`), so the deployed module is never optimised. `--opt` already passes the needed `--enable-*` flags. | Single-digit % of 11 MB (measure), sometimes faster compile | Low. Verify behaviour + pixel tests; check `--enable-exception-handling` still matches the build. |
| 2 | **Trim wasm features.** `crates/rune/Cargo.toml:8` enables `svg` by default; `resvg`/`usvg`/`tiny-skia` are demonstrably linked in (panic-location strings contain `resvg-0.45.1/`, `usvg-0.45.1/`, `tiny-skia-0.11.4/`). Also try `lto=fat` (`../rune/scripts/web-build.sh:87` says it is smaller). | Largest single lever on the 4.95 MB body | Medium: SVG covers/icons stop rasterising (`Image::error`); needs a source survey. `lto=fat` trades build time and some runtime speed. |
| 3 | **Give the wasm a content hash and `immutable` caching.** Reuse the `app.js` digest: emit `app_bg.<digest>.wasm` (or `?v=`) and serve `max-age=31536000, immutable` via Pages `_headers`. `app.js:2741` must use the versioned URL. | Removes the per-visit 304 stall; protects against partial pairing of new glue with old wasm | Medium: deploy discipline (keep old hashes briefly), one build-script change. |
| 4 | **Shorten the serial path.** Inline `config.js` (141 B) into `index.html`; add `<link rel="preload" as="fetch" href="app_bg.wasm">` and `modulepreload` for `app.js`; resolve the WebGPU adapter once (the page's probe and `crates/rune/src/platform/web.rs:370` each request one); add `preconnect` to `taishan-sync.barei.cc`. | ~2-4 RTT saved (~1 s at 400 ms RTT) before the body starts | Low. Preloading 4.95 MB can delay `app.js` on slow links — validate with throttling; `as="fetch"` + `crossorigin` is needed for module/wasm credentials mode. |
| 5 | **Defer or subset the full faces.** Fetch the three Inter files in parallel and after idle (or only when the document contains characters outside the embedded Latin/Greek/Cyrillic cut). `full_faces::FILES` is gated by `text::full_faces::note_embedded_inter()`. | 429 KB br (8 % of first-session bytes) moved off the critical window | Low. Text outside the cut may shift when faces arrive (documented in `text/full_faces.rs`). |
| 6 | **Resize covers before readback.** In `platform.js::blobRgba`, draw into a canvas sized to `ceil(size_pt*scale*2)` and read that back; pass a `w` hint through `cover_proxy_url` for sources that support variants. | 6.29 MB → ~0.5 MB per cover, both transient (JS) and retained (wasm mips); 379 KB → ~20-40 KB per cover on the wire | Medium: quality/tests, and `MAX_SIDE` refusal logic must stay for oversized sources. |
| 7 | **Bound cover memory by bytes, not count.** Replace `prune(192)` with a byte budget derived from decoded sizes; cap decoded side to the largest drawn size. | Directly cuts the 43 MB growth; keeps steady-state wasm heap near the 8-10 MiB atlas floor | Low-medium: cache hit rate for large libraries drops; needs a perf check on scroll-back. |
| 8 | **Add a Worker-side cache for covers** (`caches.default` with a normalized key, and drop `Vary: Origin` for the proxy path) and keep `max-age=86400`. | 0.4-1.4 s TTFB → edge hit per cover; removes repeated upstream fetches | Low-medium: cache-key hygiene, invalidation on source changes, storage quota. |
| 9 | **Move Argon2id off the wasm heap.** Run `derive_verifier` in a `Worker` (or a second, discarded wasm instance) so the 64 MiB never lands in the app's grow-only memory; also keeps the UI live during login. | Removes a 64 MiB permanent floor and a multi-second freeze | Medium: new worker plumbing (or protocol change); must keep the verifier identical. |
| 10 | **Keep source plugins warm.** Cache decoded bytes (not base64), reuse one `Worker` per source, and keep the compiled `WebAssembly.Module`; move plugin bytes from `localStorage` to IndexedDB. | Removes ~1.1 MB base64 decode + 2 copies + compile + worker spawn per navigation (3 per source browse) | Medium: worker lifetime/state, IndexedDB migration, eviction policy. |
| 11 | **Make polling event-driven.** Rune's wasm `Latest` already runs work on task fibers (`latest.rs:321-338`); wire the waker instead of the 100 ms interval. | 10 wake-ups/s removed; fewer view rebuilds | Low-medium: touches Rune; needs an idle-CPU measurement. |

## 5. Observed vs inferred

| Claim | Basis |
|---|---|
| Boot bytes and compression | Measured with `curl`, `identity`/`gzip`/`br` (observed) |
| Serial request order | `web-dist/index.html`, `web-dist/app.js:2667,2741` (observed, code) |
| Cache headers and 304 behavior | Observed response headers and conditional request (observed) |
| Wasm heap = 48,889,928 B, grown from 85 to 746 pages | Snapshot dominators + binary memory section (observed) |
| JS heap composition, DOM/a11y size, function attribution | Snapshot counts and dominators (observed) |
| Atlas/image-atlas/cover budgets | Code constants (observed), not measured at runtime |
| 43 MB growth decomposition | Inference from the constants above; the snapshot cannot read wasm heap contents |
| GPU/VRAM footprint | Inference from texture descriptors; invisible to the snapshot |
| Latency table | Arithmetic from measured bytes; not a throttled-device measurement |

## Limits of this evidence

- The snapshot is a **JS heap core dump, not a profile**: it has no timing, no frames, no network and
  no GPU counters. All latency statements are byte arithmetic plus RTT reasoning.
- Wasm linear memory is opaque: the heap is visible as one `ArrayBuffer`, so its internal
  composition (covers vs atlas vs fragmentation) is inferred.
- One snapshot in one state: no plugin worker alive, no in-flight `ImageBitmap`, a small DOM. It does
  not show a library full of large covers or a signed-in session.
- `cf-cache-status` values are single-request observations from one edge location (PNH).
- A device-throttled run (400 kbps / 400 ms RTT, mid-range phone) with
  `performance.measureUserAgentSpecificMemory()` and `wasm.memory.buffer.byteLength` logging would
  turn the growth decomposition from inference into measurement. No such run was performed here.
