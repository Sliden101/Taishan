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
for asset in app.js boot.js boot.css config.js kdf.wasm; do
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

for asset in boot.js boot.css config.js; do
    grep -qF "$asset" "$dist/index.html" || fail "$dist/index.html does not reference $asset"
done

for ref in $app_refs $wasm_refs; do
    asset=${ref%%\?*}
    [[ -f "$dist/$asset" ]] || fail "$dist/index.html references missing $asset"
    # A preload may point at the brotli sidecar; the decoded wasm has to ship next to it.
    if [[ $asset == *.wasm.br && ! -f "$dist/${asset%.br}" ]]; then
        fail "$dist/index.html preloads $asset but ${asset%.br} is missing"
    fi
done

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

if ((failures > 0)); then
    echo "web-dist check: $failures problem(s) found; regenerate with scripts/update-web-dist.sh" >&2
    exit 1
fi

echo "web-dist check: $dist is complete"
