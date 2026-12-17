"""Use kq's compiled index on remaining anonymous code in a frozen source snapshot."""

import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from artifacts import sha
from restore import cleanup, comments, indent
from verify import GLOBALS, stage

_ANON = re.compile(rb"\b(?:sub\d+|\w+GLOB_\d+)\b")


def proposal(before, after, report, digest):
    if not report["exact_bytecode_match"] or not (
            report["baseline_sha256"] == report["reconstructed_sha256"] == digest):
        raise ValueError("Candidate reference differs from inventory")
    if not all(c in after for c in comments(before)):
        return False
    return len(set(_ANON.findall(after))) < len(set(_ANON.findall(before)))


def propose(sources, rows, game, headers, generated, spec, kq, compiler):
    inputs = {p: data for p, data in sources.items() if _ANON.search(data)
              and rows[p].get("baseline", {}).get("sha256")}
    if not inputs:
        return {}, {}
    edits, notes = {}, {}
    tools = {k: sha(v.read_bytes()) for k, v in (("kq", kq), ("compiler", compiler))}
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        # Inferred headers resolve as siblings, never as named evidence.
        extra = {Path(p): data for p, data in generated.items() if p.startswith(game + "/")}
        names = {p.stem.lower() for p in extra}
        stage(root/"index", {n + ".nss": data for n, data in headers.items()
                             if n != "nwscript" and n.lower() not in names})
        stage(root/"input", inputs)
        for parent in sorted({Path(p).parent for p in inputs}):
            for h, data in extra.items():
                if h.parent in (parent, Path(GLOBALS[game])):
                    dest = root/"input"/parent/h.name
                    if dest.exists():
                        raise ValueError(f"Generated header collision at {h}")
                    dest.write_bytes(data)
        cmd = [kq.resolve(), "reconstruct", "--game", "1" if game == "K1" else "2",
               "--compiler", compiler.resolve(), "--nwscript", spec["table"],
               "--include-dir", root/"index", "--no-syntax", "--no-identifiers", "--no-constants",
               "--out-dir", root/"output", "--report-out", root/"report.json",
               "--check-idempotency", str(len(inputs)), root/"input"]
        subprocess.run(cmd, check=True)
        report = json.loads((root/"report.json").read_bytes())
        by_path = {r["name"]: r for r in report["scripts"]}
        for p, before in sorted(inputs.items()):
            r = by_path[p]
            digest = rows[p]["baseline"]["sha256"]
            if r["baseline_sha256"] != digest or not r["exact_bytecode_match"]:
                raise ValueError(f"Unexpected build context at {p}")
            path = root/"output"/p
            if not path.exists():
                continue
            after = indent(cleanup(path.read_bytes()))
            if proposal(before, after, r, digest):
                edits[p] = after
                notes[p] = dict(rule="compiled_fingerprint", tools=tools,
                                ownership="inferred", includes=r["includes_recovered"], globals=r["globals_matched"],
                                matches=r["subs_matched"],
                                symbols={m["decompiled_name"]: m["recovered_name"]
                                         for m in r["subs_matched"]})
    return edits, notes
