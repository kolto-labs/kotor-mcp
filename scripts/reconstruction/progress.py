"""Join the baseline census with applied local checks and remaining source evidence."""

import argparse
from collections import Counter, defaultdict
import gzip
import json
from pathlib import Path

from apply_recovery import manifest
from batch import encode
from structure import analyze


def summarize(rows, decisions, corpus):
    totals = defaultdict(Counter)
    for row in rows:
        key = row["path"]
        game = row["scope"]
        if game == "TSL/TSLRCM":
            continue
        stats = totals[game]
        stats["paths"] += 1
        item = decisions.get(key)
        baseline = row.get("baseline", {})
        before = row["structure"]
        after = before
        todo = []
        if item:
            after = analyze((corpus / key).read_bytes().decode("latin1"))
            stats["changed"] += 1
            stats["compared_bytes"] += item["pair"]["before_bytes"]
            stats.update("rule_" + r["rule"] for r in item["rules"])
            if before["includes"] != after["includes"]:
                stats["changed_includes"] += 1
                todo.append("confirm_direct_dependencies")
        if not before["entrypoints"]:
            todo.append("check_with_consumers")
        elif "sha256" not in baseline:
            todo.append("resolve_baseline_build")
        if after["placeholders"]:
            todo.append("resolve_placeholder_bindings")
        for prefix, data in (("before_", before), ("after_", after)):
            stats[prefix + "placeholder_files"] += bool(data["placeholders"])
            stats[prefix + "placeholder_tokens"] += sum(data["placeholders"].values())
            stats[prefix + "includes"] += bool(data["includes"])
            stats[prefix + "anonymous_functions"] += bool(data["placeholders"].get("function"))
            stats[prefix + "anonymous_globals"] += bool(data["placeholders"].get("global"))
        status = ("local_bytes_equal" if item else "unchanged" if "sha256" in baseline
                  else baseline.get("status", "no_entrypoint"))
        stats[status] += 1
        yield dict(path=key, scope=game, status=status,
                   source_sha256=row["sha256"], current_sha256=item["after"] if item else row["sha256"],
                   baseline_ncs_sha256=baseline.get("sha256"),
                   rebuilt_ncs_sha256=item["local_ncs"] if item else None,
                   diagnostic=baseline.get("diagnostic"), original=row["original"],
                   identity=row["source_identity"], includes=after["includes"],
                   placeholders=after["placeholders"], flags=after["flags"],
                   rules=sorted({r["rule"] for r in item["rules"]}) if item else [],
                   remaining=todo)
    yield dict(sorted(totals.items()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("corpus", "report", "output", "dest"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    pending, ledger = manifest(args.corpus, args.report, args.output)
    if pending or (args.corpus / "reconstruction/changes.tsv").read_bytes() != ledger:
        raise ValueError("Expected the fully applied checkout and its matching ledger")
    with (args.output / "decisions.jsonl").open() as stream:
        accepted = {d["path"]: d for d in map(json.loads, stream) if d["pair"]["status"] == "exact"}
    args.dest.mkdir(parents=True, exist_ok=True)
    with gzip.open(args.report / "inventory.jsonl.gz") as rows, (args.dest / "progress.jsonl.gz").open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as out:
            for record in summarize(map(json.loads, rows), accepted, args.corpus):
                if "path" in record:
                    out.write(encode(record))
                else:
                    (args.dest / "totals.json").write_text(json.dumps(record, indent=2, sort_keys=True)+"\n")


if __name__ == "__main__":
    main()
