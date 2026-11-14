# Asian Hobbyist source plugin

Native Rust Asian Hobbyist source for Taishan.

- Site: <https://www.asianhobbyist.com>
- Calls: popular (latest updates and weekly ranking), search, novel, chapter
- Test novel: <https://www.asianhobbyist.com/series/kampfer/>
- Test chapter: <https://www.asianhobbyist.com/kampfer/kampfer-2/>

## Path conventions

- Series paths are the site path without the host: `/series/kampfer/`.
- Chapter paths are the full site path of the chapter page, for example
  `/kampfer/kampfer-2/`. The first segment is the site's chapter folder and is not always the
  series slug, so chapters are never rebuilt from the series path.
- Covers keep the CDN host the page uses (`cdn.novelupdates.com` stays as is); old
  `http://asianhobbyist.com/...` covers are rewritten to the `https://www.asianhobbyist.com` host and
  the theme's `/assets/images/404.jpg` placeholder becomes no cover.

## What is parsed

- **popular** (`latest`) reads `<ul class="series">` on the home page and on `/page/N/`.
- **popular** (not `latest`) reads the server-rendered weekly table on `/ranking/`.
- **novel** reads `.background img` (cover), `h1.entry-title`, `.description` (author, illustrator,
  status, genres and synopsis) and the `.tableBody .row` release list. Chapter numbers come from
  `Ch.`/`Chapter` in the release label, so `Vol. 9.5 Ch. 3` is chapter 3.
- **chapter** reads `.entry-content` and keeps the innermost paragraph blocks. Scripts, `.code-block`
  ad/donation blocks, `#vuukle*` widgets and ad `iframes`/`forms` are dropped, and paragraphs are
  separated by blank lines.
- **search** uses the WordPress REST series controller
  (`/?rest_route=/wp/v2/series&search=...&per_page=100&page=N`). The theme's own search box posts to
  `wp-admin/admin-ajax.php`, which Taishan's HTTP helper cannot do because it only issues GETs; the
  REST route returns the same series records (title, permalink, cover) without the AJAX token.
  `/wp-json/` itself is blocked by Cloudflare, so the `?rest_route=` form is used.

## Build

```sh
cargo build -p taishan-source-asianhobbyist
```

The executable is `target/debug/taishan-source-asianhobbyist`.

## Test

Offline tests cover path parsing, cover normalization, chapter numbering, series details, chapter
cleanup, the popular/ranking lists and the search payload:

```sh
cargo test -p taishan-source-asianhobbyist
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-asianhobbyist -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1,"latest":true}' | target/debug/taishan-source-asianhobbyist
echo '{"action":"popular","page":1,"latest":false}' | target/debug/taishan-source-asianhobbyist
echo '{"action":"search","query":"duke","page":1}' | target/debug/taishan-source-asianhobbyist
echo '{"action":"novel","path":"/series/kampfer/"}' | target/debug/taishan-source-asianhobbyist
echo '{"action":"chapter","path":"/kampfer/kampfer-2/"}' | target/debug/taishan-source-asianhobbyist
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-asianhobbyist plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#asianhobbyist` into **Discover sources → Add a source
link**.
