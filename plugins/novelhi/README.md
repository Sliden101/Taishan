# NovelHi source plugin

Native Rust NovelHi source for Taishan, ported from the the upstream reader `novelhi` plugin.

- Site: <https://novelhi.com>
- Novel path: `s/<simpleName>` (the site answers with a 301 to `/novel/<genre>/<slug>`)
- Chapter path: `s/<simpleName>/<indexNum>`
- Test novel: <https://novelhi.com/s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort>

## How it maps the site

| Call | Endpoint |
| --- | --- |
| popular / search | `/book/searchByPageInShelf?curr=<page>&limit=10[&keyword=...]` |
| novel metadata | `s/<simpleName>` page, `/book/queryBookGenre?bookId=...`, `/book/queryIndexList?bookId=...&curr=1&limit=42121` |
| chapter | `s/<simpleName>/<indexNum>` page then its `#chapterContentPath` + `#chapterContentToken` content endpoint |

Chapter bodies are ROT13-obfuscated with HTML tags left intact. The plugin decodes only text
outside tags, rewrites `<sent>` sentences into paragraphs, drops `<br>`, scripts, styles, and
`<ins>` blocks, and returns plain text with a blank line between paragraphs. Chapter metadata uses
`indexNum` for `chapter_number` and `createTime` for `release_time`; the server's newest-first
index list is reversed.

## Build

```sh
cargo build -p taishan-source-novelhi
```

The executable is `target/debug/taishan-source-novelhi`. The wasm build uses the same package:

```sh
cargo build -p taishan-source-novelhi --target wasm32-unknown-unknown
```

`src/lib.rs` ends with `taishan_plugin_api::wasm_plugin!(NovelHi);` for the browser target.

## Test

Offline unit tests cover path parsing, list/chapter JSON mapping, ROT13 decoding, markup cleanup,
status mapping, and page metadata extraction:

```sh
cargo test -p taishan-source-novelhi
```

The live test is ignored by default and covers popular, search, novel, and chapter:

```sh
cargo test -p taishan-source-novelhi -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort"}' \
  | target/debug/taishan-source-novelhi

echo '{"action":"chapter","path":"s/Bewitching-Prince-Spoils-His-Wife-Genius-Doctor-Unscrupulous-Consort/1"}' \
  | target/debug/taishan-source-novelhi
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-novelhi plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#novelhi` into **Discover sources → Add a source
link**; Taishan adds the repository and installs the source. The bare
`http://127.0.0.1:8788/plugins.min.json` URL still works under *Advanced: repositories*.

## Limitations

- **Cloudflare.** NovelHi is fronted by Cloudflare. Requests carry a desktop Chrome user agent,
  browser `Accept` headers, and a per-call `userClientMarkKey` cookie. A challenge page still
  surfaces as a clear HTTP error rather than HTML that looks like a novel.
- **Chapter cookie gate.** The content endpoint answers HTTP 500 unless a `userClientMarkKey`
  cookie is present, and requires `X-Requested-With: XMLHttpRequest`. The plugin generates a fresh
  cookie per call and sends both. If NovelHi tightens this into a real login or daily reading
  limit, the plugin reports the site's notice instead of returning empty text.
- **Rate limiting.** Rapid `/book/queryIndexList` calls return
  `Sorry, your request is too fast. Please try again later!`; the plugin forwards that message as
  the error.
- **Covers.** `img.novelhi.com` answers plain requests with 403. The plugin returns cover URLs
  and does not fetch images; the client must send browser-like image headers (as the the upstream reader
  plugin does).
- **Latest.** Taishan's `latest` flag is ignored. The shelf endpoint is already ordered by most
  recent update, and the site's `updatePeriod` filter currently returns an empty catalog.
- **Filters.** the upstream reader's genre/status/update-period filters are not exposed by the Taishan
  `Source` API, so `popular` and `search` use the site defaults.
