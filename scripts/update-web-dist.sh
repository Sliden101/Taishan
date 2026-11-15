#!/usr/bin/env bash
# Rebuild the static reader that Cloudflare Pages serves from web-dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/web-build-taishan.sh --out web-dist
