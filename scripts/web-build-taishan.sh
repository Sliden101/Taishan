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
opt=1
for arg in "$@"; do
  [[ $arg == --dev || $arg == --opt ]] && opt=0
done
if [[ $opt == 1 ]]; then
  if ! command -v wasm-opt >/dev/null; then
    echo "wasm-opt is required for the optimized web build; enter nix-shell or install binaryen." >&2
    exit 2
  fi
  set -- "$@" --opt
fi
PATH="$HOME/.cargo/bin:$PATH" ../rune/scripts/web-build.sh taishan --out "$out" --no-html "$@"
mkdir -p "$out"
# The sign-in verifier gets its own tiny wasm module so Argon2's 64 MiB workspace grows a
# short-lived Worker's memory, never the reader's main wasm heap.
PATH="$HOME/.cargo/bin:$PATH" cargo build -p taishan-kdf --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/taishan_kdf.wasm "$out/kdf.wasm"
cp web/index.html "$out"/
if [[ -f web/_headers ]]; then
  cp web/_headers "$out"/
fi
# Version the wasm by content, inline the runtime config, and preload the exact pair the page
# will use. Old hashed wasm files stay beside the new one so a page with a stale app.js can still
# load its matching module.
python3 - "$out/index.html" "$out/app.js" "$out/app_bg.wasm" web/config.js <<'PY'
import hashlib
import pathlib
import re
import sys

index = pathlib.Path(sys.argv[1])
app = pathlib.Path(sys.argv[2])
wasm = pathlib.Path(sys.argv[3])
config_path = pathlib.Path(sys.argv[4])

wasm_digest = hashlib.sha256(wasm.read_bytes()).hexdigest()[:16]
hashed_wasm = wasm.with_name(f"app_bg.{wasm_digest}.wasm")
wasm.rename(hashed_wasm)

app_text = app.read_text().replace("app_bg.wasm", hashed_wasm.name)
app.write_text(app_text)
app_digest = hashlib.sha256(app.read_bytes()).hexdigest()[:12]

config = config_path.read_text()
sync = re.search(r'syncUrl\s*:\s*"([^"]+)"', config)
preload = [
    f'<link rel="modulepreload" href="./app.js?v={app_digest}">',
    f'<link rel="preload" href="./{hashed_wasm.name}" as="fetch" type="application/wasm" data-wasm-bytes="{hashed_wasm.stat().st_size}" crossorigin="anonymous">',
]
if sync:
    preload.append(f'<link rel="preconnect" href="{sync.group(1)}" crossorigin>')

html = index.read_text()
html = html.replace("  <!-- TAISHAN_PRELOAD -->", "\n".join(f"  {line}" for line in preload))
html = html.replace("  <!-- TAISHAN_CONFIG -->", f"  <script>\n{config}</script>")
html = html.replace("import('./app.js')", f"import('./app.js?v={app_digest}')")
index.write_text(html)
print(f"wasm {hashed_wasm.name} ({wasm_digest}), app.js?v={app_digest}")
PY
rm -f "$out/config.js"
if [[ -d web/sources ]]; then
  rm -rf "$out/sources"
  cp -R web/sources "$out/sources"
fi
if [[ -d ../rune/crates/rune/assets/web ]]; then
  cp ../rune/crates/rune/assets/web/Inter-*.ttf "$out"/
fi
