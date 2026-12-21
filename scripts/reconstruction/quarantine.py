"""Probe failed TSL integer/object calls without admitting any reconstruction.

Only fresh compiler diagnostics authorize a call-site control. Compare under
the object-parameter hypothesis in a separate tree. Never use a modified
build as evidence of equality to the unbuildable input or retail game.
"""

import argparse
from collections import Counter, defaultdict
import csv
import gzip
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import compiled
import discover
import graph_variants
import helpers
import refine
import resolve
import shared
from artifacts import sha
from provisional import write_snapshot
from restore import cleanup, comments, indent
from structure import functions, placeholder, tokens
from verify import Build, GLOBALS, stage

GAME = "TSL/Vanilla"
ERROR = re.compile(r'\((\d+)\): Error: Type mismatch in argument "(\w+)" of call to "(sub\d+)"')
INTEGER_CONTROLS = ("0", "1", "2147483647")
OBJECT_CONTROLS = ("OBJECT_INVALID", "OBJECT_SELF", "GetFirstPC()")


def site(data, callee, line=None):
    """Require one direct unary literal argument, excluding comments and strings."""
    ts = list(tokens(data.decode("latin1")))
    words = [t.text for t in ts]
    hits = [ts[i+2] for i, w in enumerate(words)
            if w == callee and words[i+1:i+4] == ["(", "OBJECT_INVALID", ")"]
            and (line is None or data.count(b"\n", 0, ts[i].start) + 1 == line)]
    if len(hits) != 1:
        raise ValueError(f"Ambiguous or missing {callee} argument at line {line}")
    return hits[0].start


def diagnosed(data, error):
    m = ERROR.search(error)
    if not m:
        raise ValueError("Expected a helper argument mismatch")
    line, parameter, callee = m.groups()
    ts = list(tokens(data.decode("latin1")))
    defs = [f for f in functions(ts) if f.name == callee]
    if (len(defs) != 1 or [t.text for t in ts[defs[0].start+2:defs[0].body]]
            != ["(", "int", parameter, ")"]):
        raise ValueError("Expected one function with one integer parameter")
    return callee, site(data, callee, int(line))


def replace(data, offset, value):
    if not data.startswith(b"OBJECT_INVALID", offset):
        raise ValueError("Stale argument offset")
    return data[:offset] + value.encode("ascii") + data[offset+len(b"OBJECT_INVALID"):]


def select(ledger):
    groups = defaultdict(dict)
    for row in csv.DictReader(ledger, delimiter="\t"):
        if row["status"] == "baseline_error" and row["game"] == GAME:
            p = row["path"]
            if not p.startswith(GAME + "/") or ".." in Path(p).parts:
                raise ValueError("Unexpected path in resolution ledger")
            groups[p][row["function"]] = row["fingerprint"]
    if not groups:
        raise ValueError("No TSL baseline failures in ledger")
    return dict(sorted(groups.items()))


def hypothesis(path, data, row, group, build):
    baseline = build.compile(path, data, None)
    if (row["sha256"] != sha(data) or baseline != row["baseline"]
            or baseline["status"] != "compile_error"):
        raise ValueError(f"Stale baseline for {path}")
    words, funcs, _ = helpers._header(data)
    fingerprints = shared.fingerprint(words, funcs)
    if any(fingerprints.get(name) != digest for name, digest in group.items()):
        raise ValueError(f"Stale graph for {path}")
    callee, offset = diagnosed(data, baseline["diagnostic"])
    controls = {v: build.compile(path, replace(data, offset, v), None) for v in INTEGER_CONTROLS}
    fix = refine.object_parameters(data)
    if not fix or fix[1]["roots"] != [callee]:
        raise ValueError(f"Opaque argument flow at {path}")
    typed, evidence = fix
    result = build.compile(path, typed, None)
    if "sha256" not in result:
        raise ValueError(f"Object hypothesis cannot compile: {result}")
    return typed, dict(status="unverified", original_source_sha256=row["sha256"],
                       original_ncs_sha256=None, baseline=baseline, callee=callee,
                       offset=offset, integer_probes=controls, hypothesis=evidence,
                       typed_source_sha256=sha(typed), typed_ncs_sha256=result["sha256"],
                       steps=[], comparisons=[])


