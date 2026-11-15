#!/usr/bin/env bash
# Build the native reader, sync server, and source plugins into a portable archive.
set -euo pipefail
cd "$(dirname "$0")/.."

case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) exe=.exe ;;
    *) exe= ;;
esac
name=${1:-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)}
plugins=(
    asurascans royalroad scribblehub novelbin novelbuddy novelhall novelhi
    wanderinginn skythewood tensurafan asianhobbyist
)
staging="dist/taishan-$name"
rm -rf "$staging"
mkdir -p "$staging/sources"

cargo build --release -p taishan --bin taishan --bin taishan-sync
for plugin in "${plugins[@]}"; do
    cargo build --release -p "taishan-source-$plugin"
done

cp "target/release/taishan$exe" "$staging/"
cp "target/release/taishan-sync$exe" "$staging/"
for plugin in "${plugins[@]}"; do
    cp "target/release/taishan-source-$plugin$exe" "$staging/sources/"
done
cp README.md LICENSE "$staging/"

if [[ "$exe" == ".exe" ]]; then
    (cd dist && 7z a "taishan-$name.zip" "taishan-$name" >/dev/null)
    echo "dist/taishan-$name.zip"
else
    tar -czf "dist/taishan-$name.tar.gz" -C dist "taishan-$name"
    echo "dist/taishan-$name.tar.gz"
fi
