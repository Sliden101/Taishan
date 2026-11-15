#!/usr/bin/env bash
# Prepare the Rune checkout that Taishan's path dependency expects at ../rune.
#
# Taishan pins Rune to the upstream commit its local checkout was based on and applies the
# touch-fling fix kept in `patches/`. CI uses the same pair so the published web reader has the
# scrolling behavior as the local build.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${RUNE_DIR:-$(dirname "$root")/rune}"
base=3cbc9eb53c7aedac2800fa4e6ee9fa1df78b8f0b
patch="$root/patches/rune-touch-fling.patch"

if [[ ! -d "$dest/.git" ]]; then
    git clone --filter=blob:none https://github.com/anomalyco/rune.git "$dest"
fi
git -C "$dest" fetch --filter=blob:none origin
git -C "$dest" checkout --force --detach "$base"

if git -C "$dest" apply --check "$patch"; then
    git -C "$dest" apply "$patch"
elif git -C "$dest" apply --reverse --check "$patch"; then
    : # A cached checkout already has the patch.
else
    echo "The touch-fling patch does not apply to Rune $base." >&2
    exit 1
fi

printf 'Rune ready at %s (%s plus touch-fling patch)\n' "$dest" "$base"
