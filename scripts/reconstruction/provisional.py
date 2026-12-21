"""Generate diagnostic compiler inputs from the PyKotor 2.3.12 source distribution.

Usage: python3 provisional.py pykotor-2.3.12.tar.gz /tmp/provisional

No importing or executing upstream code. These community tables and includes
are for compilation diagnostics only. They do not establish retail provenance.
"""

import argparse
import ast
import hashlib
import io
import json
import re
from pathlib import Path
import tarfile

SHA256 = "6d48ba6c612dc0704517c5a02559a928ffda154a453b7e9a8dab8dfa2c8062ae"
PREFIX = "pykotor-2.3.12/src/pykotor/common/"


def declarations(source):
    return {
        stmt.targets[0].id: stmt.value
        for stmt in ast.parse(source).body
        if isinstance(stmt, ast.Assign) and isinstance(stmt.targets[0], ast.Name)
    }


def value(node, kind):
    if isinstance(node, ast.Name) and node.id in ("OBJECT_SELF", "OBJECT_INVALID"):
        return node.id
    if isinstance(node, ast.Call) and node.func.id == "Vector3":
        return json.dumps([ast.literal_eval(n) for n in node.args])
    v = ast.literal_eval(node)
    return json.dumps(v) if kind == "string" else str(v)


def variable(call):
    datatype, name, default = call.args
    kind = datatype.attr.lower()
    text = f"{kind} {ast.literal_eval(name)}"
    if not (isinstance(default, ast.Constant) and default.value is None):
        text += " = " + value(default, kind)
    return text


def complete_parameters(name, params, doc):
    """Recover omitted leading arguments only when the literal suffix agrees.

    The pinned metadata parser can omit mixed-case/uppercase type spellings.
    Reject complex defaults and ambiguous documentation. Keep the parsed
    defaults of the surviving parameters.
    """
    matches = re.findall(r"\b" + re.escape(name) + r"\s*\(([^();\[\]]+)\)\s*;", doc)
    if len(matches) != 1:
        return params
    parts = matches[0].split(",")
    missing = len(parts) - len(params)
    if missing <= 0:
        return params
    signature = []
    for part in parts:
        pair = part.split("=")[0].split()
        if len(pair) != 2 or not all(word.isidentifier() for word in pair):
            return params
        kind = pair[0].lower()
        if kind == "object_id":
            kind = "object"
        if kind not in {"object", "string", "int", "float", "effect", "vector", "location", "event", "action", "talent"}:
            return params
        signature.append(kind + " " + pair[1])
    if any("=" in part for part in parts[:missing]):
        return params
    if signature[missing:] != [param.split(" = ")[0] for param in params]:
        return params
    return signature[:missing] + params


def table(constants, functions):
    # Engine structure order documented in odynsscomp's preprocessor.
    lines = ["// Provisional PyKotor 2.3.12 declarations for diagnostics only"]
    for i, kind in enumerate(("effect", "event", "location", "talent")):
        lines.append(f"#define ENGINE_STRUCTURE_{i} {kind}")
    lines += [variable(c) + ";" for c in constants.elts]
    # ACTION IDs are list indices. Raw doc snippets omit some prototypes.
    for fn in functions.elts:
        datatype, name, params = fn.args[:3]
        args = ", ".join(complete_parameters(ast.literal_eval(name), list(map(variable, params.elts)),
                                             ast.literal_eval(fn.args[3])))
        lines.append(f"{datatype.attr.lower()} {ast.literal_eval(name)}({args});")
    return ("\r\n".join(lines) + "\r\n").encode("ascii")


def write_snapshot(output, files):
    """Reruns are no-ops. Never combine generated inputs with other files."""
    if output.is_symlink():
        raise ValueError(f"Unexpected symlink: {output}")
    output.mkdir(exist_ok=True)
    folders = {folder for path in files for folder in path.parents}
    for path in sorted(output.rglob("*")):
        relative = path.relative_to(output)
        if path.is_symlink():
            raise ValueError(f"Unexpected symlink: {path}")
        if relative in folders and path.is_dir():
            continue
        if relative not in files or not path.is_file() or path.read_bytes() != files[relative]:
            raise ValueError(f"Unexpected or changed file: {path}")
    for relative, contents in sorted(files.items()):
        path = output / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        if not path.exists():
            with path.open("xb") as stream:
                stream.write(contents)


def generate(archive, output):
    data = archive.read_bytes()
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("Expected the pinned PyKotor 2.3.12 PyPI source archive")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as package:
        defs = declarations(package.extractfile(PREFIX + "scriptdefs.py").read())
        libs = declarations(package.extractfile(PREFIX + "scriptlib.py").read())
    files = {}
    for prefix, folder in (("KOTOR", "K1"), ("TSL", "TSL")):
        directory = Path(folder)
        binary = table(defs[prefix + "_CONSTANTS"], defs[prefix + "_FUNCTIONS"])
        files[directory / "nwscript.nss"] = binary
        for name, source in ast.literal_eval(libs[prefix + "_LIBRARY"]).items():
            files[directory / "includes" / (name + ".nss")] = source
    write_snapshot(output, files)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path, help="dedicated directory, created as needed")
    args = parser.parse_args()
    generate(args.archive, args.output)
