"""Report direct and inherited imports, plus unidentified shared code kept inline."""

import argparse
from collections import Counter, defaultdict
import csv
import gzip
import json
from pathlib import Path
import re

from artifacts import sha
import catalog
import helpers
import includes
import shared
from verify import GLOBALS


def reach(path, imports, global_dir):
    """Follow local, entry-directory and global lookup order, without merging ResRefs."""
    entry = Path(path).parent
    seen = {}
    direct = []

    def visit(current, stack):
        if current in stack:
            raise ValueError(f"Include cycle in {path}: {current}")
        for name in imports[current]:
            choices = [str(d / (name.lower() + ".nss")).lower()
                       for d in (Path(current).parent, entry, Path(global_dir))]
            child = next((k for k in choices if k in imports), None)
            if child is None:
                raise ValueError(f"Missing {name} in {current}")
            if current == path.lower():
                direct.append(child)
            if child not in seen:
                seen[child] = None
                visit(child, stack | {current})
            elif child in stack:
                raise ValueError(f"Include cycle in {path}: {child}")

    visit(path.lower(), set())
    return direct, [k for k in seen if k not in direct]


def possible_owners(headers):
    """Index distinctive diagnostic strings. A message can survive changes in the body."""
    owners = defaultdict(set)
    for key, data in headers.items():
        w, funcs, _ = helpers._header(data)
        for f in funcs:
            for word in w[f.body+1:f.end-1]:
                if word.startswith('"') and len(word) >= 14:
                    owners[word].add((key, f.name))
    return {t: next(iter(v)) for t, v in owners.items() if len(v) == 1}


def prior_candidates(families):
    """Index previous observations by source and symbol as child rewrites change hashes."""
    index = {}
    for key, group in sorted(families.items()):
        if len(group["candidates"]) != 1 or group["status"] not in {"different", "incomplete_graph"}:
            continue
        for path, name in group["consumers"]:
            index[path, name] = (key, *group["candidates"][0], group["status"])
    return index


def residuals(sources, rows, headers, game, families=None):
    literals = possible_owners(headers)
    prior = prior_candidates(families or {})
    candidates, support = defaultdict(set), defaultdict(list)
    signatures = {}
    for p, data in sorted(sources.items()):
        if not re.search(rb"\bsub\d+\s*\(", data):
            continue
        w, funcs, _ = helpers._header(data)
        graph = shared.fingerprint(w, funcs)
        for f in funcs:
            if f.name not in graph or f.end-f.body < 12:
                continue
            key = graph[f.name]
            support[key].append((p, f.name))
            for t in set(w[f.body+1:f.end-1]) & literals.keys():
                signatures[key] = shared.signature(w, f, ())
                candidates[key].add((*literals[t], t))
    for key, hits in sorted(support.items()):
        stems = {Path(p).stem.lower() for p, _ in hits}
        blobs = {rows[p]["sha256"] for p, _ in hits}
        if min(len(stems), len(blobs)) < 2:
            continue
        evidence = candidates[key]
        claims = {(owner, name) for owner, name, _ in evidence}
        hint = next(iter(claims)) if len(claims) == 1 else ("", "")
        types = ""
        if hint[0]:
            w, funcs, _ = helpers._header(headers[hint[0]])
            found = [shared.signature(w, f, ()) for f in funcs if f.name == hint[1]]
            types = "unknown"
            if len(found) == 1 and found[0] and signatures[key]:
                types = "same" if found[0][:2] == signatures[key][:2] else "different"
        # Preserve the failed trial independently of any literal-based suggestion.
        trials = Counter(prior[pair] for pair in hits if pair in prior)
        trial = [*next(iter(trials)), sum(trials.values())] if len(trials) == 1 else [""] * 5
        yield [game, key, len(stems), len(blobs), *hint, types, len(evidence), *trial, hits[0][0], hits[0][1],
               json.dumps(hits, separators=(",", ":"))]


def table(path, fields, rows):
    with path.open("w", newline="", encoding="utf8") as output:
        writer = csv.writer(output, delimiter="\t", lineterminator="\n")
        writer.writerow(fields.split())
        writer.writerows(rows)


def alternatives(game, library, generated, engine):
    """Describe body matches across the game, independent of local visibility."""
    constants, defaults, _ = helpers._index(tuple(sorted(library.items())), engine)
    names = defaultdict(set)

    def signatures(data):
        words, functions, _ = helpers._header(data)
        for fn in functions:
            yield fn.name, helpers._signature(words, fn, constants, defaults)

    for path, data in sorted(library.items()):
        for name, signature in signatures(data):
            if signature and not helpers.placeholder(name):
                names[signature].add(f"{path}::{name}")
    for path, data in sorted(generated.items()):
        for name, signature in signatures(data):
            matches = sorted(names.get(signature, ()))
            status = ("ambiguous_library_alias" if len(matches) > 1 else
                      "one_candidate" if matches else "no_match" if signature else "unsupported")
            yield [game, path, name, status, len(matches), json.dumps(matches, separators=(",", ":"))]


