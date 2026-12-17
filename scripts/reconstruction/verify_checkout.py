"""Independently compile changed paths in place and check recorded NCS hashes."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import gzip
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from artifacts import scope, sha
from verify import GLOBALS


def verify(corpus, compiler, config, jobs, original=None, inventory=None):
    with (corpus / "reconstruction/changes.tsv").open(newline="") as ledger:
        rows = list(csv.DictReader(ledger, delimiter="\t"))
    if not rows or len(set(r["path"] for r in rows)) != len(rows):
        raise ValueError("Expected a nonempty ledger with distinct paths")
    if inventory:
        supplied = {r["path"]: r for r in rows}
        seen = set()
        with gzip.open(inventory) as stream:
            for item in map(json.loads, stream):
                p = item["path"]
                if p in seen or Path(p).is_absolute() or ".." in Path(p).parts:
                    raise ValueError(f"Invalid inventory path {p}")
                seen.add(p)
                if item["scope"] not in GLOBALS or not item["structure"]["entrypoints"]:
                    continue
                digest = item.get("baseline", {}).get("sha256")
                if not digest:
                    if sha((corpus/p).read_bytes()) != item["sha256"]:
                        raise ValueError(f"Unbuildable source changed: {p}")
                    continue
                if p in supplied:
                    edited = supplied.pop(p)
                    if (edited["local_ncs_sha256"], edited["source_sha256"]) != (digest, item["sha256"]):
                        raise ValueError(f"Reference disagrees with inventory: {p}")
                else:
                    rows.append(dict(path=p, local_ncs_sha256=digest, source_sha256=item["sha256"],
                                     reconstruction_sha256=item["sha256"]))
        if supplied:
            raise ValueError("Ledger contains edits outside the buildable inventory")
        rows.sort(key=lambda r: r["path"])
    for spec in config.values():
        if b"#include" in Path(spec["table"]).read_bytes():
            raise ValueError("Use self-contained tables")

    def check(row):
        path = (corpus / row["path"]).resolve(strict=True)
        game = scope(row["path"])
        if not path.is_relative_to(corpus / game) or sha(path.read_bytes()) != row["reconstruction_sha256"]:
            raise ValueError(f"Stale or invalid source: {path}")
        spec = config[game]
        def compile_file(root, source):
            args = [compiler, "--game", "1" if game == "K1" else "2", "--restrict-includes",
                    "--nwscript", Path(spec["table"]).resolve(), "-i", root / GLOBALS[game]]
            for extra in spec.get("includes", []):
                args.extend(["-i", Path(extra).resolve()])
            with TemporaryDirectory() as temp:
                target = Path(temp) / "compiled.ncs"
                result = subprocess.run([*args, source, "-o", target], cwd=temp, capture_output=True, timeout=30)
                if result.returncode or not target.is_file():
                    raise ValueError(f"Failed to rebuild {source}: {result.stderr[:400]!r}")
                return target.read_bytes()

        output = compile_file(corpus, path)
        if sha(output) != row["local_ncs_sha256"]:
            raise ValueError(f"Local NCS drift: {path}")
        if original:
            before = (original / row["path"]).resolve(strict=True)
            if not before.is_relative_to(original / game) or sha(before.read_bytes()) != row["source_sha256"]:
                raise ValueError(f"Unexpected baseline: {before}")
            raw = compile_file(original, before)
            if raw != output:
                offset = next((i for i, (a, b) in enumerate(zip(raw, output)) if a != b),
                              min(len(raw), len(output)))
                raise ValueError(f"Rebuilt bytes differ at offset {offset}: {path}")

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        list(pool.map(check, rows))
    if original:
        print(f"Compared {len(rows)} complete local NCS pairs from both source trees")
    else:
        print(f"Checked {len(rows)} updated source files and their local NCS digests")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--compiler", type=Path, default=Path("../odynsscomp/target/release/odynsscomp"))
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--inventory", type=Path, help="Check every buildable vanilla entry in inventory.jsonl.gz")
    parser.add_argument("--original", type=Path, help="Rebuild the original tree for full byte comparison")
    args = parser.parse_args()
    verify(args.corpus.resolve(), args.compiler.resolve(), json.loads(args.config.read_bytes()), args.jobs,
           args.original.resolve() if args.original else None, args.inventory)
