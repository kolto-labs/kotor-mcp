"""Reconcile a vanilla bytecode reference TSV with every indexed NCS in a release."""

import argparse
import csv
from collections import Counter, defaultdict
import json
from pathlib import Path, PurePosixPath
import re

from artifacts import References, matches, scope, sha

GAMES = ("K1", "TSL/Vanilla")
STOCK_SOURCES = {"chitin", "module-rim", "rims"}
REFERENCE_COLUMNS = ["source", "container", "sha256"]


def read_claims(table, game):
    seen = set()
    with table.open(encoding="utf-8", newline="") as stream:
        rows = csv.DictReader(stream, delimiter="\t")
        if rows.fieldnames != REFERENCE_COLUMNS:
            raise ValueError("Expected the vanilla bytecode reference TSV")
        for row in rows:
            source, container, digest = (row[column] for column in REFERENCE_COLUMNS)
            path = PurePosixPath(source or "")
            if (None in row or not source or path.is_absolute() or ".." in path.parts
                    or "\\" in source or path.as_posix() != source or path.suffix != ".nss"
                    or not container or not re.fullmatch(r"[a-zA-Z0-9_]+\.(bif|rim|erf|mod)", container)
                    or not digest or not re.fullmatch(r"[0-9a-f]{64}", digest)
                    or source.casefold() in seen):
                raise ValueError(f"Invalid or duplicate reference row: {row}")
            seen.add(source.casefold())
            if scope(source) == game:
                yield row


def location(row):
    return {"archive": row["file"], "container_kind": row["source"],
            "module": row["module"], "resref": row["resref"], "offset": row["offset"],
            "size": row["size"], "sha256": row["sha256"]}


def reconcile(refs, table, game):
    if refs.archive is not None and refs.manifest["game"] != game:
        raise ValueError(f"Bundle game is {refs.manifest['game']}, expected {game}")

    inventory = defaultdict(list)
    by_name = defaultdict(set)
    for rows in refs.index.values():
        for row in rows:
            if row["type"].lower() != "ncs" or row["source"] not in STOCK_SOURCES:
                continue
            identity = row["file"].lower(), row["resref"].lower()
            inventory[identity].append(row)
            by_name[(Path(identity[0]).name, identity[1])].add(identity)
    if not inventory:
        raise ValueError("No stock NCS resources found")

    claims = defaultdict(list)
    missing = []
    for claim in sorted(read_claims(table, game), key=lambda row: row["source"]):
        name = claim["container"].lower(), PurePosixPath(claim["source"]).stem.lower()
        candidates = [
            identity for identity in sorted(by_name[name])
            if any(matches(claim["source"], row) for row in inventory[identity])
        ]
        if not candidates:
            missing.append({"status": "missing_archive_resource", "claim": claim})
        elif len(candidates) > 1:
            missing.append({"status": "ambiguous_claim", "claim": claim,
                            "candidate_archives": [archive for archive, _ in candidates]})
            for identity in candidates:
                claims[identity].append((claim, True))
        else:
            claims[candidates[0]].append((claim, False))

    report = []
    covered = defaultdict(list)
    for identity, rows in sorted(inventory.items()):
        evidence = [location(dict(row, sha256=sha(refs.payload(row)))) for row in rows]
        evidence.sort(key=lambda row: (row["archive"], row["offset"], row["sha256"], row["resref"]))
        pairs = claims.get(identity, [])
        record = {"archive": identity[0], "resref": identity[1], "locations": evidence,
                  "claims": [claim for claim, _ in pairs]}
        if len(evidence) != 1 or len(pairs) > 1 or any(ambiguous for _, ambiguous in pairs):
            status = "ambiguous_archive_resource"
        elif not pairs:
            status = "unpaired"
        elif pairs[0][0]["sha256"] != evidence[0]["sha256"]:
            status = "stale_hash"
        else:
            status = "covered"
            covered[evidence[0]["sha256"]].append(pairs[0][0]["source"])
        report.append(dict(record, status=status))

    for row in report:
        if row["status"] == "unpaired":
            row["same_bytes_as"] = covered.get(row["locations"][0]["sha256"], [])
    counts = Counter(row["status"] for row in report + missing)
    return {"format": 1, "game": game, "summary": dict(sorted(counts.items())),
            "resources": report, "unresolved_claims": missing}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference_tsv", type=Path)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--bundle", type=Path, help="Private ZIP from export_scripts.py")
    inputs.add_argument("--install", type=Path, help="Game directory containing chitin.key")
    parser.add_argument("--game", choices=GAMES, required=True)
    parser.add_argument("--kq", default="kq", help="Used to index --install")
    args = parser.parse_args()
    config = {"bundle": args.bundle} if args.bundle else {"install": args.install}
    refs = References(config, args.kq)
    try:
        report = reconcile(refs, args.reference_tsv, args.game)
    finally:
        if refs.archive is not None:
            refs.archive.close()
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
