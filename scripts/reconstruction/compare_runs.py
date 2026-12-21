"""Join two kq batch reports to prior and merged vanilla runs by exact resource path."""

import argparse
import csv
import gzip
import json
from pathlib import Path


def unique(rows, key):
    result = {}
    for row in rows:
        name = row[key]
        if name in result:
            raise ValueError(f"Duplicate resource {name}")
        result[name] = row
    return result


def snapshot(directory):
    with gzip.open(directory/"progress.jsonl.gz") as stream:
        progress = unique(map(json.loads, stream), "path")
    with (directory/"include-map.tsv").open(newline="") as stream:
        directives = unique(csv.DictReader(stream, delimiter="\t"), "script")
    if not directives.keys() <= progress.keys():
        raise ValueError("Unrecognized include-map paths")
    return progress, directives


def compare(k1, tsl, prior, merged):
    left, imports = snapshot(prior)
    right, after = snapshot(merged)
    if left.keys() != right.keys():
        raise ValueError("Vanilla inventory changed")
    controls = {}
    for prefix, path, game in [("K1/", k1, 1), ("TSL/", tsl, 2)]:
        data = json.loads(path.read_bytes())
        if data["game"] != game:
            raise ValueError(f"Wrong game in {path}")
        for name, item in unique(data["scripts"], "name").items():
            controls[prefix + name] = item
    if {p for p in controls if not p.startswith("TSL/TSLRCM/")} != right.keys():
        raise ValueError("Control report must cover all vanilla paths")
    yield ("path", "source_sha256", "control_status", "control_ncs_sha256", "control_added",
           "baseline_direct", "prior_direct", "merged_direct", "merged_inherited",
           "prior_status", "merged_status", "local_ncs_sha256", "source_delta", "rules")
    for p, r in sorted(right.items()):
        old = left[p]
        item = controls[p]
        a = imports.get(p, {})
        b = after.get(p, {})
        if (old["source_sha256"] != r["source_sha256"] or
                old["baseline_ncs_sha256"] != r["baseline_ncs_sha256"] or
                a.get("baseline_direct", "") != b.get("baseline_direct", "")):
            raise ValueError(f"Conflicting baseline for {p}")
        yield (p, r["source_sha256"], item["status"], item["baseline_sha256"],
               ",".join(item["includes_recovered"]), b.get("baseline_direct"), a.get("direct"),
               b.get("direct"), b.get("inherited_only"), old["status"], r["status"],
               r["baseline_ncs_sha256"], int(old["current_sha256"] != r["current_sha256"]),
               ",".join(r["rules"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("k1_control", "tsl_control", "prior_progress", "merged_progress", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    result = list(compare(args.k1_control, args.tsl_control, args.prior_progress, args.merged_progress))
    with args.output.open("x", newline="", encoding="utf-8") as stream:
        csv.writer(stream, delimiter="\t", lineterminator="\n").writerows(result)
