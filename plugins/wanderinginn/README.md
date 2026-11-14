# The Wandering Inn source plugin

Native Rust source for [The Wandering Inn](https://wanderinginn.com) for Taishan.

- Site: <https://wanderinginn.com>
- Calls: popular, search, novel, chapter
- Catalogue: <https://wanderinginn.com/table-of-contents/>
- First chapter: <https://wanderinginn.com/2017/03/03/rw1-00/>

The site publishes one serial, so `popular` and `search` return the single catalogue entry. Both
`popular` and `search` only answer page 1; later pages are empty.

## Path conventions

The plugin keeps site-relative paths so they stay stable across hosts and redirects.

- Novel path: `/table-of-contents/`
- Chapter path: the WordPress permalink, `/YYYY/MM/DD/slug/` — for example
  `/2017/03/03/rw1-00/` or `/2026/10/06/interlude-cormeng-pt-2/`.

`novel` parses `.chapter-entry .body-web a` from the table of contents, in publication order.
Chapter numbers are 1-based positions in that list; `release_time` is the `YYYY-MM-DD` date from
the permalink. Duplicate links and links to other hosts are ignored.

`chapter` reads `#reader-content article.twi-article`, drops scripts, styles, iframes, noscript
blocks, empty paragraphs, and the trailing "Next Chapter" / "Previous Chapter" links, then returns
plain text with blank lines between paragraphs. Images, audio, and video embeds are not part of the
plain-text chapter.

Chapters that are still Patreon-exclusive show a paywall block instead of prose; the plugin returns
a clear error for those.

## Build

```sh
cargo build -p taishan-source-wanderinginn
```

The executable is `target/debug/taishan-source-wanderinginn`.

## Test

Unit tests cover path parsing, table-of-contents parsing, entity decoding, and chapter cleanup:

```sh
cargo test -p taishan-source-wanderinginn
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-wanderinginn -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"/table-of-contents/"}' \
  | target/debug/taishan-source-wanderinginn

echo '{"action":"chapter","path":"/2017/03/03/rw1-00/"}' \
  | target/debug/taishan-source-wanderinginn
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-wanderinginn plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#wanderinginn` into **Discover sources → Add a source
link**.
