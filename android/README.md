# Android shell

The Android release is a Trusted Web Activity around `https://taishan.barei.cc/`. It contains no
copy of the web reader: the deployed reader, accounts, shelf, and progress stay on the web origin.

## Toolchain

- Gradle 8.13 (wrapper committed with its distribution SHA-256)
- Android Gradle plugin 8.13.2
- Android Browser Helper 2.8.0
- Dependency lockfile at `app/gradle.lockfile`; update it intentionally with
  `:app:dependencies --write-locks`
- JDK 17
- `compileSdk` / `targetSdk` 36, `minSdk` 26

The package ID, label, launch URL, scope, SDK levels, and Digital Asset Links path live in
[`../release.json`](../release.json). `scripts/package-android.sh` supplies the version name/code
and checks that the APK is signed, v2-or-newer, and zip-aligned. It refuses to build without the
release keystore and passwords, so a debug or unsigned APK can never be published by accident.

## Build

```sh
export ANDROID_HOME=/path/to/android-sdk
export TAISHAN_ANDROID_KEYSTORE=/secure/release.keystore
export TAISHAN_ANDROID_KEYSTORE_PASSWORD=...
export TAISHAN_ANDROID_KEY_ALIAS=taishan
export TAISHAN_ANDROID_KEY_PASSWORD=...
scripts/package-android.sh
```

On NixOS, AGP's prebuilt `aapt2` needs a NixOS-compatible interpreter. Patch a copy and point the
build at it:

```sh
glibc=$(nix eval --raw nixpkgs#glibc)
nix-shell -p patchelf --run \
  "patchelf --set-interpreter '$glibc/lib/ld-linux-x86-64.so.2' /tmp/aapt2"
export TAISHAN_AAPT2_OVERRIDE=/tmp/aapt2
```

`android.aapt2FromMavenOverride` must point at an executable named `aapt2`; AGP also looks for
that name in the executable's directory, so `TAISHAN_AAPT2_OVERRIDE=/tmp/aapt2` is the supported
shape.

## Identity

The release keystore is stored outside the repository and supplied as GitHub secrets. After it
exists, record its public certificate fingerprint and deploy the Digital Asset Links document:

```sh
TAISHAN_ANDROID_KEYSTORE_PASSWORD=... \
  scripts/android-identity.sh /path/to/release.keystore --alias taishan
scripts/update-web-dist.sh
```

Use `--add` during a key rotation to keep the old fingerprint until installed apps have updated.
Without the deployed document, Android may show the address bar instead of a full-screen reader;
the app still opens.
