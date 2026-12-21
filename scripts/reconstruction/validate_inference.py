"""Challenge include hypotheses against earlier source edits and local-build peers.

Read a pinned checkout with full history and a diagnostic batch inventory.
This reports agreement with community labels. No claim of retail accuracy.
"""

import argparse
from collections import Counter, defaultdict
import gzip
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import includes
import parents
from artifacts import sha


def history(corpus):
    """Return edits introducing directives, keyed by parent blob and scope."""
    def git(*args, data=None):
        return subprocess.check_output(["git", "-C", corpus, *args], input=data)

    changes = git("log", "HEAD", "--raw", "--no-abbrev", "--no-renames", "--diff-filter=M",
                  "--no-merges", "--format=%H", "-G", "^[[:blank:]]*#[[:blank:]]*include",
                  "--", "K1/*.nss", "TSL/Vanilla/*.nss")
    revisions = []
    for line in changes.decode().splitlines():
        if line.startswith(":"):
            info, path = line.split("\t")
            before, after = info.split()[2:4]
            revisions.append((path, before, after))
    ids = sorted({oid for _, a, b in revisions for oid in (a, b)})
    raw = git("cat-file", "--batch", data="".join(i + "\n" for i in ids).encode())
    pos = 0
    blobs = {}
    for oid in ids:
        end = raw.index(b"\n", pos)
        name, kind, length = raw[pos:end].decode().split()
        if name != oid or kind != "blob":
            raise ValueError(f"Missing blob {oid}")
        pos = end + 1
        blobs[oid] = raw[pos:pos+int(length)]
        pos += int(length) + 1

    cases = defaultdict(lambda: defaultdict(set))
    for path, before, after in revisions:
        direct = tuple(s.lower() for s in includes._direct(blobs[after]))
        if direct and not includes._direct(blobs[before]):
            game = "K1" if path.startswith("K1/") else "TSL/Vanilla"
            cases[game, before][direct].add(after)
    return cases, blobs, {path for path, _, _ in revisions}


def prediction(row):
    return tuple(Path(c["path"]).stem.lower() for c in row["candidates"])


def profile(proposed, direct, closure):
    if proposed == direct:
        return "same_ordered_directives"
    if set(proposed) <= set(direct):
        return "direct_subset_or_different_order"
    if set(proposed) <= closure:
        return "requires_transitive_dependencies"
    return "outside_closure"


def compile_disputes(corpus, compiler, table, context, disputed, blobs):
    """Compare parent, historical edit and prediction under identical K1 inputs."""
    if (sha(compiler.read_bytes()) != context["compiler_sha256"]
            or sha(table.read_bytes()) != context["table_sha256"]):
        raise ValueError("Use the diagnostic compiler and K1 table from the batch")
    stats = Counter()
    with TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        src = tmp / "input.nss"

        def build(data):
            src.write_bytes(data)
            target = tmp / (sha(data) + ".ncs")
            if target.exists():
                return target.read_bytes()
            proc = subprocess.run([compiler.resolve(), "-c", "-g", "1", "--restrict-includes",
                                   "--nwscript", table.resolve(), "-i",
                                   (corpus / "K1/Data/scripts.bif").resolve(), src, "-o", target],
                                  cwd=tmp, capture_output=True, timeout=30)
            if proc.returncode == 0:
                return target.read_bytes()
            return None

        for parent, proposal, children in disputed:
            before = build(blobs[parent])
            for label, variants in (("proposal", [proposal]),
                                    ("community", [blobs[c] for c in sorted(children)])):
                for variant in variants:
                    after = build(variant)
                    if before is None or after is None:
                        stats[label + "_uncompared"] += 1
                    else:
                        stats[label + ("_equal" if after == before else "_different")] += 1
    return stats


