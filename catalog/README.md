# Curated source index

The official discovery index is a static JSON document served from Cloudflare Pages. It lists
source links and editorial metadata; it does not contain binaries and is not a repository
manifest.

## Input

`curated.json` is the reviewed input. Each entry needs an `id` and a source `link`. The generator
fills `name`, `site`, `lang`, `version`, and `platforms` from the linked manifest when they are
omitted, and always takes the version and platform snapshot from the manifest.

```json
{
  "schema": "taishan.sources.v1",
  "updated_at": "2026-11-13T22:00:00Z",
  "sources": [
    {
      "id": "example",
      "link": "https://example.com/plugins.min.json#example",
      "description": "What this source is for.",
      "tags": ["manga"]
    }
  ]
}
```

## Build and validate

```sh
cargo run -p taishan --bin taishan-catalog -- build \
  --input catalog/curated.json \
  --out catalog/public
cargo run -p taishan --bin taishan-catalog -- check \
  --index catalog/public/sources.min.json
```

The validator rejects duplicate IDs or links, non-HTTPS links, localhost and `file://` links,
missing plugin IDs, ABIs other than `1`, missing platform binaries, and missing or non-HTTPS
binary URLs. Official entries must publish `linux-x86_64`, `macos-aarch64`, and `windows-x86_64`
binaries.

`catalog/public/sources.json` is the review artifact; `sources.min.json` is the compact file served
to readers. `_headers` sets the JSON content type and a short cache lifetime.

## Deploy with Wrangler

The `taishan-sources` Pages project is separate from the sync Worker and D1 database. Create the
project once in the Cloudflare dashboard (Workers & Pages → Create → Pages → Direct Upload) or
through the Pages API. Do not run `wrangler pages project create` from `worker/`: recent Wrangler
versions can delegate that command to a Workers deployment and pick up `worker/wrangler.jsonc`.

`catalog/wrangler.jsonc` points Pages at the generated `public/` directory. From the repository
root, inside the Nix shell on NixOS:

```sh
nix-shell --run 'cd worker && pnpm run catalog:deploy'
```

The script builds, validates, deploys, and then fetches the production index with
`catalog:smoke` to check the served schema and links. GitHub Actions does not deploy this Pages
project; run the command above from `worker/` with the Cloudflare credentials in the environment.
Preview deployments use:

```sh
nix-shell --run 'cd worker && pnpm run catalog:deploy:preview'
```

`catalog/wrangler.jsonc` must stay in `catalog/`; Pages rejects a custom path for its configuration
file. The production URL is `https://taishan-sources.pages.dev/sources.min.json`. The app ships
that URL as its default and accepts `TAISHAN_INDEX_URL` as an override for a self-hosted or local
index.

Run the deployed smoke check on its own with:

```sh
nix-shell --run 'cd worker && pnpm run catalog:smoke'
```

## Current catalog

The checked-in catalog is empty. A non-empty official index requires publicly reachable manifests
with Linux, macOS, and Windows binaries. Add sources only after that release path exists. A Pages
deployment means the artifact passed validation; it is not a security audit of the native code.
