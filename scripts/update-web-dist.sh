#!/usr/bin/env bash
# Rebuild the static reader that Cloudflare Pages serves from web-dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/build-web-sources.py
scripts/web-build-taishan.sh --out web-dist
