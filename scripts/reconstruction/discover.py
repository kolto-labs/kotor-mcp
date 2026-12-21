"""Identify include implementations shared by independent scripts in a frozen recovery."""

import argparse
from collections import Counter, defaultdict
import gzip
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import flattened
import helpers
import includes
import module_headers
import shared
from artifacts import sha
from batch import encode
from provisional import write_snapshot
from restore import cleanup, comments, compare, indent
from verify import GLOBALS, stage


def library(sources, game, spec, metadata, dependencies):
    globally = GLOBALS[game]
    table = Path(spec["table"]).read_bytes()
    context = metadata["contexts"][game]
    if sha(table) != context["table_sha256"]:
        raise ValueError("Engine table changed")
    headers = {Path(k).stem.lower(): data for k, data in sources.items()
               if Path(k).parent.as_posix() == globally and k in dependencies}
    extra = []
    for root in spec.get("includes", []):
        files = {p.name: p.read_bytes() for p in sorted(Path(root).iterdir())
                 if p.is_file() and p.suffix.lower() == ".nss"}
        extra.append({k: sha(v) for k, v in files.items()})
        for name, data in files.items():
            if globally + "/" + name in dependencies:
                headers.setdefault(Path(name).stem.lower(), data)
    if extra != context["search"][2:]:
        raise ValueError("Include environment changed")
    return {**headers, "nwscript": table}


def families(sources, headers, original):
    """Every matching call graph votes once per distinct original source and ResRef."""
    index = defaultdict(list)
    for path, data in sorted(sources.items()):
        if re.search(rb"\bsub\d+\s*\(", data):
            for old, key, candidate, events in shared.inspect(data, headers):
                index[key].append((path, old, candidate, events))
    result, seeds = {}, defaultdict(dict)
    for key, hits in sorted(index.items()):
        stems = {Path(p).stem.casefold() for p, *_ in hits}
        blobs = {original[p] for p, *_ in hits}
        candidates = sorted({pair for _, _, pair, _ in hits if pair})
        if min(len(stems), len(blobs)) < 2:
            continue
        result[key] = dict(stems=len(stems), sources=len(blobs), candidates=candidates,
                           consumers=[[p, old] for p, old, _, _ in hits],
                           status="conflict" if candidates else "unassigned")
        if len(candidates) == 1:
            result[key]["status"] = "incomplete_graph"
            for p, old, candidate, _ in hits:
                if candidate:
                    seeds[p][old] = (candidate[1], key)
    return result, seeds


def propose(sources, headers, original, probe):
    families_by_id, seeds = families(sources, headers, original)
    trials, plans = {}, {}
    for path, evidence in sorted(seeds.items()):
        data = sources[path]
        mapping = shared.expand(data, headers, {k: n for k, (n, _) in evidence.items()})
        groups = shared.branches(data, evidence, mapping)
        plans[path] = (mapping, groups)
        for name, branch in groups.items():
            key = evidence[name][1]
            if key in trials:
                continue
            changed = shared.substitute(data, {n: mapping[n] for n in branch})
            if changed and changed != data:
                trials[key] = (data, changed)
                families_by_id[key]["representative"] = path
    checked = probe(trials)
    if trials.keys() != checked.keys():
        raise ValueError("Missing representative result")
    for key, pair in checked.items():
        families_by_id[key].update(probe=pair, status=pair["status"])
    edits, notes = {}, {}
    for path, (mapping, groups) in sorted(plans.items()):
        data = sources[path]
        keep, witnesses = set(), []
        for name, branch in groups.items():
            key = seeds[path][name][1]
            if checked.get(key, {}).get("status") == "exact":
                keep.update(branch)
                witnesses.append(key)
        if not keep:
            continue
        symbols = {n: mapping[n] for n in sorted(keep)}
        changed = shared.substitute(data, symbols)
        if changed is None or not all(c in changed for c in comments(data)):
            continue
        graph = shared.library_graph(helpers._closure(helpers._header(data)[0], headers),
                                     headers["nwscript"])
        owners = defaultdict(dict)
        for old, new in symbols.items():
            owners[graph[new][0]][old] = new
        edits[path] = indent(cleanup(changed))
        notes[path] = [dict(rule="shared_calls", include=stem, symbols=names)
                       for stem, names in sorted(owners.items())]
        notes[path][0]["fingerprints"] = sorted(witnesses)
    return edits, notes, families_by_id


def check(verifier, game, spec, dependencies, pairs):
    """Compile both sides at identical paths. Never allow a proposed script to supply an include."""
    if not pairs:
        return {}
    with TemporaryDirectory() as tmp:
        base, edits = Path(tmp)/"base", Path(tmp)/"edits"
        stage(base, dependencies)
        (base/GLOBALS[game]).mkdir(parents=True, exist_ok=True)
        stage(base, {k: v[0] for k, v in pairs.items()})
        stage(edits, {k: v[1] for k, v in pairs.items()})
        results = compare(verifier, base, edits, game, spec)
        if results.keys() != pairs.keys():
            raise ValueError("Verifier coverage mismatch")
        return results


