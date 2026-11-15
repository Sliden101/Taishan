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
# The custom domain caches app.js; hash the import so a new glue file cannot pair
# with a stale browser copy and an already-updated app_bg.wasm.
python3 - "$out/index.html" "$out/app.js" <<'PY'
import hashlib
import pathlib
import sys

index = pathlib.Path(sys.argv[1])
digest = hashlib.sha256(pathlib.Path(sys.argv[2]).read_bytes()).hexdigest()[:12]
index.write_text(index.read_text().replace("import('./app.js')", f"import('./app.js?v={digest}')"))
PY
if [[ -d web/sources ]]; then
  rm -rf "$out/sources"
  cp -R web/sources "$out/sources"
fi
if [[ -d ../rune/crates/rune/assets/web ]]; then
  cp ../rune/crates/rune/assets/web/Inter-*.ttf "$out"/
fi
