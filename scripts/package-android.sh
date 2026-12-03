#!/usr/bin/env bash
# Build and verify the signed universal Android APK from the pinned shell project.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(scripts/package-version.sh)
code=$(python3 - "$version" <<'PY'
import sys
parts = [int(part) for part in sys.argv[1].split(".")]
if len(parts) != 3 or any(part < 0 or part >= 1000 for part in parts):
    raise SystemExit("version components must be below 1000 for the Android versionCode")
print(parts[0] * 1_000_000 + parts[1] * 1_000 + parts[2])
PY
)

: "${TAISHAN_ANDROID_KEYSTORE:?TAISHAN_ANDROID_KEYSTORE must point at the release keystore}"
: "${TAISHAN_ANDROID_KEYSTORE_PASSWORD:?TAISHAN_ANDROID_KEYSTORE_PASSWORD is required}"
: "${TAISHAN_ANDROID_KEY_ALIAS:?TAISHAN_ANDROID_KEY_ALIAS is required}"
: "${TAISHAN_ANDROID_KEY_PASSWORD:?TAISHAN_ANDROID_KEY_PASSWORD is required}"
: "${ANDROID_HOME:?ANDROID_HOME must point at the Android SDK}"
[[ -f "$TAISHAN_ANDROID_KEYSTORE" ]] || {
    echo "package-android: keystore not found: $TAISHAN_ANDROID_KEYSTORE" >&2
    exit 2
}
[[ -x android/gradlew ]] || {
    echo "package-android: android/gradlew is missing" >&2
    exit 2
}

gradle_args=(
    --no-daemon
    -p android
    :app:assembleRelease
    -PtaishanVersionName="$version"
    -PtaishanVersionCode="$code"
)
# NixOS cannot run AGP's prebuilt aapt2; point this at a patched copy when needed.
if [[ -n ${TAISHAN_AAPT2_OVERRIDE:-} ]]; then
    gradle_args+=("-Pandroid.aapt2FromMavenOverride=$TAISHAN_AAPT2_OVERRIDE")
fi
android/gradlew "${gradle_args[@]}"

apk="android/app/build/outputs/apk/release/app-release.apk"
[[ -f "$apk" ]] || {
    echo "package-android: Gradle did not produce $apk" >&2
    exit 1
}

tool() {
    local name=$1 candidate
    if [[ -n ${ANDROID_HOME:-} ]]; then
        while IFS= read -r candidate; do
            [[ -x $candidate ]] && { echo "$candidate"; return; }
        done < <(find "$ANDROID_HOME/build-tools" -name "$name" -type f 2>/dev/null | sort -Vr)
    fi
    command -v "$name"
}
apksigner=$(tool apksigner)
zipalign=$(tool zipalign)
[[ -n $apksigner && -n $zipalign ]] || {
    echo "package-android: apksigner and zipalign are required" >&2
    exit 2
}

verified=$(mktemp)
trap 'rm -f "$verified"' EXIT
bash "$apksigner" verify --verbose "$apk" | tee "$verified"
grep -Eq 'Verified using v[23] scheme[^:]*: true' "$verified"
"$zipalign" -c 4 "$apk"

mkdir -p dist
out="dist/taishan-$version-android-universal.apk"
cp "$apk" "$out"
if command -v sha256sum >/dev/null 2>&1; then
    (cd dist && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
else
    (cd dist && shasum -a 256 "$(basename "$out")" > "$(basename "$out").sha256")
fi
echo "$out"
