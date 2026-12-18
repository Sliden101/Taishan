#!/usr/bin/env python3
"""Build every bundled web source and regenerate the hosted manifest and curated index."""

from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WASM_DIR = ROOT / "target" / "wasm32-unknown-unknown" / "release"
OUT = ROOT / "web" / "sources"

# id, crate suffix, display name, site, description, tags, proxy hosts.
SOURCES = [
    (
        "asurascans",
        "asurascans",
        "Asura Scans",
        "https://asurascans.com",
        "Manga and manhwa chapters from Asura Scans.",
        ["manga", "manhwa"],
        ["api.asurascans.com", "asurascans.com", "cdn.asurascans.com"],
    ),
    (
        "royalroad",
        "royalroad",
        "Royal Road",
        "https://www.royalroad.com",
        "Web serials, fan fiction, and original fiction.",
        ["web serial", "fan fiction"],
        ["www.royalroad.com", "royalroad.com", "www.royalroadcdn.com", "royalroadcdn.com"],
    ),
    (
        "scribblehub",
        "scribblehub",
        "Scribble Hub",
        "https://www.scribblehub.com",
        "Original web novels and translated Asian novels.",
        ["web novel", "translations"],
        ["www.scribblehub.com", "scribblehub.com", "cdn.scribblehub.com"],
    ),
    (
        "novelbin",
        "novelbin",
        "NovelBin",
        "https://novelbin.xyz",
        "Light novels and web novels with chapter lists.",
        ["light novel", "web novel"],
        ["novelbin.xyz", "boxnovela.b-cdn.net"],
    ),
    (
        "novelbuddy",
        "novelbuddy",
        "NovelBuddy",
        "https://novelbuddy.me",
        "Light novels, web novels, and manga chapters.",
        ["light novel", "manga"],
        ["novelbuddy.me", "api.novelbuddy.me"],
    ),
    (
        "novelhall",
        "novelhall",
        "Novel Hall",
        "https://www.novelhall.com",
        "Translated Chinese and Asian web novels.",
        ["translations", "web novel"],
        ["www.novelhall.com", "novelhall.com"],
    ),
    (
        "novelhi",
        "novelhi",
        "NovelHi",
        "https://novelhi.com",
        "Translated web novels with chapter reading.",
        ["translations", "web novel"],
        ["novelhi.com", "img.novelhi.com"],
    ),
    (
        "wanderinginn",
        "wanderinginn",
        "The Wandering Inn",
        "https://wanderinginn.com",
        "The Wandering Inn web serial and its chapters.",
        ["web serial"],
        ["wanderinginn.com", "www.wanderinginn.com"],
    ),
    (
        "skythewoodtranslations",
        "skythewood",
        "Skythewood Translations",
        "https://skythewood.blogspot.com",
        "Light novel translations published on Skythewood.",
        ["light novel", "translations"],
        [
            "skythewood.blogspot.com",
            "blogger.googleusercontent.com",
            "*.googleusercontent.com",
            "*.bp.blogspot.com",
        ],
    ),
    (
        "tensurafan",
        "tensurafan",
        "Tensurafan",
        "https://tensurafan.github.io",
        "That Time I Got Reincarnated as a Slime translations.",
        ["light novel", "translations"],
        ["tensurafan.github.io"],
    ),
    (
        "asianhobbyist",
        "asianhobbyist",
        "Asian Hobbyist",
        "https://www.asianhobbyist.com",
        "Translated Asian novels and web serials.",
        ["translations", "web novel"],
        ["www.asianhobbyist.com", "asianhobbyist.com", "cdn.novelupdates.com"],
    ),
]


def build(source: tuple[str, str, str, str, str, list[str], list[str]]) -> dict:
    source_id, crate, name, site, description, tags, hosts = source
    print(f"building {source_id}", flush=True)
    subprocess.run(
        [
            "cargo",
            "build",
            "--target",
            "wasm32-unknown-unknown",
            "--release",
            "-p",
            f"taishan-source-{crate}",
        ],
        cwd=ROOT,
        check=True,
    )
    built = WASM_DIR / f"taishan_source_{crate.replace('-', '_')}.wasm"
    if not built.is_file() or built.stat().st_size == 0:
        raise SystemExit(f"missing wasm artifact for {source_id}: {built}")
    digest = hashlib.sha256(built.read_bytes()).hexdigest()
    artifact = f"{source_id}.{digest[:16]}.wasm"
    shutil.copyfile(built, OUT / artifact)
    return {
        "id": source_id,
        "name": name,
        "site": site,
        "lang": "English",
        "version": "1.0.0",
        "abi": 1,
        "wasm_abi": 1,
        "wasm": f"https://taishan.barei.cc/sources/{artifact}",
        "sha256": digest,
        "hosts": hosts,
        "_description": description,
        "_tags": tags,
    }


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    built = [build(source) for source in SOURCES]
    current = {Path(entry["wasm"]).name for entry in built}
    for wasm in OUT.glob("*.wasm"):
        if wasm.name not in current:
            wasm.unlink()
    manifest = [
        {key: value for key, value in entry.items() if not key.startswith("_")}
        for entry in built
    ]
    (OUT / "plugins.min.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n"
    )

    updated = datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")
    curated = {
        "schema": "taishan.sources.v1",
        "updated_at": updated,
        "sources": [
            {
                "id": entry["id"],
                "name": entry["name"],
                "link": f"https://taishan.barei.cc/sources/plugins.min.json#{entry['id']}",
                "site": entry["site"],
                "lang": "en",
                "lang_label": "English",
                "description": entry["_description"],
                "tags": entry["_tags"],
                "version": entry["version"],
                "platforms": [],
                "targets": ["web"],
                "status": "active",
            }
            for entry in built
        ],
    }
    (OUT / "index.json").write_text(json.dumps(curated, indent=2, ensure_ascii=False) + "\n")
    print(f"wrote {len(built)} web sources to {OUT}", flush=True)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
