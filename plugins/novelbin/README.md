# NovelBin source plugin

Native Rust NovelBin source for Taishan.

- Site: <https://novelbin.xyz>
- Catalogue data: `https://boxnovela.b-cdn.net` (NovelBin's BunnyCDN pull zone)
- Calls: popular, latest, search, novel, chapter
- Test novel: <https://novelbin.xyz/novel/lord-of-the-mysteries>

NovelBin is a single-page app that reads static JSON files. The pull zone only answers requests
that carry a NovelBin `Origin` header, so the plugin sends browser-like `Origin` and `Referer`
headers on every request. Nothing is scraped from the SPA shell.

## Paths

- Novel: `novel/<slug>`
- Chapter: `read/<slug>/chapter-<n>`, where `<n>` is the 1-based position in the chapter list

`<slug>` is the percent-encoded slug NovelBin uses in its own URLs, for example
`novel/lord-of-the-mysteries` or `novel/there-is-no-world-for-%e2%96%a0%e2%96%a0`. Both paths are
accepted with or without a leading slash, and full `https://novelbin.xyz/...` URLs are accepted.
Chapter numbers come from each chapter's `index` (or `tocIndex` when `index` is absent) plus one.

## Endpoints used

| Call | File |
| --- | --- |
| Popular | `lists/web_popular.json`, fallback `lists/popular.json` (10 novels, unpaged) |
| Latest | `lists/web_latest_<page>.json`, fallback `lists/latest_<page>.json` |
| Search | `lists/web_search.json`, fallback `lists/search.json` (client-side index, 50 results per page) |
| Novel | `novel/<slug>.json` then `chapters/<id>.json` |
| Chapter | `read/<novel-id>/<index>.json`, chapter HTML converted to plain text |

The chapter list is complete in one file, so the plugin does not implement `page`.

Search runs against NovelBin's client-side index, which is several megabytes. A search request
downloads that index once per plugin call; the popular, latest, novel, and chapter calls stay small.

## Build

```sh
cargo build -p taishan-source-novelbin
```

The executable is `target/debug/taishan-source-novelbin`.

## Test

Unit tests cover path parsing, chapter-list index fallback, list shapes, status/cover normalisation,
and HTML cleanup:

```sh
cargo test -p taishan-source-novelbin
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-novelbin -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"novel/lord-of-the-mysteries"}' \
  | target/debug/taishan-source-novelbin

echo '{"action":"chapter","path":"read/lord-of-the-mysteries/chapter-1"}' \
  | target/debug/taishan-source-novelbin

echo '{"action":"search","query":"lord of the mysteries","page":1}' \
  | target/debug/taishan-source-novelbin
```

## Blocking

If NovelBin or its CDN answers with a Cloudflare-style security page, the plugin returns a clear
error asking for the challenge to be completed in a browser instead of returning empty or invented
data. The CDN answers `403`/`404` for files that do not exist; a later latest page or a removed
novel therefore reports as missing rather than as a generic failure. A blocked CDN cannot be told
apart from a missing file at that level, and the error message names both possibilities.
