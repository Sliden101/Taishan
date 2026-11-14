# NovelBuddy source plugin

Native Rust NovelBuddy source for Taishan.

- Site: <https://novelbuddy.me>
- API: `https://api.novelbuddy.me`
- Calls: popular, search, novel, chapter
- Test novel: <https://novelbuddy.me/shadows-oath>

Novel metadata and chapter text come from the site's `__NEXT_DATA__` page data. Title lists and
the full chapter list come from the public JSON API. Chapter text is read from the API first and
falls back to the chapter page when the API has no content, so chapter paths remain readable even
if a stored chapter id goes stale.

## Path conventions

- Novel: `<slug>`, for example `shadows-oath`. A full site URL
  (`https://novelbuddy.me/shadows-oath`) is also accepted.
- Chapter: `<novel-slug>/<chapter-slug>?id=<novel-id>&chapterId=<chapter-id>`, for example
  `shadows-oath/chapter-1?id=eDkM6O8Q&chapterId=Ye1n3mjY`.
- A chapter path without the `id`/`chapterId` query is accepted and read from the chapter page:
  `shadows-oath/chapter-1`.

The novel part of a chapter path is the title slug; the query carries the ids the API needs.
`chapter_number` is the number reported by NovelBuddy, and chapters are returned oldest first.

Popular uses the API sorted by views (`sort=views`) and `limit=24` per page. The `latest` request
flag switches the sort to `sort=latest`. Search uses `q`, `limit=24`, and `page`; terms are clamped
to 50 UTF-16 code units, which is the API's limit.

## Build

```sh
cargo build -p taishan-source-novelbuddy
```

The executable is `target/debug/taishan-source-novelbuddy`.

## Test

Offline unit tests cover path parsing, page-data parsing, query clamping, HTML cleanup, chapter
numbering, and cover resolution:

```sh
cargo test -p taishan-source-novelbuddy
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-novelbuddy -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' | target/debug/taishan-source-novelbuddy

echo '{"action":"search","query":"shadow","page":1}' | target/debug/taishan-source-novelbuddy

echo '{"action":"novel","path":"shadows-oath"}' | target/debug/taishan-source-novelbuddy

echo '{"action":"chapter","path":"shadows-oath/chapter-1?id=eDkM6O8Q&chapterId=Ye1n3mjY"}' \
  | target/debug/taishan-source-novelbuddy
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-novelbuddy plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#novelbuddy` into **Discover sources → Add a source
link**. The bare `http://127.0.0.1:8788/plugins.min.json` URL still works under
*Advanced: repositories*.
