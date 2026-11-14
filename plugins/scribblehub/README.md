# Scribble Hub source plugin

Native Rust Scribble Hub source for Taishan.

- Site: <https://www.scribblehub.com>
- Calls: popular, search, novel, chapter
- Test novel: <https://www.scribblehub.com/series/413997/the-young-master-in-the-shadows/>

Scribble Hub is a WordPress site. The plugin uses ordinary HTML pages:

- Popular: `series-finder/?sf=1&sort=pageviews&order=desc&pg=<page>`
- Latest: `latest-series/?pg=<page>`
- Search: `series-finder/?sf=1&sh=<query>&pg=<page>`
- Full chapter list: `<series path>?toc=-1` (a single page request, no POST needed)
- Chapter text: the `div.chp_raw` block on the chapter page

## Paths

Novel paths keep the site's series shape, relative to `https://www.scribblehub.com/`:

```
series/<series-id>/<slug>/
```

Chapter paths keep the site's read shape:

```
read/<series-id>-<slug>/chapter/<chapter-id>/
```

Both forms may also be supplied as absolute `https://www.scribblehub.com/...` URLs; the plugin
normalizes either. Chapter numbers come from the table of contents `order` attribute (the same
value the upstream plugin uses), and `chapter_number` is preserved as a float.

## Build

```sh
cargo build -p taishan-source-scribblehub
```

The executable is `target/debug/taishan-source-scribblehub`.

## Test

Unit tests cover path parsing, search result parsing, novel metadata, table-of-contents parsing,
release-time conversion, and chapter HTML cleanup:

```sh
cargo test -p taishan-source-scribblehub
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-scribblehub -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"series/413997/the-young-master-in-the-shadows/"}' \
  | target/debug/taishan-source-scribblehub

echo '{"action":"chapter","path":"read/413997-the-young-master-in-the-shadows/chapter/414024/"}' \
  | target/debug/taishan-source-scribblehub
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-scribblehub plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#scribblehub` into **Discover sources → Add a source
link**; Taishan adds the repository and installs the source. The bare
`http://127.0.0.1:8788/plugins.min.json` URL still works under *Advanced: repositories*.

## Known limitations

Scribble Hub sits behind Cloudflare. Series listings and series pages are reachable with desktop
browser headers, but `read/` chapter pages are frequently challenged for non-browser clients and
may return HTTP 403 or an empty challenge page. The plugin detects the challenge and returns a
clear error; chapter parsing itself reads the standard `div.chp_raw` markup. If a chapter request
is blocked, open the series in a browser (or use a host that already has clearance) and retry.
