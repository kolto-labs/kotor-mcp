"""Compile isolated source snapshots. Only raw byte equality establishes a match."""

import json
import re
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from artifacts import References, sha

GLOBALS = {"K1": "K1/Data/scripts.bif", "TSL/Vanilla": "TSL/Vanilla/Data/Scripts"}


def stage(root, sources):
    seen = {}
    root.mkdir(parents=True, exist_ok=True)
    for path, data in sources.items():
        for part in (Path(path), *Path(path).parents):
            if seen.setdefault(str(part).casefold(), part) != part:
                raise ValueError(f"Include search would be case-dependent: {path}")
        dst = root / path
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(data)


class Build:
    def __init__(self, game, config, root, compiler, kq):
        self.game = game
        self.compiler = compiler
        self.kq = kq
        self.root = root
        self.refs = None
        self.includes = []
        self.context = {"game": game, "release": config["release"], "platform": config["platform"],
                        "provenance": config["provenance"], "compiler_sha256": sha(compiler.read_bytes()),
                        "kq_sha256": sha(kq.read_bytes()), "restrict_includes": True,
                        "optimization": False, "search": ["source directory", GLOBALS[game]]}
        modes = {"install", "mirror", "bundle"}.intersection(config)
        if len(modes) > 1:
            raise ValueError("Select one reference source")
        if modes:
            self.refs = References(config, kq)
            self.context["source"] = next(iter(modes))
            if self.refs.archive:
                manifest = self.refs.manifest
                if any(manifest[k] != self.context[k] for k in ("game", "release", "platform")):
                    raise ValueError("Bundle game, release or platform mismatch")
                self.context["archives"] = manifest["archives"]
        self.table = root / game / "table/nwscript.nss"
        if "table" in config:
            data = Path(config["table"]).read_bytes()
        elif self.refs and not self.refs.mirror:
            data = self.refs.table()
        else:
            raise ValueError("Specify table or provide a release containing nwscript.nss")
        if re.search(rb"#\s*include", data, re.I):
            raise ValueError("Supply a self-contained routine table")
        self.table.parent.mkdir(parents=True, exist_ok=True)
        self.table.write_bytes(data)
        self.context["table_sha256"] = sha(data)
        for index, folder in enumerate(config.get("includes", [])):
            directory = Path(folder).resolve(strict=True)
            extra = {p.name: p.read_bytes() for p in sorted(directory.iterdir())
                     if p.suffix.lower() == ".nss" and p.is_file()}
            target = root / game / f"include-{index}"
            stage(target, extra)
            self.includes.append(target)
            self.context["search"].append({key: sha(value) for key, value in extra.items()})

    def compile(self, path, data, original, capture=None):
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            src = work / Path(path).name
            src.write_bytes(data)
            out = work / "result.ncs"
            args = [self.compiler, "-c", "--game", "1" if self.game == "K1" else "2",
                    "--nwscript", self.table, "--restrict-includes"]
            for directory in [self.root / "sources" / Path(path).parent,
                              self.root / "sources" / GLOBALS[self.game], *self.includes]:
                args.extend(["-i", directory])
            try:
                proc = subprocess.run([*args, src, "-o", out], cwd=work, capture_output=True, timeout=30)
            except subprocess.TimeoutExpired:
                return {"status": "timeout"}
            if proc.returncode or not out.is_file():
                error = (proc.stderr or proc.stdout).decode(errors="replace").strip()
                error = error.replace(str(work), "<job>").replace(str(self.root), "<snapshot>")
                return {"status": "compile_error", "exit": proc.returncode, "diagnostic": error[:2000]}
            result = out.read_bytes()
            if capture is not None:
                capture.append(result)
            record = {"sha256": sha(result), "status": "uncompared"}
            if original is None:
                return record
            ref = work / "original.ncs"
            ref.write_bytes(original)
            if not original.startswith(b"NCS V1.0\x42") or len(original) < 13:
                return dict(record, status="invalid_reference")
            diff = subprocess.run([self.kq, "diff", ref, out], cwd=work, capture_output=True)
            if diff.returncode not in (0, 5):
                raise RuntimeError(diff.stderr.decode(errors="replace"))
            report = json.loads(diff.stdout)
            detail = report.get("ncs")
            if not detail:
                raise RuntimeError("Expected byte comparison from kq delta for two NCS artifacts")
            equal = result == original
            if (report["equal"] != equal or detail["exact"] != equal or (diff.returncode == 0) != equal
                    or detail["left"]["sha256"] != sha(original)
                    or detail["right"]["sha256"] != sha(result)):
                raise ValueError("Independent byte comparison and kq disagree")
            return dict(record, status="exact" if equal else "different", comparison=detail)

    def check(self, path, data, candidate, executable):
        original = None
        record = {"original": {"status": "not_supplied"}}
        if self.refs:
            record["original"], original = self.refs.lookup(path, "ncs")
            info, authentic = self.refs.lookup(path, "nss")
            record["reference_source"] = info
            if authentic is not None:
                info["identical_to_checkout"] = data == authentic
        if executable or original is not None:
            raw = []
            record["baseline"] = self.compile(path, data, original, raw)
            if candidate is not None:
                record["proposal"] = self.compile(path, candidate, original, raw)
                if len(raw) == 2:
                    record["same_as_local_build"] = raw[0] == raw[1]
                    if raw[0] != raw[1]:
                        record["local_first_difference"] = next(
                            (i for i, (a, b) in enumerate(zip(*raw)) if a != b),
                            min(map(len, raw)))
            if self.refs and authentic is not None and authentic != data:
                record["reference_build"] = self.compile(path, authentic, original)
        return record
