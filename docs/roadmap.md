# Taishan roadmap

## Current baseline

- Local-first library, reader, progress, accounts, and last-write-wins shelf and progress sync.
- Native Rust source plugins plus browser wasm source plugins.
- Curated source index and one-link source installs. The deployed web index lists all eleven
  bundled sources; the native default curated index is still empty pending publication.
- Eleven English source ports; every one also builds as a browser wasm source.
- A Settings hub with System/Light/Dark appearance, reader text size, typeface, leading,
  measure, and alignment, plus mirrored library view/sort/filter controls.
- Reader arrow-key scrolling, boundary-aware chrome, and touch scrolling that does not select text.
- Library grid/list switching, sort/filter, continue reading, and cover-cache pruning.
- Per-chapter read state, chapter search, bulk mark-read, and source-level sort/filter/latest
  preferences.
- Plugin version history with one-step rollback to the previous native or wasm build.
- Native and web cover fetching with a decode cache, generated-gradient fallback, and bounded LRU
  pruning.
- Notched wheel scrolling uses the platform's native step; precise trackpads retain a short
  synthetic coast.
- Content-hashed web wasm, a Brotli boot path, static cache rules, warm plugin runtimes, and a
  worker-backed sign-in KDF. The committed cold-boot gate is still red.
- A native release workflow and packaging script for Linux, macOS, and Windows.

## Shipped recently

- Deepened the reader, source session, catalog, cover, and profile state ownership, including a
  total-ordered reading-progress path.
- Added reader arrow-key scrolling and chrome that hides on downward scroll and returns at chapter
  boundaries.
- Kept touch panning from selecting chapter text while preserving double-tap word selection.
- Added persisted reader typography preferences and the reader **Aa** panel, including
  Narrow/Standard/Wide measure, Start/Justify alignment, and a bundled Literata serif with sans
  fallback; focus mode and chapter percentage remain.
- Landed most of the web performance follow-up: paragraph virtualization, memoized chapter bodies,
  paragraph-anchored progress, a worker-backed sign-in KDF, warm plugin runtimes, binary plugin
  storage, static cache rules, and a precompressed wasm boot path.
- Rebuilt and shipped the committed `web-dist` bundle against the current Rune touch patches.
- Added agent guardrails: ticket status checks, formatting and wasm-target CI, and test-seam
  standards.

## Now

### Reader typography and chrome

The next daily-reading slice. Spec:
`.scratch/reader-typography/spec.md`. Ticket 01 (persisted preferences and the **Aa** panel)
shipped in `6fe6888`; ticket 02 (measure, alignment, and Literata serif) shipped in `2300602`.

Next: `.scratch/reader-typography/issues/03-settings-and-account-surfaces.md`. Tickets 04 (focus
mode) and 05 (chapter percentage) are also unblocked.

- Persisted device-local reader preferences: typeface, leading, measure, and paragraph alignment.
- An **Aa** panel in the reader plus the same controls in Settings and Account & sync.
- Literata serif with sans fallback.
- Focus mode, scroll preservation across reflow, reset-to-defaults, and a chapter progress
  percentage.
- Defaults that closely reproduce the current reader, with migration and safe clamping.

## Next

### 1. Native curated catalog publication (needs spec)

Publish native entries through the default catalog URL that Discover uses. The deployed web index
already lists all eleven sources; the native default index currently returns an empty list. The
spec must settle cross-platform binary requirements and whether the web index remains a separate
URL. Do not implement from the roadmap alone; grill and write the spec first.

### 2. Web performance remainder (spec ready)

Spec: `.scratch/web-performance-remainder/spec.md`.

- Compact profile writes and no chapter-list serialization on progress saves.
- A measured LTO/`panic=abort` decision instead of an unconditional build-profile override.
- An ordered wasm pressure governor beyond the cover cache.
- Boot progress from compressed transfer bytes, with an honest indeterminate state.

The cold-boot gate remains red until the Rune-side work and a fresh gate run land. A red gate stays
red.

### 3. Cover cache transport seam (spec ready)

Spec: `.scratch/cover-cache-seam/spec.md`. One transport interface for native, browser, and test
adapters; typed internal failures; late-completion guard after a cache clear; LRU tests through the
cache interface.

### 4. Web verification debt (spec ready)

Spec: `.scratch/web-verification-debt/spec.md`.

- A browser end-to-end harness for sign-in, sync, wasm install, chapter read, curated discovery,
  and proxied fetch.
- A refreshed performance gate against the current committed `web-dist`.
- A scheduled read-only check for curated index, manifest, and binary links.

## Later

- **Rune web performance** — active spec at `.scratch/rune-web-performance/spec.md`, deferred
  behind the Taishan queue because it changes the sibling Rune checkout. Complex-script
  segmentation data, GPU-direct covers, GPU scroll hygiene, and WOFF2/glyph-miss loading.
- **Local backup, export, and import** — needs a spec. Export the profile and plugin inventory
  without an account; import validates and merges without overwriting unrelated reading state.
- **Appearance and library depth** — date format and relative timestamps, library density and badge
  controls, then optional palette/accent work.
- **Plugin artifact integrity** — signed or hashed artifacts with an authenticated
  version-to-artifact binding.
- **WebGPU fallback or an explicit hard requirement** — either support browsers without an adapter
  or make the requirement prominent.
- **Profile-repair test-only item** — the archived deepen spec left one legacy migration test
  booting the full Runtime instead of exercising the store interface.
- **Offline chapter downloads and a download queue.**
- **Reading statistics, history, and broader export formats.**
- **Notifications for new chapters.**
- **Multi-user self-hosted deployments and stronger account/session management.**
- **Mobile-first layout and input polish.**

## Research

Reader and settings research is complete enough for the reader-typography slice. Native catalog
publication and local backup/export need grilling before they get specs. Rune web performance work
needs measurements from the current gate before choosing the next payload or GPU cut. Tracking
services, notifications, and downloads remain research targets.
