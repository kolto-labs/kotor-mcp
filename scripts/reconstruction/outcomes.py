"""Account for each original group by physical path and pre-edit helper name."""

import argparse
from collections import Counter
import csv
import json
from pathlib import Path

from usage import table


def entries(path):
    with path.open(newline="", encoding="utf-8") as stream:
        yield from csv.DictReader(stream, delimiter="\t")


def summarize(initial, resolution):
    history = {(row["path"], row["function"]): row["status"] for row in entries(resolution)}
    for group in entries(initial):
        users = json.loads(group["consumers"])
        statuses = Counter(history[p, name] for p, name in users)
        lifted = sum(statuses[k] for k in
                     ("header_graph", "shared_storage", "shared_variant", "compiled_fingerprint"))
        if lifted == len(users):
            status = "all_moved"
        elif lifted:
            status = "partial"
        elif statuses["baseline_error"] == len(users):
            status = "unbuildable"
        else:
            status = "inline"
        yield (group["game"], group["fingerprint"], status, len(users), lifted,
               statuses["baseline_error"], json.dumps(statuses, sort_keys=True),
               group["example"], group["function"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("initial", "resolution", "output"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    result = list(summarize(args.initial, args.resolution))
    table(args.output, "scope fingerprint outcome occurrences moved unbuildable statuses example function", result)
    print(dict(Counter(row[2] for row in result)), sum(r[4] for r in result), "of", sum(r[3] for r in result))
