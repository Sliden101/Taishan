# Tensurafan source plugin

Native Rust Tensurafan source for Taishan.

- Site: <https://tensurafan.github.io>
- Volume list: `https://tensurafan.github.io/ln/volumes.json`
- Calls: popular, search, novel, chapter
- Test novel: <https://tensurafan.github.io/>

The site hosts one series, *That Time I Got Reincarnated as a Slime*, as a set of static HTML
volumes. Every volume file starts with the series title, credits and a table of contents followed
by that volume's full text.

## Build

```sh
cargo build -p taishan-source-tensurafan
```

The executable is `target/debug/taishan-source-tensurafan`.

## Test

Unit tests cover path parsing, term rendering, table-of-contents parsing, cover resolution and
chapter-text cleanup:

```sh
cargo test -p taishan-source-tensurafan
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-tensurafan -- --ignored
```

Direct protocol checks:

```sh
echo '{"action":"novel","path":"/"}' | target/debug/taishan-source-tensurafan

echo '{"action":"chapter","path":"/read/v6#prologue"}' \
  | target/debug/taishan-source-tensurafan
```

## Path conventions

- Novel path: `/`.
- Chapter path: `/read/<volume-id>#<anchor>`, for example `/read/v6#chapter-5`.
  - `<volume-id>` is the `id` field in `volumes.json` (`v6`, `v8_5`, `b1`, …).
  - `<anchor>` is the `id` the site puts on the section's title card and links to from the table of
    contents (`prologue`, `chapter-5`, `epilogue`, …).

Chapter numbers are assigned in reading order across the deduplicated volume list, starting at 1.

## Behaviour

- `popular` and `search` return the single series the site hosts; `search` matches words against
  the title, "Tensura" and the source name, and returns nothing when a word does not match.
  Both refuse pages above 1, matching the site's single-page layout.
- `novel` fetches every volume's table of contents with a `Range: bytes=0-23999` request. The site
  lists its in-progress volume against the previous volume's file, so the first entry for each file
  wins. Volume names prefix each chapter name, author and illustrator come from the credits block of
  the first volume, and the status is `Ongoing` while a volume reports progress below 100.
- `chapter` downloads the whole volume file, cuts from the section's title card to the next
  section's, and returns plain text:
  - one paragraph per block element, separated by a blank line;
  - the site's term spans are replaced with the default term wording, following the casing the
    site's template asks for;
  - footnote icons become `[note text]`;
  - scene-break ornaments become a `***` paragraph;
  - scripts, styles and site chrome (nav, header, footer) are dropped, and illustrations are not
    emitted because the app renders chapter text only.

Sections that contain nothing but images (the `manga` section in some volumes) return a clear
"has no readable text" error instead of an empty chapter.

The host is a plain GitHub Pages site, so no special headers are required. A blocked or changed
site still produces an explicit HTTP or parse error rather than an empty result.

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-tensurafan plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#tensurafan` into **Discover sources → Add a source
link**; Taishan adds the repository and installs the source. The bare
`http://127.0.0.1:8788/plugins.min.json` URL still works under *Advanced: repositories*.
