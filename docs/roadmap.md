# Taishan roadmap

## Current baseline

- Local-first library, reader, progress, accounts, and last-write-wins shelf and progress sync.
- Native Rust source plugins plus browser wasm source plugins.
- Curated source index and one-link source installs.
- Eleven English source ports; every one also builds as a browser wasm source. The deployed web
  curated index lists all eleven.
- A Settings hub with System/Light/Dark appearance, reader text size, and mirrored library
  view/sort/filter controls.
- Library grid/list switching, sort/filter, continue reading, and cover-cache pruning.
- Per-chapter read state, chapter search, bulk mark-read, and source-level sort/filter/latest
  preferences.
- Plugin version history with one-step rollback to the previous native or wasm build.
- Native and web cover fetching with a decode cache, generated-gradient fallback, and bounded LRU
  pruning.
- Notched wheel scrolling uses the platform's native step; precise trackpads retain a short
  synthetic coast.
- A native release workflow and packaging script for Linux, macOS, and Windows.

## Shipped recently

- Added the Settings hub, System/Light/Dark theme modes, and persisted library view/sort/filter
  controls.
- Synced shelf membership and lightweight story metadata across devices, with independent
  timestamps for metadata and add/remove.
- Added native cover fetching and the source-aware Worker cover proxy, including CORS and host
  checks.
- Normalized every bundled source's cover extraction to an absolute HTTPS URL, so relative paths,
  `http://` links, `data:` badges, and theme placeholders are never stored as artwork.
- Sent per-source headers on native cover fetches for hosts that gate hotlinks and rejected
  non-image error bodies before they reach the decoder.
- Published all eleven bundled sources as curated wasm installs, with per-source Worker hosts.
- Added chapter search, per-chapter read state, bulk mark-read, and persisted source controls.
- Added plugin version history and rollback, and a three-platform native release workflow.
- Fixed notched wheel scrolling, which previously added synthetic momentum on top of every
  platform step.

## Next

### 1. Reader typography and chrome (spec ready)

The next daily-reading slice. The spec is ready at `.scratch/reader-typography/spec.md`:

- Persisted device-local reader preferences: typeface, leading, measure, and paragraph alignment.
- An **Aa** panel in the reader plus the same controls in Settings and Account & sync.
- Literata serif with sans fallback.
- Focus mode, scroll preservation across reflow, reset-to-defaults, and a chapter progress
  percentage.
- Defaults that closely reproduce the current reader, with migration and safe clamping.

### 2. Local backup, export, and import

Taishan keeps everything in one profile JSON, so a local archive is the simplest portability
path. Export should cover the profile and plugin inventory without requiring an account; import
should validate and merge without overwriting unrelated reading state.

### 3. Appearance and library depth

- Date format and relative timestamps for library and chapter metadata.
- Library density and badge controls.
- Optional palette/accent work only after the higher-value reading controls land.

### 4. Plugin artifact integrity

Signed or hashed plugin artifacts. The current plugin ABI has no integrity field, so a repository
can serve a replacement binary without an authenticated version-to-artifact binding.

### 5. WebGPU fallback or an explicit hard requirement

Either provide a browser fallback for machines without a WebGPU adapter or document the hard
requirement prominently. The web reader currently probes for an adapter and blocks startup with an
actionable message.

## Later

- Offline chapter downloads and a download queue.
- Reading statistics, history, and broader export formats.
- Notifications for new chapters.
- Multi-user self-hosted deployments and stronger account/session management.
- Mobile-first layout and input polish.

## Research

Reader and settings research is complete enough for the next two slices. Tracking services,
notifications, and downloads remain research targets; local backup/export has moved into
implementation planning.