def run_game(game, spec, args, rows, sources, meta, module_deps=None):
    paths = sorted(k for k, r in rows.items() if r["scope"] == game)
    deps = {k for p in paths for k in rows[p]["include_analysis"]["dependencies"]}
    deps.update(k for k in paths if not rows[k]["structure"]["entrypoints"])
    headers = library(sources, game, spec, meta, deps)
    context = {k: sources[k] for k in deps if k in sources}
    context.update(module_deps or {})
    inputs = {p: sources[p] for p in paths if p not in deps and "sha256" in rows[p].get("baseline", {})}

    def probe(trials):
        keys = {game + "/probe/" + k + ".nss": k for k in trials}
        results = check(args.verifier, game, spec, context, {p: trials[k] for p, k in keys.items()})
        return {keys[p]: v for p, v in results.items()}

    proposed, notes, groups = propose(inputs, headers, {p: rows[p]["sha256"] for p in paths}, probe)
    for p, data in inputs.items():
        before = proposed.get(p, data)
        if b"GLOB_" in before:
            after, trail = flattened.recover(before, headers)
            if trail and all(c in after for c in comments(before)):
                proposed[p] = indent(cleanup(after))
                notes.setdefault(p, []).extend(trail)
    modules, additions, trail = module_headers.recover(inputs | proposed)
    for p, after in modules.items():
        proposed[p] = indent(cleanup(after))
        notes.setdefault(p, []).extend(trail[p])
        notes[p][-1]["header_sha256"] = sha(additions[trail[p][-1]["header"]])
    # Never shadow an existing script, implicit dependency or unresolved import.
    taken = {Path(k).stem.lower() for k in paths} | set(headers)
    taken.update(Path(k).stem.lower() for k in context)
    taken.update(imp.lower() for k in paths for imp in rows[k]["include_analysis"]["direct"])
    if any(Path(h).stem.lower() in taken for h in additions):
        raise ValueError("Generated header name collides with existing resource")
    comparisons = check(args.verifier, game, spec, context | additions,
                        {p: (inputs[p], data) for p, data in proposed.items()})
    print(game, len(groups), "repeated helper graphs", Counter(v["status"] for v in comparisons.values()),
          flush=True)
    return proposed, notes, additions, groups, comparisons


def generate(args):
    meta = json.loads((args.report/"run.json").read_bytes())
    with gzip.open(args.report/"inventory.jsonl.gz") as stream:
        rows = {r["path"]: r for r in map(json.loads, stream)}
    sources = {p.relative_to(args.corpus).as_posix(): p.read_bytes()
               for p in sorted(args.corpus.rglob("*.nss"))}
    if rows.keys() != sources.keys() or any(sha(v) != rows[k]["sha256"] for k, v in sources.items()):
        raise ValueError("Expected the unmodified corpus that produced this inventory")
    out, records, generated, diagnostics = {}, {}, {}, {}
    with (args.previous/"decisions.jsonl").open() as stream:
        for item in map(json.loads, stream):
            if item["pair"]["status"] != "exact":
                continue
            p = item["path"]
            data = (args.previous/"accepted"/p).read_bytes()
            if (sha(data) != item["after"] or item["before"] != rows[p]["sha256"]
                    or item["local_ncs"] != rows[p]["baseline"]["sha256"] or p in records):
                raise ValueError(f"Stale prior evidence for {p}")
            sources[p] = out[Path(p)] = data
            records[p] = item
    training = json.loads((args.previous/"training.json").read_bytes())
    if sha(args.verifier.read_bytes()) != training["verifier_sha256"]:
        raise ValueError("Pair verifier changed since initial reconstruction")
    config = json.loads(args.config.read_bytes())
    if config.keys() != meta["contexts"].keys():
        raise ValueError("Scope differs from the original inventory")
    for game, spec in sorted(config.items()):
        proposed, notes, additions, groups, pairs = run_game(game, spec, args, rows, sources, meta)
        diagnostics[game] = dict(families=groups, comparisons=pairs)
        accepted, module_deps = {}, {}
        for p, pair in sorted(pairs.items()):
            if pair["status"] != "exact":
                continue
            record = records.setdefault(p, dict(path=p, before=rows[p]["sha256"],
                                                local_ncs=rows[p]["baseline"]["sha256"], rules=[]))
            record["rules"].extend(notes[p])
            record["after"] = sha(proposed[p])
            record["pair"] = pair
            out[Path(p)] = accepted[p] = proposed[p]
            for note in notes[p]:
                if "header_sha256" in note:
                    name = note["header"]
                    generated[Path(name)] = module_deps[name] = additions[name]
        if args.check_fixed_point:
            again, *_ = run_game(game, spec, args, rows, sources | accepted, meta, module_deps)
            if again:
                raise ValueError(f"{game}: {len(again)} further proposals, starting with {min(again)}")
    args.out.mkdir(exist_ok=True, parents=True)
    write_snapshot(args.out/"accepted", out)
    write_snapshot(args.out/"headers", generated)
    (args.out/"training.json").write_bytes(encode(training))
    (args.out/"decisions.jsonl").write_bytes(b"".join(encode(records[k]) for k in sorted(records)))
    (args.out/"families.json").write_bytes(encode(diagnostics))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("corpus", "report", "previous", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--check-fixed-point", action="store_true",
                        help="Rerun include discovery on accepted sources and fail on further proposals")
    parser.add_argument("--verifier", type=Path, default=Path("../odynsscomp/target/release/examples/verify_pairs"))
    args = parser.parse_args()
    if any(args.out.resolve().is_relative_to(p.resolve()) for p in (args.corpus, args.previous, args.report)):
        parser.error("Use a separate output tree")
    generate(args)
