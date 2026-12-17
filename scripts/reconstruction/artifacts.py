"""Associate scoped NSS paths with explicit reference evidence, never by name alone."""

import hashlib
import json
import re
import subprocess
import zipfile
from collections import defaultdict
from pathlib import Path


def sha(data):
    return hashlib.sha256(data).hexdigest()


def scope(path):
    if path.startswith("K1/"):
        return "K1"
    if path.startswith("TSL/Vanilla/"):
        return "TSL/Vanilla"
    if path.startswith("TSL/TSLRCM/"):
        return "TSL/TSLRCM"
    raise ValueError(f"Unknown game directory: {path}")


def matches(path, row):
    """Require an unmodified-install container kind and exact module/archive."""
    if scope(path) == "TSL/TSLRCM":
        return False
    source = Path(path)
    archive = source.parent.name.lower()
    kind = row["source"]
    filename = Path(row["file"]).name.lower()
    if source.stem.lower() != row["resref"].lower():
        return False
    section = source.parent.parent.name
    if section == "Data":
        return kind == "chitin" and filename == "scripts.bif"
    if section == "Rims":
        return kind == "rims" and filename == archive
    if section != "Modules" or kind != "module-rim" or not row["module"]:
        return False
    module = row["module"].lower()
    if scope(path) == "TSL/Vanilla":
        return archive.split("_")[0] == module
    if archive.startswith("stunt_"):
        return "_".join(archive.split("_")[:2]) == module
    # K1 has both danm13 and end_m01aa. Don't match m01aa inside end_m01aa.
    suffix = re.search(r"_(?:([a-z]{3,4}_m\d+[a-z]*)|([a-z]*m\d+[a-z]*))$", archive)
    return bool(suffix and suffix[0][1:] == module)


def read_row(root, row):
    file = (root / row["file"]).resolve()
    if not file.is_relative_to(root) or min(row["offset"], row["size"]) < 0:
        raise ValueError(f"Invalid resource location: {row}")
    with file.open("rb") as stream:
        stream.seek(row["offset"])
        data = stream.read(row["size"])
    if len(data) != row["size"]:
        raise ValueError(f"Truncated resource: {row}")
    return data


class References:
    """One caller-identified release. Preserve ambiguous matches as diagnostics."""

    def __init__(self, config, kq):
        self.index = defaultdict(list)
        self.mirror = "mirror" in config
        self.archive = None
        if "bundle" in config:
            self.archive = zipfile.ZipFile(config["bundle"])
            self.manifest = json.loads(self.archive.read("manifest.json"))
            if self.manifest["format"] != 1:
                raise ValueError("Unexpected bundle version")
            for row in self.manifest["resources"]:
                self.index[row["name"].lower()].append(row)
            return
        self.root = Path(config.get("install") or config["mirror"]).resolve(strict=True)
        if not self.mirror:
            listing = subprocess.run(
                [kq, "--no-cache", "-i", self.root, "ls", "-t", "ncs", "-t", "nss", "--json"], stdout=subprocess.PIPE
            )
            if listing.returncode not in (0, 3):
                listing.check_returncode()
            for line in listing.stdout.splitlines():
                row = json.loads(line)
                self.index[row["name"].lower()].append(row)

    def payload(self, row):
        if self.archive is None:
            return read_row(self.root, row)
        data = self.archive.read(row["sha256"])
        if sha(data) != row["sha256"] or len(data) != row["size"]:
            raise ValueError("Bundle resource digest or size mismatch")
        return data

    def table(self):
        rows = [r for r in self.index["nwscript.nss"] if r["source"] == "chitin"]
        if len(rows) != 1:
            raise ValueError("Supply table explicitly, expected one nwscript.nss in chitin")
        return self.payload(rows[0])

    def lookup(self, path, extension):
        target = Path(path).with_suffix("." + extension)
        if self.mirror:
            file = (self.root / target).resolve()
            if not file.is_relative_to(self.root):
                raise ValueError(f"Outside mirror: {target}")
            rows = [{"file": target.as_posix(), "offset": 0, "size": file.stat().st_size}] if file.is_file() else []
        else:
            rows = [row for row in self.index[target.name.lower()] if matches(path, row)]
        if len(rows) != 1:
            return {"status": "ambiguous" if rows else "missing", "matches": rows}, None
        data = self.payload(rows[0])
        return {"status": "located", "location": rows[0], "sha256": sha(data)}, data
