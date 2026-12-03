#!/usr/bin/env bash
# Build the native reader, sync server, and source plugins into a portable archive.
set -euo pipefail
cd "$(dirname "$0")/.."

case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
        exe=.exe
        # A portable Windows archive must not depend on the Visual C++ redistributable.
        export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"
        ;;
    *) exe= ;;
esac
name=${1:-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)}
version=$(scripts/package-version.sh)
plugins=$(python3 -c 'import json; print(" ".join(json.load(open("release.json"))["plugins"]))')
staging="dist/taishan-$version-$name"
archive="dist/taishan-$version-$name"
rm -rf "$staging"
mkdir -p "$staging/sources"

cargo build --release -p taishan --bin taishan --bin taishan-sync
for plugin in $plugins; do
    cargo build --release -p "taishan-source-$plugin"
done

cp "target/release/taishan$exe" "$staging/"
cp "target/release/taishan-sync$exe" "$staging/"
for plugin in $plugins; do
    cp "target/release/taishan-source-$plugin$exe" "$staging/sources/"
done
cp README.md LICENSE "$staging/"
cp docs/INSTALL.md "$staging/INSTALL.md"

"$staging/taishan$exe" --version
"$staging/taishan$exe" --list-scenes >/dev/null

if [[ "$exe" == ".exe" ]]; then
    (cd dist && 7z a "taishan-$version-$name.zip" "taishan-$version-$name" >/dev/null)
    artifact="$archive.zip"
else
    tar -czf "$archive.tar.gz" -C dist "taishan-$version-$name"
    artifact="$archive.tar.gz"
fi
if command -v sha256sum >/dev/null 2>&1; then
    (cd dist && sha256sum "$(basename "$artifact")" > "$(basename "$artifact").sha256")
else
    (cd dist && shasum -a 256 "$(basename "$artifact")" > "$(basename "$artifact").sha256")
fi
echo "$artifact"
