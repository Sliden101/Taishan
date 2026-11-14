# Skythewood Translations source plugin

Native Rust Skythewood Translations source for Taishan.

- Plugin id: `skythewoodtranslations`
- Site: <https://skythewood.blogspot.com>
- Index: <https://skythewood.blogspot.com/p/done.html>
- Calls: popular, search, novel, chapter
- Test novel: <https://skythewood.blogspot.com/p/gate-thus-jsdf-fought-there-author.html>

## Paths

Paths are site-absolute page paths, without the host:

- Novel: `/p/<page>.html`, for example `/p/gate-thus-jsdf-fought-there-author.html`
- Chapter: `/<year>/<month>/<post>.html`, for example `/2015/10/GJ10.html`
- Chapter anchor: `/2016/12/YJ15.html#YS_V1_afterwords`, used when one post hosts several
  chapters (the fragment keeps the entries distinct and is ignored when fetching)

Both absolute Skythewood URLs (`http` or `https`, `skythewood.blogspot.com`, the old
`skythewood.blogspot.sg` host, or `skythewood.blogspot.com.au`) and site-absolute paths are
accepted on input. Requests always go to `https://skythewood.blogspot.com`; query strings are
dropped, and fragments are kept only on chapter links.

Popular and search read the single "Done/Dropped" project page, so page 2 and later return an empty
list. The index only exposes projects linked from `/p/` pages; the site links a few novels from
dated posts instead, and those are not listed. Search matches both the English and Japanese titles
shown for a project.

Novel pages group chapters under `Volume ...` headings. Chapter names are prefixed with the current
volume (`Volume 1 - Chapter 2`), matching the order on the page. `chapter_number` is set when the
link text contains a number (`Chapter 12`, `1 of 5`); prologues, interludes, and afterwords leave it
unset. Covers come from the first image in the post body for novels and from the image that precedes
a project link on the index page.

Chapter text is plain text, one paragraph per blank line. Blogger wraps nearly every line in a
`<div>` and uses `<br>` for spacing, so the extractor treats block elements and `<br>` as paragraph
breaks, collapses hard wraps inside a paragraph, and drops scripts, styles, embedded widgets, and
the "Main Page | Next Chapter" footer links.

## Build

```sh
cargo build -p taishan-source-skythewood
```

The executable is `target/debug/taishan-source-skythewood`.

## Test

Offline tests cover path parsing, the project index, novel metadata and volume chapters, metadata
lines, chapter paragraph extraction, and chapter-number parsing:

```sh
cargo test -p taishan-source-skythewood
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-skythewood -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' \
  | target/debug/taishan-source-skythewood

echo '{"action":"novel","path":"/p/gate-thus-jsdf-fought-there-author.html"}' \
  | target/debug/taishan-source-skythewood

echo '{"action":"chapter","path":"/2015/10/GJ10.html"}' \
  | target/debug/taishan-source-skythewood
```

Blogger serves these pages without a login. If a page layout changes, the parser returns a clear
error (`... has no post body` or `... has no readable text`) instead of empty data.
