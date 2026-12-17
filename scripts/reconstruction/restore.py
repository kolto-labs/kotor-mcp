"""Generate and byte-check a sparse corpus reconstruction from a pinned census."""

import argparse
from collections import Counter, defaultdict
import gzip
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

import anchors
import blocks
import callers
import helpers
import includes
import names
import parents
import wrappers
import residual
from artifacts import sha
from batch import encode
from provisional import write_snapshot
from structure import tokens
from verify import GLOBALS, stage


def priors(rows):
    """Count distinct source blobs, not copies of the same file in different modules."""
    direct, closure = Counter(), Counter()
    seen = set()
    for r in rows:
        if not r["structure"]["entrypoints"] or r["sha256"] in seen:
            continue
        seen.add(r["sha256"])
        inc = r["include_analysis"]
        direct.update(set(n.lower() for n in inc["direct"]))
        closure.update(set(Path(n).stem.lower() for n in inc["dependencies"]))
    return {key: dict(direct=direct[key], total=n, score=round((direct[key]+1)/(n+2), 6))
            for key, n in sorted(closure.items())}


def donors(rows):
    """Keep only unambiguous data scripts that already use named source."""
    by_key = defaultdict(list)
    for r in rows:
        src = r["structure"]
        if (src["entrypoints"] and src["includes"] and not src["placeholders"]
                and "/Data/" in r["path"] and "sha256" in r.get("baseline", {})):
            by_key[identity(r)].append(r["path"])
    return {key: paths[0] for key, paths in by_key.items() if len(paths) == 1}


def identity(row):
    return row["scope"], Path(row["path"]).name.casefold(), row["baseline"]["sha256"]


def cleanup(data):
    """Remove empty generated sections and whitespace left behind by excision."""
    lines = data.splitlines()
    out = []
    for line in lines:
        if line.strip() in (b"// Globals", b"// Prototypes"):
            continue
        if line.lstrip().startswith(b"#include "):
            line = line.strip()
            if len(out) >= 2 and not out[-1] and out[-2].startswith(b"#include "):
                out.pop()
        if (line.strip() and len(out) >= 2 and not out[-1] and
                all(re.fullmatch(rb"\w+ sub\d+\(.*\);", s) for s in (out[-2], line))):
            out.pop()
        if line.strip() or (out and out[-1]):
            out.append(line.rstrip())
    return b"\r\n".join(out).strip(b"\r\n") + b"\r\n"


def indent(data):
    """Drop the decompiler's extra column before tab-indented code."""
    if not re.search(rb"(?m)^[ \t]* \t", data):
        return data
    lines = []
    for line in data.splitlines(keepends=True):
        prefix = line[:len(line) - len(line.lstrip(b" \t"))]
        if b" \t" in prefix:
            line = re.sub(rb" +(?=\t)", b"", prefix) + line[len(prefix):]
        elif prefix == b" ":
            line = line[1:]
        lines.append(line)
    return b"".join(lines)


def comments(data):
    """Never overwrite a historical caveat or hand-authored inline note."""
    return [m[0].strip() for m in re.finditer(rb'"[^"\r\n]*"|//[^\r\n]*|/\*.*?\*/', data, re.S)
            if m[0].startswith(b"/") and m[0].strip() not in (b"// Globals", b"// Prototypes")]


