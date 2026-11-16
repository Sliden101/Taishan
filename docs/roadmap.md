# Taishan roadmap

## Current baseline

- Local-first library, reader, progress, accounts, and last-write-wins shelf and progress sync.
- Native Rust source plugins plus browser wasm source plugins.
- Curated source index and one-link source installs.
- Eleven bundled web sources published through the reader domain. The browser build requires WebGPU.
- Eleven English source ports are in `plugins/`; every one also builds as a browser wasm source.
  The deployed web curated index lists all eleven.
- A Settings screen with System/Light/Dark appearance and mirrored library view/sort/filter
  controls.
- Library grid/list switching, sort/filter, continue reading, and cover-cache pruning.
- Per-chapter read state, chapter search, bulk mark-read, and source-level sort/filter/latest
  preferences.
- Plugin version history with one-step rollback to the previous native or wasm build.
- A native release workflow and packaging script for Linux, macOS, and Windows.

## Shipped in this slice

- Synced shelf membership and lightweight story metadata across devices, with independent
  timestamps for metadata and add/remove.
- Persisted source covers and rendered them on the shelf, browse rows, and story header.
- Added native cover fetching with a decode cache and the generated-gradient fallback.
- Added a source-aware Worker cover proxy for browser builds, including CORS and host checks.
- Normalized every bundled source's cover extraction to an absolute HTTPS URL, so relative paths,
  `http://` links, `data:` badges, and theme placeholders are never stored as artwork.
- Sent per-source headers on native cover fetches for hosts that gate hotlinks (NovelHi's referer,
  Asura Scans's user agent) and rejected non-image error bodies before they reach the decoder.
- Ported ten English sources; see [`../plugins/README.md`](../plugins/README.md) for live status.
- Published all eleven bundled sources as curated wasm installs, with per-source Worker hosts.
- Added grid/list library views, sorting and filters, continue reading, and cover-cache pruning.
- Added chapter search, per-chapter read state, bulk mark-read, and persisted source controls.
- Added plugin version history and rollback, and a three-platform native release workflow.

## Now

### 1. Cover art and library presentation (shipped)

- Persisted covers on `SourceRef`, rendered them in the shelf, browse rows, and story header.
- Kept the generated gradient fallback and decoded-cover cache.
- Proxied browser cover fetches through the source-aware Worker.
- Added a persisted grid/list switch, library sort and filter controls, a continue-reading rail,
  and unread/progress treatment.
- Bounded the decoded-cover cache with least-recently-used pruning on native and web.

### 2. Source coverage (shipped)

Ten English sources now use the native plugin ABI:

Royal Road, Scribble Hub, NovelBin, NovelBuddy, NovelHall, NovelHi, The Wandering Inn,
Skythewood Translations, TensuraFan, and Asian Hobbyist.

Each has real popular/search/novel/chapter calls, offline parser tests, and an ignored live test.
Royal Road and Scribble Hub currently return clear Cloudflare errors from native HTTP.
LightNovelWorld and Chrysanthemum Garden are retained as parser references but both sites are
closed.

### 3. Reader feature research (shipped in follow-up slices)

The reader inventory produced the features now implemented below. The remaining research target is
a prioritized gap matrix for tracking services, notifications, downloads, and backup/export.

## Next (shipped in this slice)

- Source filters and sort controls, with persisted per-source settings.
- Chapter-list search, read/unread markers, and bulk mark-read.
- Library sorting, tags (deferred), and a continue-reading rail.
- Plugin repository updates, rollback, and visible version history.
- Portable native release pipeline for Linux, macOS, and Windows.

## Next (remaining)

- Signed or hashed plugin artifacts; the current ABI has no integrity field.
- Browser fallback for machines without a WebGPU adapter, or a documented hard requirement.

## Later

- Offline chapter downloads and a download queue.
- Reading statistics, history, and export/import.
- Notifications for new chapters.
- Multi-user self-hosted deployments and stronger account/session management.
- Mobile-first layout and input polish.