def lift(inputs, reports, spec, args):
    headers = {f.stem: f.read_bytes() for folder in spec["includes"]
               for f in sorted(Path(folder).glob("*.nss"))}
    headers["nwscript"] = Path(spec["table"]).read_bytes()
    index = resolve.Index(headers)
    typed_rows = {p: dict(sha256=sha(data), baseline=dict(sha256=reports[p]["typed_ncs_sha256"]))
                  for p, data in inputs.items()}
    sources = inputs.copy()

    def check(edits, extra=None):
        pairs = {p: (sources[p], d) for p, d in edits.items()}
        return discover.check(args.verifier, GAME, spec, extra or {}, pairs)

    def apply(edits, notes, extra=None):
        results = check(edits, extra)
        if any(r["status"] != "exact" for r in results.values()):
            raise ValueError(f"Transformation changed a control: {results}")
        for p in edits:
            if any(c not in edits[p] for c in comments(sources[p])):
                raise ValueError("Lost source comment")
            reports[p]["steps"].extend(notes[p])
        sources.update(edits)

    edits, notes = compiled.propose(inputs, typed_rows, GAME, headers, {}, spec, args.kq, args.compiler)
    apply(edits, {p: [note] for p, note in notes.items()})
    matches = {p: helpers.recover(d, headers) for p, d in sources.items()}
    apply({p: indent(cleanup(after)) for p, (after, _) in matches.items()},
          {p: evidence for p, (_, evidence) in matches.items()})
    while True:
        eligible = {p: {f.name for f in helpers._header(d)[1] if placeholder(f.name) == "function"}
                    for p, d in sources.items()}
        edits, notes, hints = resolve.direct(sources, eligible, index, check, defaultdict(dict))
        if not edits:
            break
        apply(edits, notes)
    edits, additions, notes = graph_variants.propose(sources, eligible, typed_rows, GAME,
                                                       set(headers), hints)
    apply(edits, notes, additions)
    return sources, additions


def compare_controls(args, spec, build, typed, lifted, additions, reports):
    stage(build.root / "sources", additions)
    for value in OBJECT_CONTROLS:
        pairs = {}
        for p, data in typed.items():
            record = reports[p]
            target = record["callee"]
            for step in record["steps"]:
                target = step["symbols"].get(target, target)
            before = replace(data, site(data, record["callee"]), value)
            after = replace(lifted[p], site(lifted[p], target), value)
            pairs[p] = before, after
            raw = []
            left = build.compile(p, before, None, raw)
            right = build.compile(p, after, None, raw)
            if len(raw) != 2 or raw[0] != raw[1]:
                raise ValueError(f"Control mismatch {p}: {value}, {left}, {right}")
            if value == "OBJECT_INVALID" and left["sha256"] != record["typed_ncs_sha256"]:
                raise ValueError("The comparison base changed")
            record["comparisons"].append(dict(argument=value, target=target,
                                                left_sha256=left["sha256"], right_sha256=right["sha256"]))
        checks = discover.check(args.verifier, GAME, spec, additions, pairs)
        for p, result in checks.items():
            if result["status"] != "exact":
                raise ValueError(f"Independent control check failed: {p}")
            reports[p]["comparisons"][-1]["control_pair"] = result


def run(args):
    if (any(args.out.resolve().is_relative_to(p.resolve())
            for p in (args.corpus, args.report, args.recovery))
            or any((p / ".git").exists() for p in args.out.resolve().parents)):
        raise ValueError("Quarantine must be outside inputs and checkouts")
    with (args.recovery / "resolution.tsv").open(newline="") as stream:
        groups = select(stream)
    with gzip.open(args.report / "inventory.jsonl.gz") as stream:
        rows = {r["path"]: r for r in map(json.loads, stream) if r["path"] in groups}
    spec = json.loads(args.config.read_bytes())[GAME]
    reports, typed = {}, {}
    with TemporaryDirectory() as tmp:
        build = Build(GAME, spec, Path(tmp), args.compiler.resolve(), args.kq.resolve())
        for p, group in groups.items():
            typed[p], reports[p] = hypothesis(p, (args.corpus / p).read_bytes(), rows[p], group, build)
        lifted, additions = lift(typed, reports, spec, args)
        compare_controls(args, spec, build, typed, lifted, additions, reports)

    counts, families = Counter(), defaultdict(list)
    for p, group in groups.items():
        reports[p]["proposed_source_sha256"] = sha(lifted[p])
        for name, digest in group.items():
            hits = [s for s in reports[p]["steps"] if name in s["symbols"]]
            record = dict(path=p, helper=name, status="unverified")
            if len(hits) == 1:
                step, = hits
                record.update(method=step["rule"], target=step["symbols"][name],
                              header=step.get("include"))
            counts[record.get("method", "inline")] += 1
            families[digest].append(record)
    summary = dict(status="unverified", scripts=len(groups), groups=len(families),
                   hits=sum(counts.values()), methods=dict(counts), generated_headers=len(additions),
                   control_pairs=sum(len(r["comparisons"]) for r in reports.values()))
    report = dict(summary=summary, context=build.context, verifier_sha256=sha(args.verifier.read_bytes()),
                  scripts=reports, families=families)
    files = {Path("unverified") / p: data for p, data in (lifted | additions).items()}
    files[Path("analysis.json")] = (json.dumps(report, indent=2, sort_keys=True) + "\n").encode()
    files[Path("README.md")] = __doc__.encode() + b"\n"
    write_snapshot(args.out, files)
    print(json.dumps(summary, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("corpus", "report", "recovery", "out"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--compiler", type=Path, default=Path("../odynsscomp/target/release/odynsscomp"))
    parser.add_argument("--verifier", type=Path, default=Path("../odynsscomp/target/release/examples/verify_pairs"))
    parser.add_argument("--kq", type=Path, default=Path("target/release/kq"))
    run(parser.parse_args())