def infer(row, data, sources, report, headers, model, peers, stats):
    path = row["path"]
    peer = peers.get(identity(row))
    if peer and not comments(data):
        donor = sources[peer]
        # A header with an author/date belongs to the donor. Do not transplant it.
        start = next(tokens(donor.decode("latin1"))).start
        return cleanup(donor[start:]), [dict(rule="same_name_and_build", source=peer, sha256=sha(donor))]

    proposal, evidence = data, []
    if row.get("same_as_local_build"):
        proposal = (report / "candidates" / path).read_bytes()
        if sha(proposal) != row["candidate_sha256"]:
            raise ValueError(f"Stale proposal: {path}")
        for item in row["include_analysis"]["candidates"]:
            key = Path(item["path"]).stem.lower()
            evidence.append(dict(rule="leaf", include=key, symbols=item["symbols"]))
        evidence.extend(row.get("repairs", []))
    elif row["structure"]["placeholders"].get("global"):
        proposal, evidence = blocks.recover(data, headers)

    if b"#" in proposal:
        proposal, extra = parents.recover(proposal, headers)
        evidence.extend(extra)
        # Where only a transitive dependency has been identified, do not
        # promote it to a direct include without support in other scripts.
        for dep in includes._direct(proposal):
            prior = stats.get(dep.lower())
            if prior and prior["score"] < 0.05 and dep not in row["structure"]["includes"]:
                proposal, evidence = data, []
                break
        proposal, extra = helpers.recover(proposal, headers)
        evidence.extend(extra)
        if evidence:
            proposal, extra = wrappers.recover(proposal, headers)
            evidence.extend(extra)
    proposal, local = names.recover(proposal, model)
    if evidence:
        proposal = cleanup(proposal)
    if any(c not in proposal for c in comments(data)):
        return data, []
    return proposal, evidence + local


def inspect_game(game, rows, sources, report, spec, meta, model=None):
    root = GLOBALS[game] + "/"
    headers = {Path(p).stem.lower(): data for p, data in sources.items()
               if p.startswith(root)}
    known = {Path(p).stem.lower() for r in rows for p in r["include_analysis"]["dependencies"]}
    headers = {k:v for k,v in headers.items() if k in known}
    for directory in spec.get("includes", []):
        for p in sorted(Path(directory).glob("*.nss")):
            if p.stem.lower() in known and p.stem.lower() not in headers:
                data = p.read_bytes()
                if meta["supplemental"].get(root + p.name) != sha(data):
                    raise ValueError(f"Supplemental header changed: {p}")
                headers[p.stem.lower()] = data
    headers["nwscript"] = Path(spec["table"]).read_bytes()
    if sha(headers["nwscript"]) != meta["contexts"][game]["table_sha256"]:
        raise ValueError("Unexpected engine table")
    stats = priors(rows)
    peers = donors(rows)
    if model is None:
        model = names.learn({r["path"]: sources[r["path"]] for r in rows})
    edits, notes = {}, {}
    for row in rows:
        path = row["path"]
        if "sha256" not in row.get("baseline", {}) or not (
                row["structure"]["placeholders"] or row.get("repairs")):
            continue
        before = sources[path]
        after, evidence = infer(row, before, sources, report, headers, model, peers, stats)
        if after != before:
            if not evidence:
                raise ValueError(f"No evidence for {path}")
            edits[path] = after
            notes[path] = dict(path=path, before=sha(before), after=sha(after),
                               local_ncs=row["baseline"]["sha256"], rules=evidence)
    support = defaultdict(set)
    groups = {}
    for path, data in edits.items():
        if b"GLOB_" not in data:
            continue
        _, direct, fields = residual.layout(data)
        if len(fields) >= 8:
            key = direct, tuple(map(residual.value, fields))
            support[key].add(notes[path]["before"])
            groups[path] = key
    for path, key in groups.items():
        after, evidence = residual.recover(edits[path], headers, stats, len(support[key]))
        if evidence:
            after, extra = helpers.recover(after, headers)
            after = cleanup(after)
            if all(c in after for c in comments(sources[path])):
                notes[path]["rules"].extend(evidence + extra)
                notes[path]["after"] = sha(after)
                edits[path] = after
    calls = callers.learn((r["sha256"], sources[r["path"]]) for r in rows
                          if "sha256" in r.get("baseline", {}) and not r["structure"]["placeholders"])
    for path, data in edits.items():
        revised, evidence = callers.recover(data, headers, calls)
        if evidence and all(c in revised for c in comments(data)):
            data = cleanup(revised)
            notes[path]["rules"].extend(evidence)
        data = indent(data)
        revised, evidence = anchors.recover(data, headers)
        if evidence:
            revised, extra = helpers.recover(revised, headers)
            if all(c in revised for c in comments(data)):
                data = cleanup(revised)
                notes[path]["rules"].extend(evidence + extra)
        edits[path] = indent(data)
        notes[path]["after"] = sha(edits[path])
    context = names.learn({r["path"]: sources[r["path"]] for r in rows}, context=True)
    contextualize(rows, sources, edits, notes, context)
    return edits, notes, {"priors": stats, "model": model, "calls": calls, "context": context}


