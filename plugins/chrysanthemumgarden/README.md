# Chrysanthemum Garden source plugin

Native Rust Chrysanthemum Garden source for Taishan, ported from the the upstream reader
`chrysanthemumgarden` plugin.

- Site: <https://chrysanthemumgarden.com>
- Archive: `/books/` and `/books/page/<n>/`
- Novel path: `novel-tl/<slug>` (page `/novel-tl/<slug>/`)
- Chapter path: `novel-tl/<slug>/<chapter-slug>` (page `/novel-tl/<slug>/<chapter-slug>/`)
- Search: `wp-json/cg/novels` returns every novel as `{"name": …, "link": …}`, so the plugin
  filters that list locally. Only page 1 exists.
- Calls: popular, search, novel, chapter

## Build

```sh
cargo build -p taishan-source-chrysanthemumgarden
```

The executable is `target/debug/taishan-source-chrysanthemumgarden`. The library also builds for
`wasm32` and exposes the Taishan plugin ABI through `taishan_plugin_api::wasm_plugin!`.

## Test

Offline unit tests cover path normalization, listing cards, novel metadata, both chapter-list
markups, chapter-text extraction, search-JSON filtering, URL building, and date conversion:

```sh
cargo test -p taishan-source-chrysanthemumgarden
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-chrysanthemumgarden -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' | target/debug/taishan-source-chrysanthemumgarden
echo '{"action":"search","query":"profiler"}' | target/debug/taishan-source-chrysanthemumgarden
echo '{"action":"novel","path":"novel-tl/profiler"}' | target/debug/taishan-source-chrysanthemumgarden
echo '{"action":"chapter","path":"novel-tl/profiler/profiler-1"}' | target/debug/taishan-source-chrysanthemumgarden
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-chrysanthemumgarden plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#chrysanthemumgarden` into **Discover sources → Add a
source link**; Taishan adds the repository and installs the source.

## Live limitations

- **The site is closed.** As of 2026-11-15 `https://chrysanthemumgarden.com/` serves only the page
  titled *Chrysanthemum Garden: Closure* ("RIDI's content is being deleted and
  [chrysanthemumgarden.com] is shutting down due to a Cease & Desist Notice from RIDI
  Corporation."), and every content path (`/books/`, `/novel-tl/…`, `/wp-json/cg/novels`) answers
  HTTP 404. Popular, search, novel, and chapter therefore fail with a clear error naming the
  closure instead of returning empty results, and the ignored live test fails. The parser itself
  is complete: it was validated offline against archived copies of the site's 2021 and 2026
  listing and novel pages (18 archive novels, 78 chapters with numbers and release dates).
- Cloudflare fronts the site. Requests send browser-like `Accept`, `Accept-Language`, and
  `Sec-Fetch-*` headers; a challenge or a content-less page produces an error rather than an
  empty chapter.
- Cover images are read from `data-breeze` (the modern lazy-loading attribute) and fall back to
  `src`, so the placeholder `data:` images on newer cards are skipped.
- The chapter list appears in two shapes: older pages use `div.chapter-item > a`, newer pages use
  `a.chapter-item` with number, name, and relative-date spans. The plugin reads both and turns
  relative dates such as `3 weeks ago` into ISO-8601 timestamps.
- Chapter pages expose their body as `#novel-content`; the plugin also falls back to
  `.entry-content`. Scripts, styles, navigation blocks, hidden elements, and ad lines are dropped,
  and paragraphs are separated by blank lines.
- The site does not publish a status field, so `status` is left empty.