def run(args):
    with gzip.open(args.report/"inventory.jsonl.gz") as f:
        rows = {r["path"]:r for r in map(json.loads, f)}
    with (args.recovery/"decisions.jsonl").open() as f:
        edits = {r["path"]:r for r in map(json.loads, f) if r["pair"]["status"] == "exact"}
    with (args.report/"run.json").open() as f:
        meta = json.load(f)
    with (args.recovery/"families.json").open() as f:
        diagnostics = json.load(f)
    usage, mapped, pending = [], [], []
    candidates = []
    documents, provenance, dependencies = {}, {}, {}
    for game, spec in sorted(json.loads(args.config.read_bytes()).items()):
        files = {p: (args.corpus/p).read_bytes() for p in sorted(rows) if rows[p]["scope"] == game}
        origins = {p:"checkout" for p in files}
        consumers, aliases = {}, {}
        for p, data in list(files.items()):
            if sha(data) != edits.get(p, {}).get("after", rows[p]["sha256"]):
                raise ValueError(f"Unexpected input: {p}")
            if rows[p]["structure"]["entrypoints"]:
                consumers[p] = data
            for item in edits.get(p, {}).get("rules", []):
                if "header_sha256" in item:
                    key = item["header"]
                    files[key] = (args.corpus/key).read_bytes()
                    if sha(files[key]) != item["header_sha256"]:
                        raise ValueError(f"Unexpected generated header: {key}")
                    aliases[key] = item["logical_header"]
                    origins[key] = "reconstructed"
        for directory in spec.get("includes", []):
            for file in sorted(Path(directory).glob("*.nss")):
                name = GLOBALS[game] + "/" + file.name
                if name not in files:
                    files[name] = file.read_bytes()
                    if sha(files[name]) != meta["supplemental"].get(name):
                        raise ValueError(f"Unexpected supplemental header: {file}")
                    origins[name] = "supplemental"
        library = {p: data for p, data in files.items() if p not in consumers and p not in aliases}
        candidates.extend(alternatives(game, library, {p: files[p] for p in aliases},
                                       Path(spec["table"]).read_bytes()))
        paths = {p.lower():p for p in files}
        if len(paths) != len(files):
            raise ValueError("Case-dependent include lookup")
        if args.database:
            documents.update(files)
            provenance.update(origins)
        imports = {p.lower(): includes._direct(data) for p, data in files.items()}
        direct_counts, nested_counts, original_counts = Counter(), Counter(), Counter()
        for p in consumers:
            direct, nested = reach(p, imports, GLOBALS[game])
            if args.database:
                dependencies[p] = [(paths[k], 1) for k in direct] + [(paths[k], 0) for k in nested]
            direct_counts.update(set(direct))
            nested_counts.update(nested)
            before = rows[p]["include_analysis"]["direct"]
            original_counts.update(set(x.lower() for x in before))
            if direct or before:
                mapped.append([p, ",".join(before), ",".join(imports[p.lower()]),
                               ",".join(Path(k).stem for k in nested)])
        headers = {}
        for key in sorted(direct_counts.keys() | nested_counts.keys()):
            path = paths[key]
            if origins[path] != "reconstructed":
                headers[path] = files[path]
            usage.append([game, aliases.get(path, Path(path).stem), path, origins[path],
                          original_counts[Path(key).stem], direct_counts[key], nested_counts[key],
                          ",".join(imports[key]), sha(files[path])])
        pending.extend(residuals(consumers, rows, headers, game, diagnostics[game]["families"]))
    args.out.mkdir(parents=True, exist_ok=True)
    table(args.out/"helper-alternatives.tsv", "game path symbol status count candidates", candidates)
    table(args.out/"include-usage.tsv",
          "game logical_header path evidence baseline_direct direct inherited_only dependencies sha256", usage)
    table(args.out/"include-map.tsv", "script baseline_direct direct inherited_only", mapped)
    table(args.out/"inline-families.tsv",
          "game fingerprint resrefs source_hashes possible_header possible_function declared_types "
          "unique_literals prior_fingerprint prior_header prior_function prior_status prior_hits "
          "example function consumers", pending)
    if args.database:
        dirty = catalog.refresh(args.database, documents, provenance, dependencies, edits, meta["contexts"])
        print(len(dirty), "entry points invalidated by source, binding or configuration changes")
    print(len(usage), "headers,", len(mapped), "consumers,", len(pending), "inline families")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("corpus", "report", "recovery", "out"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--database", type=Path, help="Refresh a local SQLite source and dependency index")
    run(parser.parse_args())
