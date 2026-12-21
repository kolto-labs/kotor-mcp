"""Probe all typed library alternatives for retained, buildable occurrences."""

import argparse
import gzip
import json
from pathlib import Path

from artifacts import sha
from discover import library, check
import helpers
from outcomes import entries
from resolve import Index, render
from usage import table
from verify import GLOBALS


def proposals(data, name, index):
    words, functions, _ = helpers._header(data)
    matches = [fn for fn in functions if fn.name == name]
    if len(matches) != 1:
        raise ValueError(f"Missing or overloaded helper {name}")
    signature = helpers._signature(words, matches[0], index.constants, index.defaults)
    reachable = dict(helpers._closure(words, index.headers))
    for stem, symbol in sorted(set(index.bodies.get(signature, ()))):
        yield stem, symbol, stem in reachable, render(data, {name: (stem, symbol)}, reachable)


def run(args):
    with gzip.open(args.report/"inventory.jsonl.gz") as stream:
        rows = {r["path"]: r for r in map(json.loads, stream)}
    meta = json.loads((args.report/"run.json").read_bytes())
    tracked = {(p, n) for group in entries(args.initial) for p, n in json.loads(group["consumers"])}
    pending = {(r["path"], r["function"]) for r in entries(args.output/"resolution.tsv")
               if r["status"] in ("ambiguous", "no_longer_repeated")} & tracked
    for game, spec in sorted(json.loads(args.config.read_bytes()).items()):
        paths = [p for p in rows if rows[p]["scope"] == game]
        deps = {h for p in paths for h in rows[p]["include_analysis"]["dependencies"]}
        deps.update(p for p in paths if not rows[p]["structure"]["entrypoints"])
        deps.update(meta.get("supplemental", {}))
        context = {p: (args.original/p).read_bytes() for p in sorted(deps) if p in rows}
        index = Index(library(context, game, spec, meta, deps))
        root = args.output/"headers"
        for file in sorted((root/game).rglob("*.nss")):
            context[file.relative_to(root).as_posix()] = file.read_bytes()
            if file.parent == root/GLOBALS[game]:
                index.headers[file.stem] = context[file.relative_to(root).as_posix()]
        for p, name in sorted(pending):
            if rows[p]["scope"] != game:
                continue
            source = args.output/"accepted"/p
            data = (source if source.exists() else args.original/p).read_bytes()
            candidates = list(proposals(data, name, index))
            if not candidates:
                yield p, name, "", "", "", "no_typed_match", ""
            for stem, symbol, visible, after in candidates:
                status = "cannot_render"
                if after:
                    result = check(args.verifier, game, spec, context, {p: (data, after)})[p]
                    status = result["status"]
                yield p, name, stem, symbol, int(visible), status, sha(after) if after else ""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("original", "report", "initial", "output", "tsv"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--verifier", type=Path, default=Path("../odynsscomp/target/release/examples/verify_pairs"))
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    args = parser.parse_args()
    table(args.tsv, "path function header symbol visible status candidate_sha256", list(run(args)))
