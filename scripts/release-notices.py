#!/usr/bin/env python3
"""Build release notices. Run npm ci in all three frontends first, then pass an output.tar.gz path."""
import argparse
import gzip
import io
import json
import os
import re
import subprocess
import tarfile
from functools import cache
from itertools import chain, takewhile
from pathlib import Path
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
SPDX = "https://raw.githubusercontent.com/spdx/license-list-data/d46e94e2c78ceede1cfc63cfa0396472d2798d4c/text/"
GST = "https://raw.githubusercontent.com/tauri-apps/tauri-gstreamer-plugin/17eb91d8402ed0286ed0be6a086acad8e10e6c15/"
NOTICE = re.compile(r"^(licen[sc]es?|copying|copyright|notices?|unlicense|ofl)(?:[._ -].*)?$", re.I)


@cache
def fetch(url):
    with urlopen(url, timeout=20) as response:
        return response.read()


def licenses(directory):
    result = {}
    for base, dirs, files in os.walk(directory):
        dirs[:] = [name for name in dirs if name not in ("node_modules", ".git")]
        for name in files:
            path = Path(base, name)
            relative = path.relative_to(directory)
            if path.is_symlink():
                continue
            if NOTICE.match(name) or "licenses" in [part.lower() for part in relative.parts[:-1]]:
                result[str(relative)] = path.read_bytes()
    return result


def standard_terms(expression):
    texts = {}
    for license_id in re.split(r"\s+(?:OR|AND)\s+|/", expression):
        if not re.fullmatch(r"[\w.+-]+", license_id):
            raise ValueError(f"Review the license expression {expression}")
        texts[f"SPDX-{license_id}.txt"] = fetch(SPDX + license_id + ".txt")
    return texts


def crate_notices():
    packages = {}
    for manifest in ("Cargo.toml", "wallet/desktop/src-tauri/Cargo.toml"):
        manifest_path = ROOT / manifest
        output = subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1",
                                          "--manifest-path", str(manifest_path)])
        for pkg in json.loads(output)["packages"]:
            if pkg["source"]:
                packages[pkg["id"]] = pkg
    for pkg in packages.values():
        root = Path(pkg["manifest_path"]).parent
        texts = licenses(root)
        if pkg["license_file"]:
            p = root / pkg["license_file"]
            texts[p.name] = p.read_bytes()
        # Some registry distributions place attribution in source-file headers.
        lib = root / "src/lib.rs"
        if lib.exists():
            lines = lib.read_bytes().splitlines(keepends=True)
            header = b"".join(takewhile(lambda line: line.startswith(b"//") and not line.startswith(b"//!"), lines))
            if b"copyright" in header.lower() or b"license" in header.lower():
                texts["source-header.txt"] = header
        if not any(name != "source-header.txt" for name in texts):
            # Include canonical terms when a published crate omits separate license files.
            texts.update(standard_terms(pkg["license"]))
        if pkg["name"] == "libsqlite3-sys":
            header = (root / "sqlite3/sqlite3.h").read_bytes()
            texts["sqlite3/source-header.txt"] = header.split(b"\n******", 1)[0] + b"\n"
        metadata = {key: pkg[key] for key in ("name", "version", "license", "authors", "repository")}
        yield f"cargo/{pkg['name']}-{pkg['version']}", metadata, texts


def npm_notices():
    for path in ("website", "wallet/desktop", "miner/dashboard"):
        root = ROOT / path
        for name, item in json.loads((root / "package-lock.json").read_bytes())["packages"].items():
            if not name:
                continue
            directory = root / name
            if not directory.exists() and item.get("optional"):
                continue
            pkg = json.loads((directory / "package.json").read_bytes())
            if pkg["version"] != item["version"]:
                raise ValueError(f"Run npm ci in {path} to restore {name}")
            metadata = {key: pkg.get(key) for key in ("name", "version", "license", "author", "repository")}
            texts = licenses(directory)
            if not texts:
                texts.update(standard_terms(pkg["license"]))
            yield f"npm/{pkg['name']}-{pkg['version']}", metadata, texts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    output = parser.parse_args().output
    entries = {}
    index = {}
    for prefix, metadata, texts in chain(crate_notices(), npm_notices()):
        for name, content in texts.items():
            key = prefix + "/" + name
            if key in entries and entries[key] != content:
                raise ValueError(f"Two different notices for {key}")
            entries[key] = content
        index[prefix] = metadata
    # The Linux Tauri packager includes the upstream GStreamer asset plugin in the .deb.
    prefix = "native/gst-plugin-tauri-0.0.2"
    index[prefix] = {"source": GST}
    for name in ("LICENSE-APACHE-2.0", "LICENSE-MIT", "LICENSE.spdx"):
        entries[prefix + "/" + name] = fetch(GST + name)
    entries["packages.json"] = json.dumps(index, sort_keys=True, indent=2).encode() + b"\n"
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w") as archive:
            for name, data in sorted(entries.items()):
                info = tarfile.TarInfo("third-party-notices/" + name)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
    print(f"{len(index)} packages, {len(entries)} files: {output}")


if __name__ == "__main__":
    main()
