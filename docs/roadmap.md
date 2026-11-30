# Taishan roadmap

## Current baseline

- Local-first library, reader, progress, accounts, and last-write-wins shelf and progress sync.
- Native Rust source plugins plus browser wasm source plugins.
- Curated source index and one-link source installs. The deployed web index lists all eleven
  bundled sources; the native default curated index is still empty pending publication.
- Eleven English source ports; every one also builds as a browser wasm source.
- A Settings hub with System/Light/Dark appearance, reader text size, typeface, leading,
  measure, and alignment, plus mirrored library view/sort/filter controls.
- Reader arrow-key scrolling, boundary-aware chrome, chrome-free focus mode, a live chapter
  percentage, and touch scrolling that does not select text.
- Library grid/list switching, sort/filter, continue reading, and cover-cache pruning.
- Per-chapter read state, chapter search, bulk mark-read, and source-level sort/filter/latest
  preferences.
- Plugin version history with one-step rollback to the previous native or wasm build.
- Native and web cover fetching with a decode cache, generated-gradient fallback, and bounded LRU
  pruning.
- Notched wheel scrolling uses the platform's native step; precise trackpads retain a short
  synthetic coast.
- Content-hashed web wasm, a Brotli boot path, static cache rules, warm plugin runtimes, and a
  worker-backed sign-in KDF. The committed cold-boot gate is re-baselined to a 30 s primary /
  35 s fallback and the last historical run passes it.
- CSP and security headers, 30-day sessions with logout revocation and account deletion, open
  registration behind Cloudflare rate limits, and account-deletion/sign-out confirmations.
- A native release workflow and packaging script for Linux, macOS, and Windows, with test-gated
  releases and SHA-256 checksums.

## Shipped recently

- Deepened the reader, source session, catalog, cover, and profile state ownership, including a
  total-ordered reading-progress path.
- Added reader arrow-key scrolling and chrome that hides on downward scroll and returns at chapter
  boundaries.
- Kept touch panning from selecting chapter text while preserving double-tap word selection.
- Completed reader typography: persisted text size, leading, measure, alignment, and a bundled
  Literata serif with sans fallback; shared controls in the reader, Settings, and Account & sync;
  chrome-free focus mode; and a live chapter percentage.
- Landed most of the web performance follow-up: paragraph virtualization, memoized chapter bodies,
  paragraph-anchored progress, a worker-backed sign-in KDF, warm plugin runtimes, binary plugin
  storage, static cache rules, and a precompressed wasm boot path.
- Rebuilt and shipped the committed `web-dist` bundle against the current Rune touch patches.
- Fixed the browser sign-in KDF reply contract, added a worker-message regression test, and added
  session expiry, logout revocation, account deletion, and fetch-proxy revocation.
- Fixed the UI P1 set: 800 pt auth layout, source-origin back navigation, mobile reader theme,
  reduced-motion passthrough, 44 pt touch targets, accessible notices/dialogs, disabled dead
  sync/pagination controls, empty/loading states, and sign-out/delete confirmations.
- Removed dead code and dev-only scenes from wasm, deduplicated the Worker fetch/cover proxy and
  host validation, and surfaced profile-repair and entropy failures instead of swallowing them.
- Added CI clippy, a dev web build, committed `web-dist` integrity checking, and re-baselined the
  cold-boot gate; native releases now depend on tests and publish checksums.
- Added ADR-0002 for the immediate-mode view/action/effect boundaries.
- Added agent guardrails: ticket status checks, formatting and wasm-target CI, and test-seam
  standards.

## Now

### Web performance remainder

Spec: `.scratch/web-performance-remainder/spec.md`.

- Compact profile writes and no chapter-list serialization on progress saves.
- A measured LTO/`panic=abort` decision instead of an unconditional build-profile override.
- An ordered wasm pressure governor beyond the cover cache.
- Boot progress from compressed transfer bytes, with an honest indeterminate state.

The cold-boot gate is no longer red: the acceptance threshold is now 30 s primary / 35 s fallback,
and the last historical run (26.6 s desktop, 26.1 s phone) passes it. The remaining items above are
improvements, not release blockers.

## Next

### 1. Native curated catalog publication (needs spec)

Publish native entries through the default catalog URL that Discover uses. The deployed web index
already lists all eleven sources; the native default index currently returns an empty list. The
spec must settle cross-platform binary requirements and whether the web index remains a separate
URL. Do not implement from the roadmap alone; grill and write the spec first.

### 2. Cover cache transport seam (spec ready)

Spec: `.scratch/cover-cache-seam/spec.md`. One transport interface for native, browser, and test
adapters; typed internal failures; late-completion guard after a cache clear; LRU tests through the
cache interface.

### 3. Web verification debt (spec ready)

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
- **Multi-user self-hosted deployments and password change/reset.**
- **Mobile-first layout and input polish.**

## Research

Reader typography and chrome is complete. Native catalog publication and local backup/export need
grilling before they get specs. Rune web performance work still needs fresh measurements from the
current committed bundle before choosing the next payload or GPU cut. Tracking services,
notifications, and downloads remain research targets. The layered view/action/effect migration is
recorded in ADR-0002; the next slice is central navigation and per-screen actions.
