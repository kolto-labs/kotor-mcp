"""Run one reconstruction executable on each vanilla game and the isolated mod tree."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(args):
    env = dict(os.environ, RAYON_NUM_THREADS=str(args.jobs))
    for key in ("KQ_RECONSTRUCT_CACHE", "KQ_COMPILER_SESSION"):
        env.pop(key, None)
    if args.session:
        env["KQ_COMPILER_SESSION"] = "1"
    if args.cache:
        env["KQ_RECONSTRUCT_CACHE"] = str(args.cache.resolve())
    args.out.mkdir(parents=True, exist_ok=False)
    for game, folder in (("K1", "K1"), ("TSL", "TSL/Vanilla"), ("TSL", "TSL/TSLRCM")):
        label = folder.split("/")[-1]
        table = args.tables/game/"nwscript.nss"
        directory = args.corpus/"K1/Data/scripts.bif" if game == "K1" else args.tables/game/"includes"
        report = args.out/(label+".json")
        cmd = [args.kq.resolve(), "reconstruct", "--game", game, "--compiler", args.compiler.resolve(),
               "--nwscript", table.resolve(), "--include-dir", directory.resolve(),
               "--report-out", report.resolve(), (args.corpus/folder).resolve()]
        if args.limit:
            cmd.extend(["--limit", str(args.limit)])
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.perf_counter()
        result = subprocess.run(cmd, env=env, stdout=subprocess.PIPE)
        elapsed = time.perf_counter() - start
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        if result.returncode not in (0, 1) or not report.is_file():
            raise ValueError(f"failed run {folder}, exit {result.returncode}")
        data = json.loads(report.read_bytes())
        summary = data["summary"]
        expected = len(list((args.corpus/folder).rglob("*.nss")))
        if len(data["scripts"]) != min(expected, args.limit or expected):
            raise ValueError(f"incomplete coverage {folder}")
        if summary.get("verification_failed") or (result.returncode and not summary["baseline_compile_failed"]):
            raise ValueError(f"verification failed {folder}")
        row = dict(scope=folder, workers=args.jobs, seconds=round(elapsed, 3),
                   cpu_seconds=round(after.ru_utime+after.ru_stime-before.ru_utime-before.ru_stime, 3),
                   kq=digest(args.kq), compiler=digest(args.compiler), table=digest(table),
                   session=args.session, cache=bool(args.cache), report=digest(report), summary=summary)
        with (args.out/"measurement.jsonl").open("a") as stream:
            print(json.dumps(row, sort_keys=True), file=stream)
        print(folder, elapsed, summary["total_files"], summary["verified_exact"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("corpus", "tables", "kq", "compiler", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--limit", type=int)
    parser.add_argument("--session", action="store_true")
    parser.add_argument("--cache", type=Path)
    run(parser.parse_args())
