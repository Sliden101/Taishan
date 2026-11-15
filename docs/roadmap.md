# Taishan roadmap

## Current baseline

- Local-first library, reader, progress, accounts, and last-write-wins shelf and progress sync.
- Native Rust source plugins plus browser wasm source plugins.
- Curated source index and one-link source installs.
- One production web source: Asura Scans. The browser build requires WebGPU.
- Ten native English source ports are in `plugins/`; the local repository manifest lists them.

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
- Added the full reader parity inventory in [`the upstream reader-parity.md`](the upstream reader-parity.md).

## Now

### 1. Cover art and library presentation

- Persist `cover` on `SourceRef` so shelf cards survive restarts.
- Render remote covers in the library, source browse, and story header.
- Keep the generated gradient/initials as the loading, missing, and offline fallback.
- Cache decoded covers and avoid refetching on every view.
- Proxy browser cover fetches through the source-aware Worker when the origin requires
  browser headers or blocks cross-origin image fetches.
- Add a compact list/grid switch and clearer unread/progress treatment after covers land.
- Next: library sort/filter, continue-reading rail, and cover cache pruning.

The reader parity inventory is in [`the upstream reader-parity.md`](the upstream reader-parity.md). P0 is reader
typography, per-chapter read state, chapter-list controls, and library sort/filter/continue-reading.

### 2. Source coverage (shipped)

Ten English sources now use the native plugin ABI:

Royal Road, Scribble Hub, NovelBin, NovelBuddy, NovelHall, NovelHi, The Wandering Inn,
Skythewood Translations, TensuraFan, and Asian Hobbyist.

Each has real popular/search/novel/chapter calls, offline parser tests, and an ignored live test.
Royal Road and Scribble Hub currently return clear Cloudflare errors from native HTTP.
LightNovelWorld and Chrysanthemum Garden are retained as parser references but both sites are
closed.

### 3. reader parity research

Inventory the upstream reader's reader, library, source, tracking, notification, backup, download, and
plugin-management features. Turn the inventory into a prioritized gap matrix with acceptance
criteria; do not copy features that do not fit a local-first, self-hosted reader.

## Next

- Source filters and sort controls, with persisted per-source settings.
- Chapter-list search, read/unread markers, and bulk mark-read.
- Library sorting, tags, and a continue-reading rail.
- Plugin repository updates, rollback, and visible version history.
- Signed or hashed plugin artifacts; the current ABI has no integrity field.
- Portable native release pipeline for Linux, macOS, and Windows.
- Browser fallback for machines without a WebGPU adapter, or a documented hard requirement.

## Later

- Offline chapter downloads and a download queue.
- Reading statistics, history, and export/import.
- Notifications for new chapters.
- Multi-user self-hosted deployments and stronger account/session management.
- Mobile-first layout and input polish.