def replay(corpus, rows):
    cases, blobs, changed = history(corpus)
    # Hold out every affected path. Only other scripts can make a header
    # eligible for matching. No candidate labels are taken from child blobs.
    known = {dep for row in rows if row["path"] not in changed
             for dep in row["include_analysis"]["dependencies"]}
    library = {}
    imports = {}
    for row in rows:
        path = row["path"]
        if path not in known or path in changed:
            continue
        data = (corpus / path).read_bytes()
        if sha(data) != row["sha256"]:
            raise ValueError(f"Stale header {path}")
        library[path] = data
        imports[row["scope"], Path(path).stem.lower()] = {
            Path(dep).stem.lower() for dep in row["include_analysis"]["dependencies"]
        }
    # Use synthetic names so parent paths cannot collide with the library.
    sources = {f"{game}/heldout/{oid}.nss": blobs[oid] for game, oid in cases}
    for path in library:
        stem = Path(path).stem
        sources[path + ".anchor.nss"] = f'#include "{stem}"'.encode()
    findings, edits = includes.analyze(library | sources)
    disputed = []
    counts = defaultdict(Counter)
    parent_counts = defaultdict(Counter)
    labels = defaultdict(Counter)
    examples = {}
    for (game, oid), observed in sorted(cases.items()):
        proposed = prediction(findings[f"{game}/heldout/{oid}.nss"])
        if len(observed) != 1:
            counts[game]["conflicting_labels"] += 1
            continue
        if not proposed:
            counts[game]["abstain"] += 1
            continue
        direct, = observed
        if any((game, d) not in imports for d in direct):
            counts[game]["unknown_dependency"] += 1
            continue
        closure = set(direct).union(*(imports[game, d] for d in direct))
        result = profile(proposed, direct, closure)
        counts[game][result] += 1
        headers = {Path(path).stem: data for path, data in library.items()
                   if path.startswith(game + "/")}
        upgraded, _ = parents.recover(edits[f"{game}/heldout/{oid}.nss"], headers)
        parent_calls = tuple(n.lower() for n in includes._direct(upgraded))
        parent_counts[game][profile(parent_calls, direct, closure)] += 1
        if game == "K1" and result == "outside_closure":
            disputed.append((oid, edits[f"{game}/heldout/{oid}.nss"], observed[direct]))
        examples.setdefault(result, {"parent_blob": oid, "proposed": proposed, "recorded": direct})
        for name in proposed:
            kind = "direct" if name in direct else "indirect" if name in closure else "outside"
            labels[name][kind] += 1
    return {"by_script": counts, "after_parent_recovery": parent_counts, "by_header": labels, "examples": examples}, disputed, blobs


def peers(rows):
    # Collapse repeated placements of the same artifact, per game. Every
    # observed directive sequence votes once, irrespective of clone count.
    named, inferred = defaultdict(set), defaultdict(set)
    counts = defaultdict(Counter)
    for row in rows:
        digest = row.get("baseline", {}).get("sha256")
        if not digest:
            continue
        key = row["scope"], digest
        evidence = row["include_analysis"]
        if evidence["direct"]:
            direct = tuple(s.lower() for s in evidence["direct"])
            closure = frozenset(Path(p).stem.lower() for p in evidence["dependencies"])
            named[key].add((direct, closure))
        if evidence["candidates"]:
            inferred[key].add(prediction(evidence))
    for key, candidates in inferred.items():
        stats = counts[key[0]]
        stats["candidate_hashes"] += 1
        if not named[key]:
            continue
        if len(candidates) != 1 or len(named[key]) != 1:
            stats["multiple_sequences"] += 1
            continue
        direct, closure = next(iter(named[key]))
        stats[profile(next(iter(candidates)), direct, closure)] += 1
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--k1-table", type=Path)
    args = parser.parse_args()
    if bool(args.compiler) != bool(args.k1_table):
        parser.error("Use --compiler and --k1-table together")
    metadata = json.loads((args.report / "run.json").read_bytes())
    revision = subprocess.check_output(["git", "-C", args.corpus, "rev-parse", "HEAD"])
    if metadata["corpus"] != revision.decode().strip():
        raise ValueError("Supply a batch report with the full checkout commit ID")
    with gzip.open(args.report / "inventory.jsonl.gz") as stream:
        rows = list(map(json.loads, stream))
    result, disputed, blobs = replay(args.corpus, rows)
    if args.compiler:
        result["K1_disputed_builds"] = compile_disputes(
            args.corpus, args.compiler, args.k1_table, metadata["contexts"]["K1"], disputed, blobs)
    print(json.dumps({"history": result, "peers": peers(rows)}, indent=2, sort_keys=True))
