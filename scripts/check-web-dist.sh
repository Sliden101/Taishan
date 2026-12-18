#!/usr/bin/env bash
# Verify the committed web-dist matches the layout produced by scripts/web-build-taishan.sh and
# carries the Cloudflare security headers. Runs without any build tooling so CI can check a
# stale bundle cheaply.
set -euo pipefail
cd "$(dirname "$0")/.."

dist=${1:-web-dist}
failures=0

fail() {
    echo "web-dist check: $*" >&2
    failures=$((failures + 1))
}

if [[ ! -f "$dist/index.html" ]]; then
    echo "web-dist check: $dist/index.html is missing" >&2
    exit 1
fi

# Everything the boot shell imports and the reader fetches at startup must be committed beside
# index.html. The app module loads kdf.wasm from a Worker, so it is required even though
# index.html does not name it directly.
for asset in app.js boot.js boot.css config.js kdf.wasm manifest.webmanifest; do
    [[ -f "$dist/$asset" ]] || fail "$dist/$asset is missing"
done

# index.html loads the shell directly and preloads the content-hashed app module and wasm. The
# hashes change on every rebuild, so resolve the literal references instead of guessing names.
app_refs=$(grep -oE 'app\.js\?v=[A-Za-z0-9_-]+' "$dist/index.html" | sort -u || true)
if [[ -z "$app_refs" ]]; then
    fail "$dist/index.html does not reference app.js?v=<digest>"
fi

wasm_refs=$(grep -oE 'app_bg\.[0-9a-f]+\.wasm(\.br)?' "$dist/index.html" | sort -u || true)
if [[ -z "$wasm_refs" ]]; then
    fail "$dist/index.html does not reference app_bg.<hash>.wasm"
fi

for asset in boot.js boot.css config.js manifest.webmanifest; do
    grep -qF "$asset" "$dist/index.html" || fail "$dist/index.html does not reference $asset"
done

if [[ -f "$dist/manifest.webmanifest" ]]; then
    python3 - "$dist/manifest.webmanifest" "$dist" <<'PY' || fail "$dist/manifest.webmanifest is not a deployable TWA manifest"
import json
import pathlib
import sys

manifest_path, dist = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
manifest = json.loads(manifest_path.read_text())
if manifest.get("scope") != "/" or manifest.get("start_url") != "/":
    raise SystemExit("scope and start_url must be /")
if manifest.get("display") != "standalone":
    raise SystemExit("display must be standalone")
icons = manifest.get("icons")
if not isinstance(icons, list) or not icons:
    raise SystemExit("icons must be a non-empty list")
for icon in icons:
    src = icon.get("src", "")
    if not src.startswith("/icons/") or not (dist / src.lstrip("/")).is_file():
        raise SystemExit(f"missing icon {src}")
PY
fi

for ref in $app_refs $wasm_refs; do
    asset=${ref%%\?*}
    [[ -f "$dist/$asset" ]] || fail "$dist/index.html references missing $asset"
    # A preload may point at the brotli sidecar; the decoded wasm has to ship next to it.
    if [[ $asset == *.wasm.br && ! -f "$dist/${asset%.br}" ]]; then
        fail "$dist/index.html preloads $asset but ${asset%.br} is missing"
    fi
done

# app.js carries the matching wasm URL; the hash it requests must be the one index.html
# preloads (either the .wasm or its .br sidecar), and the referenced wasm must ship beside it.
app_wasm_refs=$(grep -oE 'app_bg\.[0-9a-f]+\.wasm' "$dist/app.js" | sort -u || true)
if [[ -z "$app_wasm_refs" ]]; then
    fail "$dist/app.js does not reference app_bg.<hash>.wasm"
else
    for ref in $app_wasm_refs; do
        [[ -f "$dist/$ref" ]] || fail "$dist/app.js references missing $ref"
    done
    index_wasm_refs=$(sed -E 's/\.br$//' <<<"$wasm_refs" | sort -u)
    if [[ "$index_wasm_refs" != "$app_wasm_refs" ]]; then
        fail "$dist/app.js wasm refs ($app_wasm_refs) do not match $dist/index.html preloads ($index_wasm_refs)"
    fi