def contextualize(rows, sources, edits, notes, context):
    """Apply only additional, non-conflicting bindings using the frozen baseline model."""
    for row in rows:
        if "sha256" not in row.get("baseline", {}) or not row["structure"]["placeholders"].get("local"):
            continue
        path = row["path"]
        data = edits.get(path, sources[path])
        revised, extra = names.recover(data, context)
        if extra:
            revised = indent(revised)
            notes.setdefault(path, dict(path=path, before=row["sha256"],
                                        local_ncs=row["baseline"]["sha256"], rules=[]))
            notes[path]["after"] = sha(revised)
            notes[path]["rules"].extend(extra)
            edits[path] = revised


def compare(verifier, corpus, staged, game, spec):
    args = [verifier, corpus/game, staged/game, spec["table"], "1" if game=="K1" else "2",
            Path(GLOBALS[game]).relative_to(game), *spec.get("includes", [])]
    result = subprocess.check_output(args)
    return {game + "/" + r.pop("path"): r for r in map(json.loads, result.splitlines())}


def generate(args):
    meta = json.loads((args.report / "run.json").read_bytes())
    config = json.loads(args.config.read_bytes())
    with gzip.open(args.report / "inventory.jsonl.gz") as stream:
        rows = list(map(json.loads, stream))
    sources = {p.relative_to(args.corpus).as_posix():p.read_bytes()
               for p in sorted(args.corpus.rglob("*.nss")) if p.is_file()}
    if sorted(sources) != sorted(row["path"] for row in rows):
        raise ValueError("Corpus path set changed")
    if any(sha(sources[r["path"]]) != r["sha256"] for r in rows):
        raise ValueError("Reproduce proposals against the original input revision")
    output = {}
    records = []
    summary = {"revision": meta["corpus"], "verifier_sha256": sha(args.verifier.read_bytes())}
    for game, spec in sorted(config.items()):
        group = [r for r in rows if r["scope"] == game]
        model = None
        if args.models:
            model = json.loads((args.models / ("names-"+game.split("/")[0]+".json")).read_bytes())
        edits, notes, training = inspect_game(game, group, sources, args.report, spec, meta, model)
        summary[game] = training
        if not edits:
            continue
        with TemporaryDirectory() as work:
            stage(Path(work), edits)
            comparisons = compare(args.verifier, args.corpus, Path(work), game, spec)
        if comparisons.keys() != edits.keys():
            raise ValueError("Verifier coverage mismatch")
        for path, pair in comparisons.items():
            record = notes[path]
            record["pair"] = pair
            records.append(record)
            if pair["status"] == "exact":
                output[Path(path)] = edits[path]
        print(game, Counter(item["status"] for item in comparisons.values()), flush=True)
    write_snapshot(args.out / "accepted", output)
    (args.out / "decisions.jsonl").write_bytes(b"".join(map(encode, sorted(records, key=lambda r:r["path"]))))
    (args.out / "training.json").write_bytes(encode(summary))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    parser.add_argument("--models", type=Path, help="Reuse previously trained per-game models")
    parser.add_argument("--verifier", type=Path, default=Path("../odynsscomp/target/release/examples/verify_pairs"))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    generate(args)
