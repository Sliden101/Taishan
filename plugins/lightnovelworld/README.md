# Light Novel World source plugin

Native Rust Light Novel World source for Taishan.

- Site: <https://lightnovelworld.org>
- Calls: popular, search, novel, chapter, page
- Test novel: <https://lightnovelworld.org/novel/shadow-slave/>

The site mixes server-rendered HTML with a JSON API, so the plugin does the same:

| Call | Transport | Source |
| --- | --- | --- |
| popular | HTML | `/advanced-search/?order=desc&page=N` |
| search | JSON | `/api/search/?q=<query>&search_type=title` |
| novel metadata | HTML | `/novel/<slug>/` |
| chapter list | JSON | `/api/novel/<slug>/chapters/?limit=500&offset=N` |
| chapter list pages | HTML | `/novel/<slug>/chapters/?page=N` |
| chapter text | HTML | `/novel/<slug>/chapter/<number>/` |

The chapter API is offset-paginated. `novel` reads `total_chapters` from the first response and
walks every 500-chapter offset so the returned list is complete. `page` exposes the site's HTML
chapter-list pagination for hosts that prefer loading the list one page at a time.

## Path conventions

- Novel: `novel/<slug>/` (for example `novel/shadow-slave/`)
- Chapter: `novel/<slug>/chapter/<number>/` (for example `novel/shadow-slave/chapter/1/`)

Full site URLs and paths with a trailing query string or fragment are accepted and normalised to
the shapes above. Chapter numbers may be fractional (`1.5`).

## Build

```sh
cargo build -p taishan-source-lightnovelworld
```

The executable is `target/debug/taishan-source-lightnovelworld`.

## Test

Offline tests cover path parsing, request URL building, chapter offset planning, advanced-search
card parsing, novel metadata, chapter-list JSON and HTML parsing, chapter text cleanup, and the
shutdown/Cloudflare diagnostics:

```sh
cargo test -p taishan-source-lightnovelworld
```

The live network test is ignored by default:

```sh
cargo test -p taishan-source-lightnovelworld -- --ignored
```

It performs a real request for `novel/shadow-slave/` and either verifies a parsed chapter list or
prints the plugin's availability diagnosis.

Direct protocol checks:

```sh
echo '{"action":"popular","page":1}' \
  | target/debug/taishan-source-lightnovelworld

echo '{"action":"novel","path":"novel/shadow-slave/"}' \
  | target/debug/taishan-source-lightnovelworld

echo '{"action":"chapter","path":"novel/shadow-slave/chapter/1/"}' \
  | target/debug/taishan-source-lightnovelworld

echo '{"action":"page","path":"novel/shadow-slave/","page_id":"2"}' \
  | target/debug/taishan-source-lightnovelworld
```

## Install locally

Copy the binary into `plugin-repo/`, serve that folder, and add its manifest in Taishan's
**Discover sources** screen:

```sh
cp target/debug/taishan-source-lightnovelworld plugin-repo/
python3 -m http.server 8788 -d plugin-repo
```

Paste `http://127.0.0.1:8788/plugins.min.json#lightnovelworld` into **Discover sources → Add a
source link**; Taishan adds the repository and installs the source. The bare
`http://127.0.0.1:8788/plugins.min.json` URL still works under *Advanced: repositories*.

## Live status

Light Novel World shut down and merged into <https://chikari.moe>; on 2026-11-15 every URL under
`lightnovelworld.org`, including the JSON API, answered with a 200 shutdown notice. The plugin
detects that page (and Cloudflare interstitials) and returns
`Light Novel World is unavailable: the site has shut down and moved to chikari.moe` instead of
silently reporting an empty result. Parsers are exercised with offline fixtures taken from
archived Light Novel World markup and the API shape used by the upstream plugin.