fi

# Only the current app wasm pair may ship. Stale content hashes are dead weight the shell never
# requests, so fail if the output directory accumulated one.
current_app_wasm=$(grep -ohE 'app_bg\.[0-9a-f]+\.wasm(\.br)?' \
    "$dist/index.html" "$dist/app.js" | sort -u || true)
for wasm in "$dist"/app_bg.*.wasm "$dist"/app_bg.*.wasm.br; do
    [[ -e "$wasm" ]] || continue
    name=${wasm##*/}
    if grep -qxF "$name" <<<"$current_app_wasm"; then
        continue
    fi
    # The uncompressed wasm ships beside a preloaded .br sidecar.
    if [[ $name != *.br && $(grep -qxF "$name.br" <<<"$current_app_wasm" && echo yes) ]]; then
        continue
    fi
    fail "$dist/$name is not referenced by index.html or app.js"
done

# web-dist/sources is part of the deployed bundle and may hold only the wasm artifacts the
# committed manifest names.
if [[ ! -d "$dist/sources" ]]; then
    fail "$dist/sources is missing"
else
    manifest=$dist/sources/plugins.min.json
    index=$dist/sources/index.json
    [[ -f "$manifest" ]] || fail "$manifest is missing"
    if [[ ! -f "$index" ]]; then
        fail "$index is missing"
    elif ! python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$index" 2>/dev/null; then
        fail "$index is not valid JSON"
    fi
    if [[ -f "$manifest" ]]; then
        source_refs=$(grep -oE '[^"/]+\.wasm' "$manifest" | sort -u || true)
        for ref in $source_refs; do
            [[ -f "$dist/sources/$ref" ]] ||
                fail "$dist/sources/$ref is referenced by plugins.min.json but missing"
        done
        for wasm in "$dist"/sources/*.wasm; do
            [[ -e "$wasm" ]] || continue
            name=${wasm##*/}
            grep -qxF "$name" <<<"$source_refs" ||
                fail "$dist/sources/$name is not referenced by plugins.min.json"
        done
    fi
fi

# Cloudflare Pages/Workers apply _headers verbatim. A bundle without the CSP and transport
# headers must never ship.
if [[ ! -f "$dist/_headers" ]]; then
    fail "$dist/_headers is missing"
else
    headers=$dist/_headers
    grep -qiE '^[[:space:]]*Content-Security-Policy:' "$headers" ||
        fail "$dist/_headers lacks a Content-Security-Policy header"
    grep -qiE '^[[:space:]]*Strict-Transport-Security:' "$headers" ||
        fail "$dist/_headers lacks a Strict-Transport-Security header"
    grep -qiE '^[[:space:]]*X-Content-Type-Options:[[:space:]]*nosniff' "$headers" ||
        fail "$dist/_headers lacks X-Content-Type-Options: nosniff"
    grep -qiE '^[[:space:]]*Referrer-Policy:' "$headers" ||
        fail "$dist/_headers lacks a Referrer-Policy header"
    grep -qiE 'frame-ancestors' "$headers" ||
        fail "$dist/_headers CSP lacks the frame-ancestors directive"
fi

# Once the Android identity exists it must be deployed with the bundle, not left only in web/.
if [[ -f web/.well-known/assetlinks.json ]]; then
    if [[ ! -f "$dist/.well-known/assetlinks.json" ]]; then
        fail "$dist/.well-known/assetlinks.json is stale; run scripts/update-web-dist.sh"
    elif ! cmp -s web/.well-known/assetlinks.json "$dist/.well-known/assetlinks.json"; then
        fail "$dist/.well-known/assetlinks.json is stale; run scripts/update-web-dist.sh"
    elif ! python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$dist/.well-known/assetlinks.json" 2>/dev/null; then
        fail "$dist/.well-known/assetlinks.json is not valid JSON"
    fi
fi

if ((failures > 0)); then
    echo "web-dist check: $failures problem(s) found; regenerate with scripts/update-web-dist.sh" >&2
    exit 1
fi

echo "web-dist check: $dist is complete"
