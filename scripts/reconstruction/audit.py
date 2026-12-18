"""Check inventory coverage, proposal digests and repeatability independently."""

import argparse
import gzip
import json
from pathlib import Path

from artifacts import scope, sha
import includes
from structure import repair


def audit(corpus, report, candidates, config):
    meta = json.loads((report / "run.json").read_bytes())
    with gzip.open(report / "inventory.jsonl.gz") as stream:
        rows = list(map(json.loads, stream))
    paths = {p.relative_to(corpus).as_posix(): p for p in corpus.rglob("*")
             if p.is_file() and p.suffix.lower() == ".nss"}
    if sorted(paths) != sorted(row["path"] for row in rows):
        raise ValueError("Missing, unexpected or repeated source paths")
    expected = {row["path"] for row in rows if "candidate_sha256" in row}
    edits = {p.relative_to(candidates).as_posix(): p.read_bytes()
             for p in candidates.rglob("*") if p.is_file()}
    if expected != edits.keys():
        raise ValueError("Candidate tree coverage differs from report")
    tables = {}
    for game, spec in config.items():
        table = Path(spec["table"]).read_bytes()
        if sha(table) != meta["contexts"][game]["table_sha256"]:
            raise ValueError("Routine table changed")
        tables[game] = table
    for row in rows:
        key = row["path"]
        if sha(paths[key].read_bytes()) != row["sha256"] or row["scope"] != scope(key):
            raise ValueError(f"Source changed: {key}")
        if key in edits:
            if sha(edits[key]) != row["candidate_sha256"]:
                raise ValueError(f"Candidate changed: {key}")
            if repair(edits[key], tables.get(scope(key), b""))[1]:
                raise ValueError(f"Further lexical repairs: {key}")
        if "same_as_local_build" in row:
            equal = row["baseline"]["sha256"] == row["proposal"]["sha256"]
            if equal != row["same_as_local_build"]:
                raise ValueError(f"Inconsistent local comparison: {key}")
        for name in ("baseline", "proposal", "reference_build"):
            build = row.get(name, {})
            if build.get("status") in ("exact", "different"):
                equal = build["sha256"] == row["original"]["sha256"]
                if equal != build["comparison"]["exact"] or equal != (build["status"] == "exact"):
                    raise ValueError(f"Inconsistent comparison: {key}")
    # Include transformation explicitly abstains once a directive is present.
    # Check the postcondition without dropping the original symbol library.
    for row in rows:
        if row["include_analysis"]["candidates"]:
            key = row["path"]
            if not includes._direct(edits[key]):
                raise ValueError(f"No include emitted: {key}")
    print(len(rows), "source hashes and", len(edits), "proposals checked")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("candidates", type=Path)
    parser.add_argument("--config", type=Path, help="Use explicit table paths for repair checks")
    args = parser.parse_args()
    audit(args.corpus, args.report, args.candidates,
          json.loads(args.config.read_bytes()) if args.config else {})
