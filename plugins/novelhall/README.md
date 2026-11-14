# Novel Hall source plugin

Native Rust Novel Hall source for Taishan.

- Site: <https://www.novelhall.com>
- Calls: popular, search, novel, chapter
- Test novel: <https://www.novelhall.com/counterfeit-hero-36631/>

## Path conventions

Paths keep Novel Hall's root-relative URLs so they stay readable in Taishan's database:

- Novel: `/counterfeit-hero-36631/`
- Chapter: `/counterfeit-hero-36631/16243801.html`

Absolute `https://www.novelhall.com/...` URLs are accepted too. The plugin prefixes relative
paths with the site origin before every request.

Popular pages are `/all2022-{page}.html` and show 100 novels per page. Search uses
`/index.php?s=so&module=book&keyword={query}&page={page}`. A novel page contains the full chapter
catalog in `#morelist`, so chapter pagination (`Source::page`) is not used.

## Build

```sh
cargo build -p taishan-source-novelhall
```

The executable is `target/debug/taishan-source-novelhall`.

## Test

Offline unit tests cover path parsing, listing/search parsing, novel metadata, chapter numbering,
and chapter HTML cleanup:

```sh
cargo test -p taishan-source-novelhall
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-novelhall -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' | target/debug/taishan-source-novelhall

echo '{"action":"search","query":"counterfeit","page":1}' | target/debug/taishan-source-novelhall

echo '{"action":"novel","path":"/counterfeit-hero-36631/"}' | target/debug/taishan-source-novelhall

echo '{"action":"chapter","path":"/counterfeit-hero-36631/16243801.html"}' \
  | target/debug/taishan-source-novelhall
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-novelhall plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#novelhall` into **Discover sources → Add a source
link**; Taishan adds the repository and installs the source.

## Notes

- Popular and search rows do not expose covers; those results return no cover. Novel pages return
  the `og:image` cover.
- Chapter pages place the whole body in `#htmlContent` and separate paragraphs with `<br>` tags.
  The plugin removes scripts/styles and emits one blank line between paragraphs.
- The site redirects `novelhall.com` to `www.novelhall.com`; the plugin requests the `www` origin
  directly.
- Requests set an explicit `Accept-Encoding: gzip` header. Cloudflare challenges the implicit
  `accept-encoding` header that the native HTTP client adds, but accepts the explicit one.
- If Cloudflare still returns a "Just a moment..." interstitial, the plugin detects it and returns
  a clear error instead of parsing the challenge page as a novel.
- The offline parser tests use the same markup shapes as the real popular, search, novel, and
  chapter pages.
