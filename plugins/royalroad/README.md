# Royal Road source plugin

Native Rust Royal Road source for Taishan.

- Site: <https://www.royalroad.com>
- Calls: popular, search, novel, chapter
- Test novel: <https://www.royalroad.com/fiction/21220/mother-of-learning>

## Build

```sh
cargo build -p taishan-source-royalroad
```

The executable is `target/debug/taishan-source-royalroad`.

## Test

Unit tests cover path parsing, listing and novel HTML, chapter cleanup, hidden anti-copy text, and
search URL building:

```sh
cargo test -p taishan-source-royalroad
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-royalroad -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' | target/debug/taishan-source-royalroad
echo '{"action":"novel","path":"fiction/21220"}' | target/debug/taishan-source-royalroad
echo '{"action":"chapter","path":"fiction/21220/chapter/301778"}' \
  | target/debug/taishan-source-royalroad
```

## Paths

Paths are stable and use the upstream Royal Road conventions:

- Novel: `fiction/<fiction-id>` (the slug is optional on input and is dropped)
- Chapter: `fiction/<fiction-id>/chapter/<chapter-id>`

The chapter list of a novel is embedded in its fiction page, so this source has no chapter
pagination and does not implement `page`.

## Popular

- `popular(page, latest=false)` uses `/fictions/search?orderBy=popularity`.
- `popular(page, latest=true)` uses `/fictions/search?orderBy=last_update`.

Royal Road has no separate "rising" list in the upstream source, so none is exposed.

## Search filters

A plain search term is sent as a title search. Advanced filters use `key=value` pairs joined by
`&` in the query, mirroring Royal Road's own search parameters:

```text
title=mother&tagsAdd=fantasy,litrpg&tagsRemove=harem&status=COMPLETED&orderBy=popularity
author=nobody103&minRating=4.0&type=original
```

Supported keys: `title`, `author`, `keyword`, `tagsAdd`, `tagsRemove`, `status`, `type`,
`orderBy`, `dir`, `minPages`, `maxPages`, `minRating`, `maxRating`, `globalFilters`.
`tagsAdd` and `tagsRemove` accept comma-separated tags.

## Network note

Royal Road serves a Cloudflare browser check. Every request sends a desktop Chrome user agent plus
`Accept`, `Accept-Language`, `sec-ch-ua*`, `Sec-Fetch-*`, and `Upgrade-Insecure-Requests` headers.
Cloudflare also inspects the TLS fingerprint. From networks where the native HTTP client is
challenged, requests fail with HTTP 403 and the plugin returns a clear error instead of parsing the
challenge page. The HTML parsers were validated against saved Royal Road pages; the ignored live
test reports the same error from such a network.

The chapter parser drops text hidden by Royal Road's page-specific `display: none` anti-copy class
and skips scripts and styles. Author notes before and after the chapter are kept, separated from
the chapter body by `---`.
