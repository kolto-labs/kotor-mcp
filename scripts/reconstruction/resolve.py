"""Resolve residual repeated helper graphs against pinned same-game headers."""

import argparse
from collections import Counter, defaultdict
import csv
import gzip
import json
from pathlib import Path

from apply_recovery import manifest
from artifacts import sha
from batch import encode
import alias_evidence
import compiled
import description_length
import graph_variants
import old_storage
from functools import partial
import context_alias
from discover import check, library
import helpers
from provisional import write_snapshot
from restore import cleanup, comments, indent
import shared
import storage
import overlap
import variants
import usage
from verify import GLOBALS
from structure import placeholder


def trace(words, fn, engine):
    sig = shared.signature(words, fn, engine)
    if sig:
        # Empty strings can be explicit defaults. This lossy index only proposes trials.
        events = tuple(x for x in sig[2] if x != '""')
        if len(events) >= 3 and len(set(events)) >= 2:
            return (*sig[:2], events)


class Index:
    def __init__(self, headers):
        self.headers = headers
        table = headers["nwscript"]
        self.engine = shared.engine_names(table)
        self.bodies = defaultdict(list)
        self.events = defaultdict(list)
        self.types = {}
        lib = tuple(sorted((k, v) for k, v in headers.items() if k != "nwscript"))
        self.constants, self.defaults, _ = helpers._index(lib, table)
        self.literals = usage.possible_owners(dict(lib))
        for stem, data in lib:
            w, funcs, _ = helpers._header(data)
            for f in funcs:
                name = (stem, f.name)
                body = helpers._signature(w, f, self.constants, self.defaults)
                if body:
                    self.bodies[body].append(name)
                events = trace(w, f, self.engine)
                if events:
                    self.events[events].append(name)
                sig = shared.signature(w, f, ())
                if sig:
                    self.types[name] = sig[:2]

    def identify(self, path, data, eligible):
        w, funcs, _ = helpers._header(data)
        reachable = dict(helpers._closure(w, self.headers))
        found, reasons = {}, {}
        for f in funcs:
            if f.name not in eligible:
                continue
            body = helpers._signature(w, f, self.constants, self.defaults)
            candidates = self.bodies.get(body)
            method = "tokens"
            if not candidates:
                candidates = self.events.get(trace(w, f, self.engine), [])
                method = "events"
            choices = [pair for pair in candidates if pair[0] in reachable] or candidates
            if len(choices) == 1:
                found[f.name] = (*choices[0], method)
            elif choices:
                choice = context_alias.choose(path, choices, self.headers) if method == "tokens" else None
                reason = "module_comment"
                if not choice and method == "tokens" and hasattr(self, "aliases"):
                    choice = self.aliases.choose(path, choices, self.headers)
                    reason = "module_lexical"
                if choice:
                    found[f.name] = (*choice, reason)
                else:
                    reasons[f.name] = "ambiguous"
            else:
                owners = {self.literals[t] for t in w[f.body:f.end] if t in self.literals}
                sig = shared.signature(w, f, ())
                if len(owners) == 1 and sig and self.types.get(next(iter(owners))) == sig[:2]:
                    found[f.name] = (*next(iter(owners)), "literal")
                else:
                    reasons[f.name] = "no_unique_match"
        return reachable, found, reasons


def render(data, choices, reachable):
    changed = shared.substitute(data, {n: v[1] for n, v in choices.items()})
    if not changed or not all(c in changed for c in comments(data)):
        return
    eol = b"\r\n" if b"\r\n" in data else b"\n"
    missing = {v[0] for v in choices.values()} - reachable.keys()
    prefix = b"".join(f'#include "{name}"'.encode() + eol for name in sorted(missing))
    return indent(cleanup(prefix + changed))


