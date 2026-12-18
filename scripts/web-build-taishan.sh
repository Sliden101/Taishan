#!/usr/bin/env bash
# Build the Rune wasm reader and install the static page shell.
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/web
passthrough=()
while (($#)); do
  case "$1" in
    --out) out=${2:?--out needs a directory}; shift 2 ;;
    *) passthrough+=("$1"); shift ;;
  esac
done
set -- ${passthrough[@]+"${passthrough[@]}"}
opt=1
has_opt=0
for arg in "$@"; do
  [[ $arg == --dev ]] && opt=0
  [[ $arg == --opt ]] && has_opt=1
done
if [[ $opt == 1 ]]; then
  if ! command -v wasm-opt >/dev/null; then
    echo "wasm-opt is required for the optimized web build; enter nix-shell or install binaryen." >&2
    exit 2
  fi
  [[ $has_opt == 1 ]] || set -- "$@" --opt
fi
export CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-fat}
export CARGO_PROFILE_RELEASE_PANIC=${CARGO_PROFILE_RELEASE_PANIC:-abort}
# A generous ceiling makes runaway growth fail visibly instead of ratcheting the tab forever.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=--max-memory=268435456"
PATH="$HOME/.cargo/bin:$PATH" ../rune/scripts/web-build.sh taishan --out "$out" --no-html "$@"
mkdir -p "$out"
# The sign-in verifier gets its own tiny wasm module so Argon2's 64 MiB workspace grows a
# short-lived Worker's memory, never the reader's main wasm heap.
PATH="$HOME/.cargo/bin:$PATH" cargo build -p taishan-kdf --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/taishan_kdf.wasm "$out/kdf.wasm"
cp web/index.html "$out"/
cp web/manifest.webmanifest "$out"/
cp web/boot.css web/boot.js web/config.js "$out"/
if [[ -d web/icons ]]; then
  rm -rf "$out/icons"
  cp -R web/icons "$out/icons"
fi
if [[ -f web/_headers ]]; then
  cp web/_headers "$out"/
fi
if [[ -d web/.well-known ]]; then
  rm -rf "$out/.well-known"
  cp -R web/.well-known "$out/.well-known"
fi
# Version the wasm by content, rewrite the app version in boot.js, and preload the exact pair the
# page will use. Only the current hashed wasm and its brotli sidecar are kept; stale hashes are
# pruned so the output directory holds just what the committed shell references.
python3 - "$out/index.html" "$out/app.js" "$out/app_bg.wasm" web/config.js "$out/boot.js" <<'PY'
import hashlib
import pathlib
import re
import shutil
import subprocess
import sys

index = pathlib.Path(sys.argv[1])
app = pathlib.Path(sys.argv[2])
wasm = pathlib.Path(sys.argv[3])
config_path = pathlib.Path(sys.argv[4])
boot = pathlib.Path(sys.argv[5])

wasm_digest = hashlib.sha256(wasm.read_bytes()).hexdigest()[:16]
hashed_wasm = wasm.with_name(f"app_bg.{wasm_digest}.wasm")
wasm.rename(hashed_wasm)
if shutil.which("brotli"):
    subprocess.run(
        ["brotli", "-q", "11", "-f", str(hashed_wasm), "-o", str(hashed_wasm) + ".br"],
        check=True,
    )

app_text = app.read_text().replace("app_bg.wasm", hashed_wasm.name)
app.write_text(app_text)
app_digest = hashlib.sha256(app.read_bytes()).hexdigest()[:12]

config = config_path.read_text()
sync = re.search(r'syncUrl\s*:\s*"([^"]+)"', config)
compressed = hashed_wasm.with_name(hashed_wasm.name + ".br")
preload_wasm = compressed if compressed.exists() else hashed_wasm
preload_bytes = preload_wasm.stat().st_size
preload = [
    f'<link rel="modulepreload" href="./app.js?v={app_digest}">',
    f'<link rel="preload" href="./{preload_wasm.name}" as="fetch" type="application/wasm" data-wasm-bytes="{preload_bytes}" data-wasm-decoded-bytes="{hashed_wasm.stat().st_size}" crossorigin="anonymous">',
]
if sync:
    preload.append(f'<link rel="preconnect" href="{sync.group(1)}" crossorigin>')

boot_text = boot.read_text()
boot.write_text(
    boot_text.replace("import('./app.js')", f"import('./app.js?v={app_digest}')")
)

html = index.read_text()
html = html.replace("  <!-- TAISHAN_PRELOAD -->", "\n".join(f"  {line}" for line in preload))
index.write_text(html)
keep_wasm = {hashed_wasm.name, hashed_wasm.name + ".br"}
for stale in wasm.parent.glob("app_bg.*.wasm*"):
    if (
        re.fullmatch(r"app_bg\.[0-9a-f]+\.wasm(\.br)?", stale.name)
        and stale.name not in keep_wasm
    ):
        stale.unlink()
print(f"wasm {hashed_wasm.name} ({wasm_digest}), app.js?v={app_digest}")
PY
if [[ -d web/sources ]]; then
  rm -rf "$out/sources"
  cp -R web/sources "$out/sources"
fi
if [[ -f assets/fonts/Literata.ttf ]]; then
  cp assets/fonts/Literata.ttf "$out"/
fi
if [[ -d ../rune/crates/rune/assets/web ]]; then
  cp ../rune/crates/rune/assets/web/Inter-*.ttf "$out"/
fi
if compgen -G "$out/Inter-*.ttf" >/dev/null || compgen -G "$out/Literata*.ttf" >/dev/null; then
  python3 scripts/subset-web-fonts.py "$out"
fi
