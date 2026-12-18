"""Inventory the whole corpus and compare independent builds with user-supplied NCS."""

import argparse
import gzip
import json
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

import includes
import structure
from provisional import write_snapshot
from artifacts import scope, sha
from verify import GLOBALS, Build, stage


def encode(obj):
    return (json.dumps(obj, sort_keys=True, separators=(",", ":")) + "\n").encode()


def summary(rows):
    counts = Counter()
    for row in rows:
        counts["files"] += 1
        src = row["structure"]
        inc = row["include_analysis"]
        counts["entrypoints"] += bool(src["entrypoints"])
        counts["placeholders"] += bool(src["placeholders"])
        counts["name_hints"] += len(src["suggestions"])
        counts["direct_includes"] += bool(inc["direct"])
        counts["shared_helpers"] += bool(inc["shared_helpers"])
        counts["include_candidates"] += bool(inc["candidates"])
        counts["candidate_files"] += bool(row.get("candidate_sha256"))
        counts["unresolved_includes"] += bool(inc["ambiguous"] or inc["missing"]
            or any("cycle" in msg for msg in inc["diagnostics"]))
        if "same_as_local_build" in row:
            counts["local_equal" if row["same_as_local_build"] else "local_different"] += 1
        counts["original_" + row["original"]["status"]] += 1
        if "syntax" in row:
            counts["syntax_" + row["syntax"]["status"]] += 1
        for key in ("baseline", "proposal", "reference_build"):
            if key in row:
                counts[key + "_" + row[key]["status"]] += 1
    return dict(counts)


def scan(scanner, root):
    if not scanner:
        return {}
    result = subprocess.check_output([scanner, root, *(f"{k}={v}" for k, v in GLOBALS.items() if (root / v).is_dir())])
    return {r["path"]: r for r in map(json.loads, result.splitlines())}


def inventory(args, tmp):
    config = json.loads(args.config.read_bytes()) if args.config else {}
    sources = {p.relative_to(args.corpus).as_posix(): p.read_bytes()
               for p in sorted(args.corpus.rglob("*")) if p.suffix.lower() == ".nss" and p.is_file()}
    if not sources:
        raise ValueError("No sources found")
    stage(tmp / "sources", sources)
    syntax = scan(args.scanner, tmp / "sources")
    if args.scanner and sources.keys() != syntax.keys():
        raise ValueError("Scanner coverage differs from corpus")
    groups = sorted(set(map(scope, sources)))
    builds = {}
    augmented = sources.copy()
    for game, spec in config.items():
        if game not in groups or game not in GLOBALS:
            raise ValueError(f"Expected a vanilla scope in this corpus: {game}")
        build = Build(game, spec, tmp, args.compiler.resolve(), args.kq.resolve())
        builds[game] = build
        seen = {name.casefold() for name in augmented}
        for directory in build.includes:
            for file in sorted(directory.iterdir()):
                path = GLOBALS[game] + "/" + file.name
                if path.casefold() not in seen:
                    augmented[path] = file.read_bytes()
                    seen.add(path.casefold())

    findings, candidates = includes.analyze(augmented)
    learned = {game: structure.learn(data.decode("latin1") for path, data in sources.items()
                                     if scope(path) == game) for game in groups}
    tables = {g: b.table.read_bytes() for g, b in builds.items()}

    proposals = {}

    def process(path):
        data = sources[path]
        game = scope(path)
        src = structure.analyze(data.decode("latin1"), learned[game])
        row = dict(path=path, scope=game, sha256=sha(data), structure=src,
                   include_analysis=findings[path], source_identity="unestablished",
                   original={"status": "not_supplied" if game in GLOBALS else "mod"})
        if syntax:
            row["syntax"] = syntax[path]
        candidate = candidates.get(path)
        if game in tables:
            repaired, edits = structure.repair(candidate or data, tables[game])
            if edits:
                candidate = repaired
                row["repairs"] = edits
        if candidate is not None:
            row["candidate_sha256"] = sha(candidate)
            if args.candidates:
                proposals[Path(path)] = candidate
        if game in builds:
            row.update(builds[game].check(path, data, candidate, bool(src["entrypoints"])))
        return row

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        rows = list(pool.map(process, sources))
    if args.candidates:
        args.candidates.parent.mkdir(parents=True, exist_ok=True)
        write_snapshot(args.candidates, proposals)
    metadata = {"format": 1, "corpus": args.revision,
                "contexts": {k: v.context for k, v in builds.items()},
                "supplemental": {k: sha(v) for k, v in augmented.items() if k not in sources},
                "summary": {g: summary(r for r in rows if r["scope"] == g) for g in groups}}
    if args.scanner:
        metadata["scanner_sha256"] = sha(args.scanner.read_bytes())
    return metadata, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--revision", required=True, help="Corpus commit or provenance label")
    parser.add_argument("--config", type=Path, help="Release descriptions and paths, see docs/reconstruction")
    parser.add_argument("--compiler", type=Path, default=Path("../odynsscomp/target/release/odynsscomp"))
    parser.add_argument("--scanner", type=Path)
    parser.add_argument("--kq", type=Path, default=Path("target/debug/kq"))
    parser.add_argument("--candidates", type=Path, help="Separate tree for unverified proposals")
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    for output in (args.out, args.candidates):
        if output and output.resolve().is_relative_to(args.corpus.resolve()):
            parser.error("Keep reports and proposals outside the input corpus")
    with TemporaryDirectory() as tmp:
        metadata, rows = inventory(args, Path(tmp))
    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / "inventory.jsonl.gz").open("wb") as output, gzip.GzipFile(
            filename="", mode="wb", mtime=0, fileobj=output) as stream:
        for row in rows:
            stream.write(encode(row))
    (args.out / "run.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")
    print(json.dumps(metadata["summary"], indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