def direct(sources, eligible, index, verify, reasons):
    plans, trials, hints = {}, {}, {}
    for p, names in sorted(eligible.items()):
        data = sources[p]
        reachable, found, why = index.identify(p, data, names)
        reasons[p].update(why)
        hints[p] = {n: v[:2] for n, v in found.items() if v[2] != "module_lexical"}
        groups = shared.branches(data, found, found) if found else {}
        w, funcs, imports = helpers._header(data)
        graph = shared.fingerprint(w, funcs) if groups else {}
        keys = {}
        for n in found:
            reasons[p][n] = "open_graph" if n not in groups else "collision"
        for name, branch in groups.items():
            selected = {n: found[n] for n in sorted(branch)}
            key = (graph[name], imports, tuple((n, *v) for n, v in selected.items()), Path(p).parent)
            if key not in trials:
                after = render(data, selected, reachable)
                if not after:
                    continue
                trials[key] = (p, after)
            keys[name] = key
        plans[p] = reachable, found, groups, keys
    # Keep each probe in the consumer's actual include search directory.
    results = {}
    batches = []
    for key, (p, after) in trials.items():
        for batch in batches:
            if p not in batch:
                break
        else:
            batch = {}
            batches.append(batch)
        batch[p] = (key, after)
    for batch in batches:
        checks = verify({p: a for p, (_, a) in batch.items()})
        results.update({batch[p][0]: r for p, r in checks.items()})
    edits, notes = {}, {}
    for p, (reachable, found, groups, keys) in plans.items():
        keep = set()
        for name, key in keys.items():
            result = results[key]
            reasons[p][name] = "probe_" + result["status"]
            if result["status"] == "exact":
                keep.update(groups[name])
        if not keep:
            continue
        choices = {n: found[n] for n in sorted(keep)}
        after = render(sources[p], choices, reachable)
        if after:
            edits[p] = after
            notes[p] = [dict(rule="header_graph", include=stem, method=method, symbols={n: target})
                        for n, (stem, target, method) in choices.items()]
        else:
            reasons[p].update(dict.fromkeys(keep, "combined_collision"))
    return edits, notes, hints


def census(sources, rows, headers, game):
    result = defaultdict(dict)
    for group in usage.residuals(sources, rows, headers, game):
        for p, name in json.loads(group[-1]):
            result[p][name] = group[1]
    return dict(result)


def with_callees(sources, eligible):
    """Carry required small local callees even when below the census size floor."""
    result = {}
    for p, roots in eligible.items():
        words, functions, _ = helpers._header(sources[p])
        defs = {f.name: f for f in functions if placeholder(f.name) == "function"}
        names = set(roots)
        queue = sorted(names)
        for name in queue:
            if name in defs:
                for child in shared.links(words, defs[name], defs):
                    if child not in names:
                        names.add(child)
                        queue.append(child)
        result[p] = names
    return result


