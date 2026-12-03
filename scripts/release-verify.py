#!/usr/bin/env python3
"""Verify the release contract over the exact files that will be published.

Usage:
    scripts/release-verify.py --artifacts dist --version 0.1.0 [--android-tools DIR]

The caller runs this after packaging and before uploading anything. It never edits artifacts and
never skips a check because a tool is missing; every failure is reported and the exit code is 1.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from dataclasses import dataclass
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
CONTRACT = ROOT / "release.json"
PLATFORMS = {
    "windows-x86_64": ("zip", ".exe"),
    "linux-x86_64": ("tar.gz", ""),
    "macos-aarch64": ("tar.gz", ""),
}


@dataclass(frozen=True)
class Contract:
    plugins: tuple[str, ...]
    scenes: tuple[str, ...]
    android: dict[str, object]


class Failures:
    def __init__(self) -> None:
        self.items: list[str] = []

    def add(self, message: str) -> None:
        self.items.append(message)

    def finish(self, label: str) -> int:
        if not self.items:
            print(f"{label}: release contract is complete")
            return 0
        for item in self.items:
            print(f"{label}: {item}", file=sys.stderr)
        print(
            f"{label}: {len(self.items)} problem(s) found; nothing may be published",
            file=sys.stderr,
        )
        return 1


def load_contract(path: Path) -> Contract:
    data = json.loads(path.read_text())
    return Contract(
        plugins=tuple(data["plugins"]),
        scenes=tuple(data["native_scenes"]),
        android=dict(data["android"]),
    )


def expected_assets(version: str) -> list[str]:
    assets = []
    for platform, (extension, _) in PLATFORMS.items():
        assets.append(f"taishan-{version}-{platform}.{extension}")
    assets.append(f"taishan-{version}-android-universal.apk")
    return assets


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_checksum(artifact: Path, failures: Failures) -> None:
    sidecar = artifact.with_name(artifact.name + ".sha256")
    if not sidecar.is_file():
        failures.add(f"{sidecar.name} is missing")
        return
    lines = [line.strip() for line in sidecar.read_text().splitlines() if line.strip()]
    if len(lines) != 1:
        failures.add(f"{sidecar.name} must contain exactly one checksum line")
        return
    parts = lines[0].split(None, 1)
    if len(parts) != 2 or not re.fullmatch(r"[0-9a-fA-F]{64}", parts[0]):
        failures.add(f"{sidecar.name} is not a SHA-256 line")
        return
    recorded = parts[0].lower()
    named = parts[1].lstrip("*").strip()
    if named != artifact.name:
        failures.add(f"{sidecar.name} names {named!r}, expected {artifact.name!r}")
    actual = sha256_file(artifact)
    if actual != recorded:
        failures.add(f"{artifact.name} checksum does not match its sidecar")


def expected_archive_files(
    contract: Contract, version: str, platform: str
) -> tuple[set[str], set[str]]:
    suffix = PLATFORMS[platform][1]
    root = f"taishan-{version}-{platform}"
    required = {
        f"{root}/taishan{suffix}",
        f"{root}/taishan-sync{suffix}",
        f"{root}/README.md",
        f"{root}/LICENSE",
        f"{root}/INSTALL.md",
    }
    executables = {
        f"{root}/taishan{suffix}",
        f"{root}/taishan-sync{suffix}",
    }
    for plugin in contract.plugins:
        path = f"{root}/sources/taishan-source-{plugin}{suffix}"
        required.add(path)
        executables.add(path)
    return required, executables


def normalized_member(name: str) -> str | None:
    name = name.replace("\\", "/")
    if name.startswith("/") or name == "" or name.startswith("../") or "/../" in name:
        return None
    while name.startswith("./"):
        name = name[2:]
    return name


def verify_tar(
    artifact: Path,
    platform: str,
    contract: Contract,
    version: str,
    failures: Failures,
) -> Path | None:
    required, executables = expected_archive_files(contract, version, platform)
    root = f"taishan-{version}-{platform}"
    try:
        with tarfile.open(artifact, "r:gz") as archive:
            members = {}
            for member in archive.getmembers():
                name = normalized_member(member.name)
                if name is None:
                    failures.add(f"{artifact.name} contains an unsafe path {member.name!r}")
                    continue
                if name == root and member.isdir():
                    continue
                if not name.startswith(root + "/"):
                    failures.add(f"{artifact.name} has content outside {root}/: {name!r}")
                    continue
                members[name] = member
            for name in sorted(required):
                member = members.get(name)
                if member is None or not member.isfile():
                    failures.add(f"{artifact.name} is missing {name}")
                    continue
                if name in executables and not (member.mode & stat.S_IXUSR):
                    failures.add(f"{artifact.name}: {name} is not executable")
            for name, member in sorted(members.items()):
                if name not in required and not member.isdir():
                    failures.add(f"{artifact.name} has an unexpected entry {name}")
    except (OSError, tarfile.TarError) as error:
        failures.add(f"{artifact.name} cannot be read as a tar.gz: {error}")
        return None

    if platform != "linux-x86_64":
        return None

    extracted = Path(tempfile.mkdtemp(prefix="taishan-release-verify-"))
    try:
        with tarfile.open(artifact, "r:gz") as archive:
            member = archive.getmember(f"{root}/taishan")
            reader = extracted / root / "taishan"
            reader.parent.mkdir(parents=True, exist_ok=True)
            source = archive.extractfile(member)
            if source is None:
                raise tarfile.TarError("reader has no data")
            with source, reader.open("wb") as target:
                shutil.copyfileobj(source, target)
            reader.chmod(member.mode & 0o777)
        check_executable_output(
            [str(reader), "--version"],
            f"taishan {version}",
            f"{artifact.name} reader --version",
            failures,
        )
        check_scenes(reader, contract.scenes, artifact.name, failures)
        return extracted
    except (OSError, KeyError, tarfile.TarError) as error:
        failures.add(f"{artifact.name} cannot be unpacked: {error}")
        shutil.rmtree(extracted, ignore_errors=True)
        return None


def check_executable_output(
    command: list[str], expected: str, label: str, failures: Failures
) -> None:
    try:
        result = subprocess.run(
            command,
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        failures.add(f"{label} did not run: {error}")
        return
    if result.returncode != 0:
        failures.add(
            f"{label} exited {result.returncode}: {result.stderr.strip() or result.stdout.strip()}"
        )
        return
    actual = result.stdout.strip()
    if actual != expected:
        failures.add(f"{label} printed {actual!r}, expected {expected!r}")


def check_scenes(reader: Path, expected: tuple[str, ...], artifact: str, failures: Failures) -> None:
    try:
        result = subprocess.run(
            [str(reader), "--list-scenes"],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        failures.add(f"{artifact} reader --list-scenes did not run: {error}")
        return
    if result.returncode != 0:
        failures.add(
            f"{artifact} reader --list-scenes exited {result.returncode}: "
            f"{result.stderr.strip() or result.stdout.strip()}"
        )
        return
    actual = tuple(line.strip() for line in result.stdout.splitlines() if line.strip())
    if actual != expected:
        failures.add(
            f"{artifact} reader scenes are {actual!r}, expected {expected!r}"
        )


def verify_zip(
    artifact: Path,
    platform: str,
    contract: Contract,
    version: str,
    failures: Failures,
) -> None:
    required, _ = expected_archive_files(contract, version, platform)
    root = f"taishan-{version}-{platform}"
    try:
        with zipfile.ZipFile(artifact) as archive:
            names = set()
            for info in archive.infolist():
                name = normalized_member(info.filename)
                if name is None:
                    failures.add(f"{artifact.name} contains an unsafe path {info.filename!r}")
                    continue
                if name in (root, root + "/"):
                    continue
                if name.endswith("/"):
                    continue
                if not name.startswith(root + "/"):
                    failures.add(f"{artifact.name} has content outside {root}/: {name!r}")
                    continue
                names.add(name)
            for name in sorted(required):
                if name not in names:
                    failures.add(f"{artifact.name} is missing {name}")
            for name in sorted(names - required):
                failures.add(f"{artifact.name} has an unexpected entry {name}")
    except (OSError, zipfile.BadZipFile) as error:
        failures.add(f"{artifact.name} cannot be read as a zip: {error}")


def find_tool(name: str, explicit: Path | None) -> str | None:
    if explicit is not None:
        candidate = explicit / name
        if candidate.is_file():
            return str(candidate)
    found = shutil.which(name)
    if found:
        return found
    for root in (os.environ.get("ANDROID_HOME"), os.environ.get("ANDROID_SDK_ROOT")):
        if not root:
            continue
        build_tools = Path(root) / "build-tools"
        if build_tools.is_dir():
            for version_dir in sorted(build_tools.iterdir(), reverse=True):
                candidate = version_dir / name
                if candidate.is_file():
                    return str(candidate)
    return None


def run_tool(command: list[str], label: str, failures: Failures) -> str | None:
    try:
        result = subprocess.run(
            command,
            check=False,
            capture_output=True,
            text=True,
            timeout=60,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        failures.add(f"{label} did not run: {error}")
        return None
    if result.returncode != 0:
        failures.add(
            f"{label} exited {result.returncode}: {result.stderr.strip() or result.stdout.strip()}"
        )
        return None
    return result.stdout


def parse_badging(text: str) -> dict[str, str]:
    values: dict[str, str] = {}
    package = re.search(
        r"package: name='([^']+)' versionCode='([^']+)' versionName='([^']+)'",
        text,
    )
    if package:
        values["package"] = package.group(1)
        values["versionCode"] = package.group(2)
        values["versionName"] = package.group(3)
    for key, pattern in {
        "minSdk": r"(?:minSdkVersion|sdkVersion):'([^']+)'",
        "targetSdk": r"targetSdkVersion:'([^']+)'",
        "label": r"application-label:'([^']*)'",
        "activity": r"launchable-activity: name='([^']+)'",
    }.items():
        match = re.search(pattern, text)
        if match:
            values[key] = match.group(1)
    return values


def normalize_fingerprint(value: str) -> str:
    return re.sub(r"[^0-9A-Fa-f]", "", value).upper()


def verify_android(
    artifact: Path,
    contract: Contract,
    contract_path: Path,
    version: str,
    android_tools: Path | None,
    failures: Failures,
) -> None:
    android = contract.android
    package = str(android["package"])
    label = str(android["label"])
    activity = str(android["launch_activity"])
    host = str(android["host"])
    scope = str(android["scope"])
    min_sdk = int(android["min_sdk"])
    target_sdk = int(android["target_sdk"])
    major, minor, patch = (int(part) for part in version.split("."))
    expected_code = major * 1_000_000 + minor * 1_000 + patch

    tools: dict[str, str] = {}
    for name in ("aapt2", "apksigner", "zipalign", "apkanalyzer"):
        found = find_tool(name, android_tools)
        if found is None:
            failures.add(f"{name} is required to verify the Android APK")
        else:
            tools[name] = found
    if len(tools) != 4:
        return

    badging = run_tool([tools["aapt2"], "dump", "badging", str(artifact)], "aapt2 dump badging", failures)
    if badging is None:
        return
    manifest = parse_badging(badging)
    checks = {
        "package": package,
        "versionCode": str(expected_code),
        "versionName": version,
        "minSdk": str(min_sdk),
        "targetSdk": str(target_sdk),
        "label": label,
        "activity": activity,
    }
    for key, expected in checks.items():
        actual = manifest.get(key)
        if actual != expected:
            failures.add(f"{artifact.name} {key} is {actual!r}, expected {expected!r}")

    debuggable = run_tool(
        [tools["apkanalyzer"], "manifest", "debuggable", str(artifact)],
        "apkanalyzer manifest debuggable",
        failures,
    )
    if debuggable is not None and debuggable.strip().lower() != "false":
        failures.add(f"{artifact.name} is debuggable; release APKs must not be")

    printed = run_tool(
        [tools["apkanalyzer"], "manifest", "print", str(artifact)],
        "apkanalyzer manifest print",
        failures,
    )
    if printed is not None:
        try:
            root = ET.fromstring(printed)
        except ET.ParseError as error:
            failures.add(f"{artifact.name} manifest cannot be parsed: {error}")
        else:
            android_ns = "{http://schemas.android.com/apk/res/android}"
            launch = None
            for metadata in root.iter("meta-data"):
                if metadata.get(android_ns + "name") == (
                    "android.support.customtabs.trusted.DEFAULT_URL"
                ):
                    launch = metadata.get(android_ns + "value")
                    break
            if launch != host:
                failures.add(
                    f"{artifact.name} launches {launch!r}, expected {host!r}"
                )

    manifest_path = (contract_path.parent / str(android["manifest"])).resolve()
    relative_manifest = manifest_path.relative_to(contract_path.parent.resolve())
    if not manifest_path.is_file():
        failures.add(f"{relative_manifest} is missing")
    else:
        try:
            web_manifest = json.loads(manifest_path.read_text())
        except (OSError, json.JSONDecodeError) as error:
            failures.add(f"{relative_manifest} is not valid JSON: {error}")
        else:
            if web_manifest.get("scope") != scope:
                failures.add(
                    f"{relative_manifest} scope is {web_manifest.get('scope')!r}, "
                    f"expected {scope!r}"
                )
            start_url = web_manifest.get("start_url")
            if not isinstance(start_url, str) or not start_url.startswith(scope):
                failures.add(
                    f"{relative_manifest} start_url {start_url!r} is outside {scope!r}"
                )

    signature = run_tool(
        [tools["apksigner"], "verify", "--print-certs", "--verbose", str(artifact)],
        "apksigner verify",
        failures,
    )
    if signature is None:
        return
    schemes = re.findall(r"Verified using (v[234]) scheme[^:]*:\s*(true|false)", signature)
    if not any(value.lower() == "true" for _, value in schemes):
        failures.add(f"{artifact.name} has no verified v2+ signature")
    cert = re.search(r"certificate SHA-256 digest:\s*([0-9A-Fa-f:]+)", signature)
    if cert is None:
        failures.add(f"{artifact.name} signature has no SHA-256 certificate digest")
        return
    fingerprint = normalize_fingerprint(cert.group(1))

    try:
        alignment = subprocess.run(
            [tools["zipalign"], "-c", "4", str(artifact)],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        failures.add(f"{artifact.name} could not be zip-aligned: {error}")
    else:
        if alignment.returncode != 0:
            failures.add(
                f"{artifact.name} is not zip-aligned: "
                f"{alignment.stderr.strip() or alignment.stdout.strip()}"
            )

    assetlinks_path = (contract_path.parent / str(android["assetlinks"])).resolve()
    relative_assetlinks = assetlinks_path.relative_to(contract_path.parent.resolve())
    if not assetlinks_path.is_file():
        failures.add(
            f"{relative_assetlinks} is missing; create the release identity "
            "before publishing the APK"
        )
        return
    try:
        statements = json.loads(assetlinks_path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        failures.add(f"{relative_assetlinks} is not valid JSON: {error}")
        return
    matched = False
    for statement in statements if isinstance(statements, list) else []:
        relations = statement.get("relation", [])
        target = statement.get("target", {})
        if (
            "delegate_permission/common.handle_all_urls" in relations
            and target.get("namespace") == "android_app"
            and target.get("package_name") == package
            and fingerprint
            in {
                normalize_fingerprint(value)
                for value in target.get("sha256_cert_fingerprints", [])
            }
        ):
            matched = True
            break
    if not matched:
        failures.add(
            f"{relative_assetlinks} does not delegate {package} to "
            f"certificate {fingerprint}"
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--contract", type=Path, default=CONTRACT)
    parser.add_argument("--android-tools", type=Path)
    args = parser.parse_args(argv)

    failures = Failures()
    if not re.fullmatch(r"\d+\.\d+\.\d+", args.version):
        failures.add(f"version {args.version!r} is not major.minor.patch")
        return failures.finish("release verify")
    try:
        contract = load_contract(args.contract)
    except (OSError, KeyError, json.JSONDecodeError) as error:
        failures.add(f"cannot read {args.contract}: {error}")
        return failures.finish("release verify")

    if not args.artifacts.is_dir():
        failures.add(f"{args.artifacts} is not a directory")
        return failures.finish("release verify")

    expected = expected_assets(args.version)
    expected_files = set(expected)
    expected_files.update(name + ".sha256" for name in expected)
    actual_files = {
        entry.name for entry in args.artifacts.iterdir() if entry.is_file()
    }
    for name in sorted(expected_files - actual_files):
        failures.add(f"missing release asset {name}")
    for name in sorted(actual_files - expected_files):
        failures.add(f"unexpected release asset {name}")

    for name in expected:
        artifact = args.artifacts / name
        if artifact.is_file():
            verify_checksum(artifact, failures)

    windows = args.artifacts / f"taishan-{args.version}-windows-x86_64.zip"
    if windows.is_file():
        verify_zip(windows, "windows-x86_64", contract, args.version, failures)
    for platform in ("linux-x86_64", "macos-aarch64"):
        archive = args.artifacts / f"taishan-{args.version}-{platform}.tar.gz"
        if archive.is_file():
            extracted = verify_tar(archive, platform, contract, args.version, failures)
            if extracted is not None:
                shutil.rmtree(extracted, ignore_errors=True)

    apk = args.artifacts / f"taishan-{args.version}-android-universal.apk"
    if apk.is_file():
        try:
            with zipfile.ZipFile(apk) as bundle:
                for name in bundle.namelist():
                    if name in ("assets/index.html",) or re.fullmatch(
                        r"assets/app_bg\.[0-9a-f]+\.wasm(\.br)?", name
                    ):
                        failures.add(f"{apk.name} bundles web assets at {name}")
        except (OSError, zipfile.BadZipFile) as error:
            failures.add(f"{apk.name} cannot be read as an APK zip: {error}")
        verify_android(apk, contract, args.contract, args.version, args.android_tools, failures)

    return failures.finish("release verify")


if __name__ == "__main__":
    raise SystemExit(main())
