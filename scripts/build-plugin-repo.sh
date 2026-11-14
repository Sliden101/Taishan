#!/usr/bin/env bash
# Build the native Linux plugin executables used by plugin-repo/plugins.min.json.
set -euo pipefail
cd "$(dirname "$0")/.."
plugins=(
  asurascans royalroad scribblehub novelbin novelbuddy novelhall novelhi
  wanderinginn skythewood tensurafan asianhobbyist
)
for name in "${plugins[@]}"; do
  cargo build --release -p "taishan-source-$name"
  cp "target/release/taishan-source-$name" plugin-repo/
done
