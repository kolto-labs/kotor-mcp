"""Second-pass hypotheses for unresolved compiler errors. Never edit the corpus."""

import argparse
from collections import defaultdict
import gzip
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory

from artifacts import sha, scope
from batch import encode
from provisional import write_snapshot
from structure import functions, tokens
from verify import Build, GLOBALS, stage


def object_parameters(data):
    """Propagate explicit object constants along direct unary helper arguments."""
    ts = list(tokens(data.decode("latin1")))
    w = [t.text for t in ts]
    funcs = list(functions(ts))
    eligible = {}
    for f in funcs:
        if (re.fullmatch(r"sub\d+", f.name) and w[f.start+2:f.body] == ["(", "int", "intParam1", ")"]
                and f.name not in eligible):
            eligible[f.name] = f
    edges = defaultdict(set)
    roots, blocked = set(), set()
    for f in funcs:
        for i in range(f.body+1, f.end):
            callee = w[i]
            if callee not in eligible or w[i+1:i+2] != ["("]:
                continue
            arg = w[i+2]
            if i + 3 >= f.end or w[i+3] != ")":
                blocked.add(callee)
            elif arg in ("OBJECT_INVALID", "OBJECT_SELF"):
                roots.add(callee)
            elif f.name in eligible and arg == "intParam1":
                edges[f.name].add(callee)
                edges[callee].add(f.name)
            else:
                blocked.add(callee)
    selected = set()
    for root in sorted(roots):
        group, pending = set(), [root]
        while pending:
            name = pending.pop()
            if name not in group:
                group.add(name)
                pending.extend(edges[name] - group)
        if not group.intersection(blocked):
            selected.update(group)
    if not selected:
        return None
    edits = []
    for i, word in enumerate(w):
        if word in selected and w[i+1:i+5] == ["(", "int", "intParam1", ")"]:
            edits.append(ts[i+2])
    for t in reversed(edits):
        data = data[:t.start] + b"object" + data[t.end:]
    return data, {"rule": "unary_object_flow", "roots": sorted(roots & selected),
                  "functions": sorted(selected), "offsets": [t.start for t in edits]}


def missing_includes(data, diagnostic, headers):
    match = re.search(r'Undeclared identifier "(\w+)"', diagnostic)
    if not match:
        return
    # Require a missing function definition. Rank no candidate above another.
    missing = match[1]
    words = {t.text for t in tokens(data.decode("latin1"))}
    eol = b"\r\n" if b"\r\n" in data else b"\n"
    for name, (defined, closure) in sorted(headers.items()):
        if missing not in defined:
            continue
        for header in sorted(closure):
            if header == name or words.intersection(headers[header][0]):
                directive = b'#include "' + header.encode("ascii") + b'"' + eol
                yield directive + data, {"rule": "missing_definition", "symbol": missing,
                                         "declared_in": name, "include": header}


def library(game, sources):
    headers = {}
    imports = {}
    for path, data in sources.items():
        if Path(path).parent.as_posix() != GLOBALS[game]:
            continue
        ts = list(tokens(data.decode("latin1")))
        defs = {f.name for f in functions(ts)}
        if defs.intersection({"main", "StartingConditional"}):
            continue
        name = Path(path).stem
        depth = 0
        for i, t in enumerate(ts[:-2]):
            depth += (t.text == "{") - (t.text == "}")
            if depth == 0 and t.text == "int" and ts[i+2].text == "=":
                defs.add(ts[i+1].text)
        headers[name] = (defs, {name})
        imports[name] = {ts[i+2].text.strip('"') for i,t in enumerate(ts[:-2])
                         if t.text == "#" and ts[i+1].text == "include"}
    for name, deps in imports.items():
        for dependency in deps.intersection(headers):
            headers[dependency][1].add(name)
    return headers


def refine(corpus, report, config, tmp, compiler, kq):
    meta = json.loads((report / "run.json").read_bytes())
    with gzip.open(report / "inventory.jsonl.gz") as stream:
        rows = list(map(json.loads, stream))
    sources = {p.relative_to(corpus).as_posix(): p.read_bytes()
               for p in sorted(corpus.rglob("*")) if p.suffix.lower() == ".nss" and p.is_file()}
    if sorted(sources) != sorted(r["path"] for r in rows):
        raise ValueError("Stale corpus path list")
    if any(sha(sources[r["path"]]) != r["sha256"] for r in rows):
        raise ValueError("Stale source inventory")
    stage(tmp / "sources", sources)
    output, edits = [], {}
    for game, spec in sorted(config.items()):
        build = Build(game, spec, tmp, compiler, kq)
        if build.context != meta["contexts"][game]:
            raise ValueError("Build context changed, rerun batch")
        failures = [r for r in rows if scope(r["path"]) == game and
                    r.get("baseline", {}).get("status") == "compile_error"]
        headers = library(game, sources) if any(
            "Undeclared identifier" in r["baseline"]["diagnostic"] for r in failures) else {}
        for row in failures:
            path = row["path"]
            base = row["baseline"]
            data = sources[path]
            attempts = list(missing_includes(data, base["diagnostic"], headers))
            if "Type mismatch" in base["diagnostic"]:
                fix = object_parameters(data)
                if fix:
                    attempts.append(fix)
            entry = {"path": path, "input_sha256": sha(data), "trials": []}
            for candidate, evidence in attempts:
                key = sha(candidate)
                edits[Path(key + ".nss")] = candidate
                result = build.check(path, data, candidate, True)
                if result["original"] != row["original"] or result["baseline"] != base:
                    raise ValueError("Reference or baseline changed")
                entry["trials"].append(dict(sha256=key, evidence=evidence, build=result["proposal"]))
            output.append(entry)
    return output, edits


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("config", type=Path)
    parser.add_argument("--compiler", type=Path, default=Path("../odynsscomp/target/release/odynsscomp"))
    parser.add_argument("--kq", type=Path, default=Path("target/debug/kq"))
    args = parser.parse_args()
    with TemporaryDirectory() as tmp:
        output, edits = refine(args.corpus, args.report, json.loads(args.config.read_bytes()),
                               Path(tmp), args.compiler.resolve(), args.kq.resolve())
    write_snapshot(args.report / "trials", edits)
    (args.report / "trials.jsonl").write_bytes(b"".join(map(encode, output)))