def run(game, spec, args, rows, meta, records, generated):
    paths = sorted(p for p, r in rows.items() if r["scope"] == game)
    original = {p: (args.corpus/p).read_bytes() for p in paths}
    deps = {h for p in paths for h in rows[p]["include_analysis"]["dependencies"]}
    deps.update(p for p in paths if not rows[p]["structure"]["entrypoints"])
    deps.update(meta.get("supplemental", {}).keys())
    headers = library(original, game, spec, meta, deps)
    headers = {k: v for k, v in headers.items() if k == "nwscript" or not any(
        f.name in {"main", "StartingConditional"} for f in helpers._header(v)[1])}
    context = {k: original[k] for k in deps if k in original}
    context.update({k: v for k, v in generated.items() if k.startswith(game + "/")})
    taken = {Path(k).stem.lower() for k in paths + list(context)} | set(headers)
    taken.update(i.lower() for p in paths for i in rows[p]["include_analysis"]["direct"])
    sources = {p: (args.previous/"accepted"/p).read_bytes() if p in records else original[p]
               for p in paths if p not in deps}
    index = Index(headers)
    if args.expand:
        index.aliases = alias_evidence.AliasEvidence(sources)
    # Generated files participate in lookup, never in the named evidence index.
    headers.update({Path(p).stem: data for p, data in context.items()
                    if p in generated and str(Path(p).parent) == GLOBALS[game]})
    initial = census(sources, rows, headers, game)
    reasons = defaultdict(dict)
    ledger = {}
    changed = set()
    rejected = {}

    def verify(edits, extra=None):
        pairs = {p: (sources[p], data) for p, data in edits.items()}
        keys = {p: (p, sha(a), sha(b)) for p, (a, b) in pairs.items()}
        pending = {p: pair for p, pair in pairs.items() if keys[p] not in rejected or extra}
        checks = check(args.verifier, game, spec, context | (extra or {}), pending)
        if not extra:
            rejected.update({keys[p]: r for p, r in checks.items() if r["status"] != "exact"})
        return {p: checks[p] if p in checks else rejected[keys[p]] for p in pairs}

    edits, additions, notes = storage.propose(sources, rows, game, headers, taken)
    checks = verify(edits, additions)
    failed = {notes[p][0]["header"] for p, r in checks.items() if r["status"] != "exact"}
    for p, data in edits.items():
        k = notes[p][0]["header"]
        if k in failed:
            continue
        generated[k] = context[k] = headers[Path(k).stem] = additions[k]
        taken.add(Path(k).stem.lower())
        record = records.setdefault(p, dict(path=p, before=rows[p]["sha256"],
                                            local_ncs=rows[p]["baseline"]["sha256"], rules=[]))
        record["rules"].extend(notes[p])
        record["after"] = sha(data)
        sources[p] = data
        changed.add(p)
    storage_headers = {r["include"] for p, record in records.items() if p.startswith(game + "/")
                       for r in record["rules"] if r["rule"] == "shared_storage"}
    while args.overlap:
        for key, body, edits, notes in overlap.candidates(sources, rows, game, headers, taken, storage_headers):
            checks = verify(edits, {key: body})
            if any(r["status"] != "exact" for r in checks.values()):
                continue
            stem = Path(key).stem
            generated[key] = context[key] = headers[stem] = body
            taken.add(stem)
            storage_headers.add(stem)
            for p, data in edits.items():
                record = records.setdefault(p, dict(path=p, before=rows[p]["sha256"],
                                                    local_ncs=rows[p]["baseline"]["sha256"], rules=[]))
                record["rules"].append(notes[p])
                record["after"] = sha(data)
                sources[p] = data
                changed.add(p)
            print(game, stem, len(edits), "overlap consumers", flush=True)
            break
        else:
            break
    print(game, len(changed), "storage edits", flush=True)
    fingerprint_hits = set()
    if args.kq:
        edits, notes = compiled.propose(sources, rows, game, headers, generated, spec, args.kq, args.compiler)
        checks = verify(edits)
        for p, data in edits.items():
            if checks[p]["status"] != "exact":
                raise ValueError(f"Independent fingerprint comparison failed for {p}")
            record = records.setdefault(p, dict(path=p, before=rows[p]["sha256"],
                                                local_ncs=rows[p]["baseline"]["sha256"], rules=[]))
            record["rules"].append(notes[p])
            fingerprint_hits.update((p, n) for n in notes[p]["symbols"])
            record["after"] = sha(data)
            sources[p] = data
            changed.add(p)
        print(game, len(edits), "compiled edits", flush=True)
    active = census(sources, rows, headers, game) if changed else initial
    for p, group in initial.items():
        for n, key in group.items():
            ledger[p, n] = key
            reasons[p][n] = "no_longer_repeated"
    while True:
        eligible = {}
        for p, group in active.items():
            for n, fingerprint in group.items():
                ledger.setdefault((p, n), fingerprint)
            if "sha256" in rows[p].get("baseline", {}):
                eligible[p] = set(group)
            else:
                reasons[p].update(dict.fromkeys(group, "baseline_error"))
        edits, notes, hints = direct(sources, eligible, index, verify, reasons)
        additions = {}
        checks = verify(edits)
        if args.expand and not any(r["status"] == "exact" for r in checks.values()):
            edits, notes = old_storage.reuse(sources, eligible, rows, game, records, headers)
            checks = verify(edits)
        if not any(r["status"] == "exact" for r in checks.values()):
            edits, additions, notes = variants.propose(sources, eligible, rows, game, taken, hints, reindent=bool(args.kq))
            checks = verify(edits, additions)
            if args.expand and not any(r["status"] == "exact" for r in checks.values()):
                eligible = with_callees(sources, eligible)
                for p, group in alias_evidence.variant_hints(sources, eligible, index, headers).items():
                    for n, v in group.items():
                        hints.setdefault(p, {}).setdefault(n, v)
                for propose in (partial(old_storage.propose, records=records, index=index),
                                graph_variants.propose, description_length.propose):
                    edits, additions, notes = propose(sources, eligible, rows, game, taken, hints)
                    checks = verify(edits, additions)
                    if any(r["status"] == "exact" for r in checks.values()):
                        break
            if any(Path(k).stem.lower() in taken for k in additions):
                raise ValueError("Variant would shadow an existing resource")
            # Keep support sets intact. Avoid emitting a second copy for failed users next pass.
            failed = {n["header"] for p, r in checks.items() if r["status"] != "exact" for n in notes[p]}
            # Remove whole consumers until every used header retains independent witnesses.
            while True:
                support = defaultdict(set)
                for p, r in checks.items():
                    if r["status"] == "exact":
                        for rule in notes[p]:
                            support[rule["header"]].add(p)
                weak = {k for k, hits in support.items() if min(
                    len({Path(p).stem.lower() for p in hits}), len({rows[p]["sha256"] for p in hits})) < 2}
                weak.update(failed.intersection(support))
                if not weak:
                    break
                for p, r in checks.items():
                    if r["status"] == "exact" and any(n["header"] in weak for n in notes[p]):
                        failed.update(n["header"] for n in notes[p])
                        checks[p] = dict(status="weak_support")
        print(game, len(active), "paths", Counter(r["status"] for r in checks.values()), flush=True)
        accepted = set()
        for p, r in sorted(checks.items()):
            for note in notes[p]:
                for name in note["symbols"]:
                    reasons[p][name] = note["rule"] if r["status"] == "exact" else r["status"]
            if r["status"] != "exact":
                continue
            before, after = sources[p], edits[p]
            removed = {n for rule in notes[p] for n in rule["symbols"]}
            remaining = {f.name for f in helpers._header(after)[1]}
            storage_only = all(rule.get("strategy") == "variant_storage" for rule in notes[p])
            if ((not removed and not storage_only) or not removed <= eligible.get(p, set()) or removed & remaining
                    or not all(c in after for c in comments(before))):
                raise ValueError(f"Unsafe extraction in {p}")
            for note in notes[p]:
                if "header" in note:
                    k = note["header"]
                    generated[k] = context[k] = headers[Path(k).stem] = additions[k]
                    taken.add(Path(k).stem.lower())
            record = records.setdefault(p, dict(path=p, before=rows[p]["sha256"],
                                                local_ncs=rows[p]["baseline"]["sha256"], rules=[]))
            record["rules"].extend(notes[p])
            record["after"] = sha(after)
            sources[p] = after
            accepted.add(p)
        if not accepted:
            break
        changed.update(accepted)
        active = census(sources, rows, headers, game)
    pairs = check(args.verifier, game, spec, context, {p: (original[p], sources[p]) for p in sorted(changed)})
    for p, pair in pairs.items():
        if pair["status"] != "exact":
            raise ValueError(f"Final raw comparison failed for {p}")
        records[p]["pair"] = pair
    findings = []
    for (p, n), key in sorted(ledger.items()):
        status = reasons[p][n]
        if n not in active.get(p, {}) and status not in ("header_graph", "shared_variant", "shared_storage"):
            status = "no_longer_repeated"
        if (p, n) in fingerprint_hits:
            status = "compiled_fingerprint"
        findings.append([game, key, p, n, status])
    print(game, len(changed), "changed", Counter(row[-1] for row in findings), flush=True)
    return {p: sources[p] for p in changed}, findings


