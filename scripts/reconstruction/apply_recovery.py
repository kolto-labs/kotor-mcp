"""Preflight a locally verified output against its source snapshot and apply it."""

import argparse
from collections import Counter
import csv
import gzip
import io
import json
from pathlib import Path

from artifacts import scope, sha
from includes import _direct
from verify import GLOBALS


def generated_headers(corpus, output, records, inputs, rows):
    """Bind inferred headers to their verified consumers, allowed directory and hash."""
    expected = {}
    reserved = {(scope(k), Path(k).stem.lower()) for k in rows}
    reserved.update((scope(k), inc.lower()) for k, row in rows.items()
                    for inc in row.get("include_analysis", {}).get("direct", ()))
    for key, item in records.items():
        for rule in item["rules"]:
            if "header_sha256" not in rule:
                continue
            name = rule["include"]
            sibling = Path(key).with_name(name + ".nss").as_posix()
            if rule.get("rule") in {"shared_variant", "shared_storage"}:
                game = scope(key)
                if (game, name.lower()) in reserved:
                    raise ValueError(f"Generated header shadows existing name: {name}")
                sibling = GLOBALS[game] + "/" + name + ".nss"
            if (not name.isascii() or not name.isidentifier() or len(name) > 16
                    or sibling != rule["header"] or sibling in rows
                    or name not in _direct((output/"accepted"/key).read_bytes())
                    or expected.setdefault(sibling, rule["header_sha256"]) != rule["header_sha256"]):
                raise ValueError(f"Invalid header evidence: {key}")
    root = output/"headers"
    actual = {p.relative_to(root).as_posix() for p in root.rglob("*.nss")}
    if expected.keys() != actual or not (inputs.keys() - rows.keys()) <= actual:
        raise ValueError("Unrecognized header or stale inventory")
    pending = []
    for name, digest in sorted(expected.items()):
        target = corpus/name
        data = (root/name).read_bytes()
        if (target.is_symlink() or not target.resolve().is_relative_to(corpus.resolve())
                or sha(data) != digest or (target.exists() and target.read_bytes() != data)):
            raise ValueError(f"Header conflict: {name}")
        if not target.exists():
            pending.append((target, data))
    return pending


def manifest(corpus, report, output, previous=None):
    """Check every path before the first edit. Unchanged inputs can be dependencies."""
    records = {}
    with (output / "decisions.jsonl").open() as stream:
        for line in stream:
            item = json.loads(line)
            if item["pair"]["status"] != "exact":
                continue
            key = item["path"]
            if key in records or scope(key) not in GLOBALS or not item["rules"]:
                raise ValueError(f"Invalid or duplicate decision: {key}")
            records[key] = item
    accepted = output / "accepted"
    candidates = {p.relative_to(accepted).as_posix(): p for p in accepted.rglob("*.nss")}
    if candidates.keys() != records.keys():
        raise ValueError("Accepted tree does not match the exact pairs")
    inputs = {p.relative_to(corpus).as_posix(): p for p in corpus.rglob("*.nss")}
    with gzip.open(report / "inventory.jsonl.gz") as stream:
        rows = {r["path"]: r for r in map(json.loads, stream)}
    if not records.keys() <= rows.keys() <= inputs.keys():
        raise ValueError("Stale corpus inventory")
    headers = {name for r in rows.values() for name in r["include_analysis"]["dependencies"]}
    pending = generated_headers(corpus, output, records, inputs, rows)
    prior = {}
    if previous:
        prior = {r["path"]: r["reconstruction_sha256"]
                 for r in csv.DictReader(io.StringIO(previous.decode()), delimiter="\t")}
        if not prior.keys() <= records.keys():
            raise ValueError("New run lost previously accepted scripts")
    lines = ["path\tsource_sha256\treconstruction_sha256\tlocal_ncs_sha256\trules\tpeer"]
    for key in sorted(rows):
        target = inputs[key]
        if target.is_symlink() or not target.resolve().is_relative_to(corpus.resolve()):
            raise ValueError(f"Unsafe destination: {key}")
        digest = sha(target.read_bytes())
        row = rows[key]
        if key not in records:
            if row["sha256"] != digest:
                raise ValueError(f"Changed dependency or input: {key}")
            continue
        item = records[key]
        data = candidates[key].read_bytes()
        if (key in headers or not row["structure"]["entrypoints"]
                or sha(data) != item["after"] or item["before"] != row["sha256"]
                or row["baseline"]["sha256"] != item["local_ncs"]
                or item["pair"]["before_bytes"] != item["pair"]["after_bytes"]
                or item["pair"]["first_difference"] is not None):
            raise ValueError(f"Inconsistent evidence for {key}")
        if digest != item["after"] and digest in (item["before"], prior.get(key)):
            pending.append((target, data))
        elif digest != item["after"]:
            raise ValueError(f"Unrecognized working copy: {key}")
        counts = Counter(r["rule"] for r in item["rules"])
        rules = ",".join(f"{rule}={n}" for rule,n in sorted(counts.items()))
        peer = next((r["source"] for r in item["rules"] if r["rule"] == "same_name_and_build"), "")
        lines.append("\t".join((key, item["before"], item["after"], item["local_ncs"], rules, peer)))
    return pending, ("\n".join(lines)+"\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--apply", action="store_true", help="Update the verified NSS files and ledger")
    parser.add_argument("--previous", type=Path, help="Upgrade a fully applied prior recovery")
    args = parser.parse_args()
    previous = None
    ledger = args.corpus / "reconstruction/changes.tsv"
    try:
        pending, data = manifest(args.corpus, args.report, args.output)
    except ValueError:
        if not args.previous:
            raise
        missing, previous = manifest(args.corpus, args.report, args.previous)
        if missing or ledger.read_bytes() != previous:
            raise ValueError("Expected the complete prior recovery")
        pending, data = manifest(args.corpus, args.report, args.output, previous)
    if ledger.is_symlink() or ledger.parent.is_symlink() or (ledger.exists() and ledger.read_bytes() not in (data, previous)):
        raise ValueError("Existing ledger differs from verified output")
    if args.apply:
        for target, contents in pending:
            target.write_bytes(contents)
        ledger.parent.mkdir(exist_ok=True)
        if not ledger.exists() or ledger.read_bytes() != data:
            ledger.write_bytes(data)
    print(len(pending), "NSS files updated" if args.apply else "NSS files would change")


if __name__ == "__main__":
    main()
