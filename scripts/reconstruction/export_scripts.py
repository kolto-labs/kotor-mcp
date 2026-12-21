"""Produce a private script-only reference bundle from a local kq installation."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile


def digest(file):
    h = hashlib.sha256()
    with file.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def member(archive, name, data):
    # ZipInfo's default date is fixed. Use content addresses, never resource names.
    archive.writestr(zipfile.ZipInfo(name), data, compress_type=zipfile.ZIP_DEFLATED)


def export(install, output, kq, game, release, platform):
    root = install.resolve(strict=True)
    listing = subprocess.check_output(
        [kq, "--no-cache", "-i", root, "ls", "-t", "ncs", "-t", "nss", "--json"])
    manifest = {"format": 1, "game": game, "release": release, "platform": platform,
                "kq": subprocess.check_output([kq, "--version"], text=True).strip(),
                "archives": {}, "resources": []}
    rows = sorted(map(json.loads, listing.splitlines()), key=lambda r: (r["file"], r["offset"], r["name"]))
    keys = [p for p in root.iterdir() if p.name.lower() == "chitin.key"]
    if len(keys) != 1:
        raise ValueError("Expected exactly one chitin.key")
    manifest["archives"][keys[0].name] = digest(keys[0])
    written = set()
    with zipfile.ZipFile(output, "x") as archive:
        for row in rows:
            if row["source"] not in ("chitin", "module-rim", "rims"):
                continue
            if row["type"].lower() not in ("ncs", "nss"):
                raise ValueError("Unexpected resource type")
            name = row["file"]
            path = (root / name).resolve(strict=True)
            if not path.is_relative_to(root):
                raise ValueError("Archive outside installation")
            if name not in manifest["archives"]:
                manifest["archives"][name] = digest(path)
            with path.open("rb") as stream:
                stream.seek(row["offset"])
                data = stream.read(row["size"])
            if len(data) != row["size"]:
                raise ValueError("Short resource read")
            key = hashlib.sha256(data).hexdigest()
            if key not in written:
                member(archive, key, data)
                written.add(key)
            manifest["resources"].append(dict(row, sha256=key))
        if not written:
            raise ValueError("No matching script resources")
        member(archive, "manifest.json", json.dumps(manifest, sort_keys=True).encode())
    print(len(manifest["resources"]), "resources,", len(written), "unique payloads")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("install", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--kq", default="kq")
    parser.add_argument("--game", choices=["K1", "TSL/Vanilla"], required=True)
    parser.add_argument("--release", required=True)
    parser.add_argument("--platform", required=True)
    export(**vars(parser.parse_args()))