def generate(args):
    pending, _ = manifest(args.corpus, args.report, args.previous)
    if len(pending) != sum(1 for d in ("accepted", "headers") for _ in (args.previous/d).rglob("*.nss")):
        raise ValueError("Expected the clean baseline for this inventory")
    meta = json.loads((args.report/"run.json").read_bytes())
    with gzip.open(args.report/"inventory.jsonl.gz") as f:
        rows = {r["path"]: r for r in map(json.loads, f)}
    with (args.previous/"decisions.jsonl").open() as f:
        records = {r["path"]: r for r in map(json.loads, f) if r["pair"]["status"] == "exact"}
    training = json.loads((args.previous/"training.json").read_bytes())
    if sha(args.verifier.read_bytes()) != training["verifier_sha256"]:
        raise ValueError("Pair verifier changed")
    config = json.loads(args.config.read_bytes())
    if config.keys() != meta["contexts"].keys():
        raise ValueError("Scope changed")
    out = {p: (args.previous/"accepted"/p).read_bytes() for p in records}
    root = args.previous/"headers"
    generated = {p.relative_to(root).as_posix(): p.read_bytes() for p in sorted(root.rglob("*.nss"))}
    report = []
    for game, spec in sorted(config.items()):
        edits, findings = run(game, spec, args, rows, meta, records, generated)
        out.update(edits)
        report.extend(findings)
    args.out.mkdir(exist_ok=True, parents=True)
    for name, data in (("accepted", out), ("headers", generated)):
        write_snapshot(args.out/name, {Path(p): v for p, v in data.items()})
    for name in ("training.json", "families.json"):
        (args.out/name).write_bytes((args.previous/name).read_bytes())
    (args.out/"decisions.jsonl").write_bytes(b"".join(encode(records[k]) for k in sorted(records)))
    fields = "game fingerprint path function status"
    prior = args.previous/"resolution.tsv"
    if prior.exists():
        # Keep initial identities and resolved occurrences even when child
        # removal has changed the graph hash or left a single remaining user.
        with prior.open(newline="") as stream:
            history = {(r["path"], r["function"]): [r[k] for k in fields.split()]
                       for r in csv.DictReader(stream, delimiter="\t")}
        for row in report:
            key = tuple(row[2:4])
            if key in history:
                row[1] = history[key][1]
            history[key] = row
        report = [history[k] for k in sorted(history)]
    usage.table(args.out/"resolution.tsv", fields, report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("corpus", "report", "previous", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--expand", action="store_true", help="Resolve shared call graphs and cost-saving isolated helpers")
    parser.add_argument("--kq", type=Path, help="Also resolve anonymous code using compiled fingerprints")
    parser.add_argument("--compiler", type=Path, default=Path("../odynsscomp/target/release/odynsscomp"))
    parser.add_argument("--overlap", action="store_true", help="Resolve supported partial global blocks")
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--verifier", type=Path, default=Path("../odynsscomp/target/release/examples/verify_pairs"))
    args = parser.parse_args()
    if any(args.out.resolve().is_relative_to(p.resolve()) for p in (args.corpus, args.previous, args.report)):
        parser.error("Use a separate output tree")
    generate(args)
