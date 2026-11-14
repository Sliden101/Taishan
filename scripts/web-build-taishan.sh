#!/usr/bin/env bash
# Build the Rune wasm reader and install the static page shell.
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/web
while (($#)); do
  case "$1" in
    --out) out=${2:?--out needs a directory}; shift 2 ;;
    *) break ;;
  esac
done
PATH="$HOME/.cargo/bin:$PATH" ../rune/scripts/web-build.sh taishan --out "$out" --no-html "$@"
mkdir -p "$out"
cp web/index.html web/config.js "$out"/
if [[ -d web/sources ]]; then
  rm -rf "$out/sources"
  cp -R web/sources "$out/sources"
fi
if [[ -d ../rune/crates/rune/assets/web ]]; then
  cp ../rune/crates/rune/assets/web/Inter-*.ttf "$out"/
fi
