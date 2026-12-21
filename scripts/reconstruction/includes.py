"""Evidence for include boundaries. All emitted edits are unverified hypotheses.

Only uniquely resolved leaf includes with surviving source can supply names.
The dependency graph covers observed directives independently of these edits.
Never use helper repetition alone as evidence of a particular include name.
"""

from collections import defaultdict
from hashlib import sha256
from pathlib import PurePosixPath
import re

if __package__:
    from .structure import functions, placeholder, tokens
else:
    from structure import functions, placeholder, tokens

_ENTRY = {"main", "StartingConditional"}
_NAME = re.compile(r"[a-zA-Z_]\w*", re.ASCII)
_TYPES = {"int", "float", "string", "object", "vector", "effect", "location",
          "talent", "event"}
_BOOL = {"TRUE": "1", "FALSE": "0"}


def _scope(path):
    parts = path.split("/")
    return tuple(parts[:2] if parts[0] == "TSL" else parts[:1])


def _direct(data):
    if b"#" not in data:
        return []
    words = [t.text for t in tokens(data.decode("latin1"))]
    return [w[1:-1] for i, w in enumerate(words)
            if i >= 2 and w.startswith('"') and w.endswith('"')
            and words[i-2:i] == ["#", "include"]]


def _graph(sources):
    names = defaultdict(list)
    directives = {}
    for path in sorted(sources):
        names[_scope(path), PurePosixPath(path).stem.lower()].append(path)
        directives[path] = _direct(sources[path])
    findings = {}
    for path, direct in directives.items():
        seen, missing, ambiguous, cycles = {}, set(), set(), set()

        def visit(current, stack):
            for stem in directives[current]:
                matches = names[_scope(path), stem.lower()]
                if not matches:
                    missing.add(stem)
                elif len(matches) > 1:
                    ambiguous.add(stem)
                elif matches[0] in stack:
                    cycles.add(matches[0])
                elif matches[0] not in seen:
                    seen[matches[0]] = None
                    visit(matches[0], stack | {matches[0]})

        visit(path, {path})
        findings[path] = dict(direct=direct, dependencies=list(seen),
                              missing=sorted(missing), ambiguous=sorted(ambiguous),
                              diagnostics=[f"include cycle at {p}" for p in sorted(cycles)],
                              shared_helpers=0, candidates=[])
    return findings


class _Unit:
    """Recognize a strict subset of top-level declarations; reject other forms."""

    def __init__(self, data):
        self.tokens = list(tokens(data.decode("latin1")))
        self.words = w = [t.text for t in self.tokens]
        self.functions = list(functions(self.tokens))
        self.globals = []
        self.prototypes = {}
        self.complete = False
        i = 0
        for stop, resume in [(f.start, f.end) for f in self.functions] + [(len(w), len(w))]:
            while i < stop:
                try:
                    j = w.index(";", i, stop) + 1
                except ValueError:
                    return
                stmt = w[i:j]
                if len(stmt) < 3 or not _NAME.fullmatch(stmt[1]):
                    return
                name = stmt[1]
                if stmt[2] == "(" and stmt[-2] == ")" and name not in self.prototypes:
                    self.prototypes[name] = (i, j)
                elif stmt[0] in _TYPES and (len(stmt) == 3 or stmt[2] == "=") and "," not in stmt:
                    value = stmt[3:-1]
                    # Decompilers wrap negative literals in parentheses.
                    if len(value) == 4 and value[:2] == ["(", "-"] and value[-1] == ")":
                        value = value[1:3]
                    self.globals.append((name, (stmt[0], *value), i, j))
                else:
                    return
                i = j
            i = resume
        names = [f.name for f in self.functions] + [g[0] for g in self.globals]
        self.complete = len(names) == len(set(names))


def _signature(w, f, names):
    """Conservative alpha fingerprint. Keep operators, nesting and argument order."""
    args = w[f.start+3:f.body-1]
    local = {}
    types = []
    i = 0
    while i < len(args):
        if i + 1 >= len(args) or args[i] not in _TYPES:
            return None
        local[args[i+1]] = f"@{len(local)}"
        types.append(args[i])
        i += 2
        if i < len(args) and args[i] == "=":
            # Explicit calls still have to compile with the include's defaults.
            while i < len(args) and args[i] != ",":
                i += 1
        if i < len(args) and args[i] != ",":
            return None
        i += 1

    body = w[f.body+1:f.end-1]
    if len(body) < 6 or "." in body or "struct" in body:
        return None
    result = []
    stack = []
    for i, word in enumerate(body):
        if i and body[i-1] in _TYPES and _NAME.fullmatch(word):
            if word in local:
                return None  # shadowing
            local[word] = f"@{len(local)}"
        if word == "(":
            stack.append(len(result))
        elif word == ")":
            if not stack:
                return None
            start = stack.pop()
            # Collapse if ((expr)) but never (a + b) * c or nested calls.
            if stack and stack[-1] == start-1 and start >= 2 and result[start-2] in ("if", "while"):
                if i+1 < len(body) and body[i+1] == ")":
                    del result[start]
                    continue
        result.append(local.get(word, names.get(word, _BOOL.get(word, word))))
    if not stack:
        return w[f.start], tuple(types), tuple(result)


def _references(sources, findings):
    library = defaultdict(dict)
    for path in sorted({p for row in findings.values() for p in row["dependencies"]}):
        stem = PurePosixPath(path).stem
        if findings[path]["direct"] or not _NAME.fullmatch(stem):
            continue
        unit = _Unit(sources[path])
        if not unit.complete or _ENTRY.intersection(f.name for f in unit.functions):
            continue
        signatures = [(_signature(unit.words, f, {}), f.name) for f in unit.functions]
        library[_scope(path)][path] = (unit.globals, signatures)
    return library


def _candidate(unit, library, row, data):
    if not library or row["direct"] or not unit.complete or not _ENTRY.intersection(f.name for f in unit.functions):
        return
    w = unit.words
    names = set(w)
    if not any(placeholder(name) in ("global", "function") for name in names):
        return
    rename, edits, evidence = {}, {}, {}
    refs = defaultdict(list)
    occupied = set()
    for path, (g, signatures) in library.items():
        if g:
            # Demand a complete ordered declaration block with multiple
            # distinct values. A short run of zeros is not distinctive.
            expected = [a[1] for a in g]
            if len(g) < 6 or len(set(expected)) < 4:
                continue
            hits = []
            for i, (_, value, start, _) in enumerate(unit.globals):
                if value != expected[0]:
                    continue
                block = unit.globals[i:i+len(g)]
                if [a[1] for a in block] != expected:
                    continue
                if all(placeholder(a[0]) == "global" for a in block) and all(
                        a[3] == b[2] for a, b in zip(block, block[1:])):
                    hits.append(block)
            if len(hits) > 1:
                row["diagnostics"].append(f"multiple global alignments for {path}")
            if len(hits) != 1:
                continue
            block = hits[0]
            symbols = {a[0]: b[0] for a, b in zip(block, g)}
            if occupied.intersection(symbols):
                row["diagnostics"].append("overlapping include declarations")
                return
            occupied.update(symbols)
            rename.update(symbols)
            evidence[path] = symbols
            edits[block[0][2]] = (block[-1][3], path)
        for signature, name in signatures:
            if signature:
                refs[signature].append((path, name))

    # A resolved callee can disambiguate a caller on the next pass.
    helpers = [f for f in unit.functions if placeholder(f.name) == "function"]
    # Do not replace a default in a definition or prototype. Compiler-
    # supplied defaults in the library are safe only for explicit calls.
    for f in helpers:
        start, end = unit.prototypes.get(f.name, (0, 0))
        if "=" in w[start:end] or "=" in w[f.start:f.body]:
            row["diagnostics"].append(f"explicit defaults for {f.name}")
            return
    while refs:
        found = {}
        for f in helpers:
            if f.name in rename:
                continue
            matches = refs.get(_signature(w, f, rename), ())
            if len(matches) == 1:
                found[f] = matches[0]
            elif len(matches) > 1:
                row["diagnostics"].append(f"multiple include definitions for {f.name}")
                return
        if not found:
            break
        for f, (path, name) in found.items():
            rename[f.name] = name
            evidence.setdefault(path, {})[f.name] = name
            edits[f.start] = (f.end, path)
            if f.name in unit.prototypes:
                start, end = unit.prototypes[f.name]
                edits[start] = (end, path)
    if not evidence:
        return
    global_starts = {g[2] for g in unit.globals}
    for i, word in enumerate(w):
        if word not in rename:
            continue
        if placeholder(word) == "function":
            if w[i+1:i+2] != ["("]:
                row["diagnostics"].append(f"non-call use of {word}")
                return
        elif i > 0 and (w[i-1] == "." or w[i-1] in _TYPES and i-1 not in global_starts):
            row["diagnostics"].append(f"possible shadowing of {word}")
            return
    introduced = [n for p in evidence for _, n in library[p][1]]
    introduced.extend(a[0] for p in evidence for a in library[p][0])
    if (len(set(rename.values())) < len(rename) or names.intersection(introduced)
            or len(set(introduced)) < len(introduced)):
        row["diagnostics"].append("include symbol collision")
        return
    newline = b"\r\n" if b"\r\n" in data else b"\n"
    out, tail, emitted = [], 0, set()
    for i, t in enumerate(unit.tokens):
        if t.start < tail:
            continue
        if i in edits:
            end, path = edits[i]
            out.append(data[tail:t.start])
            if path not in emitted:
                emitted.add(path)
                stem = PurePosixPath(path).stem
                out.append(newline + f'#include "{stem}"'.encode("ascii") + newline)
                row["candidates"].append(dict(path=path, symbols=evidence[path],
                                              evidence="ordered globals or alpha-matched helpers"))
            tail = unit.tokens[end-1].end
        elif t.text in rename:
            out.extend((data[tail:t.start], rename[t.text].encode("ascii")))
            tail = t.end
    return b"".join(out + [data[tail:]])


def analyze(sources: dict[str, bytes]) -> tuple[dict[str, dict], dict[str, bytes]]:
    """Analyze game-relative POSIX paths; return findings and sparse candidate bytes."""
    findings = _graph(sources)
    library = _references(sources, findings)
    candidates = {}
    uses = defaultdict(set)
    fingerprints = {}
    for path, row in findings.items():
        unit = _Unit(sources[path])
        scope = _scope(path)
        stem = PurePosixPath(path).stem.lower()
        # Ignore the function name, retain signature, literal tokens and body.
        fingerprints[path] = []
        for f in unit.functions:
            if f.name in _ENTRY or f.end-f.body < 20:
                continue
            words = unit.words[f.start:f.start+1] + unit.words[f.start+2:f.end]
            key = scope, sha256(repr(words).encode("latin1")).digest()
            uses[key].add(stem)
            fingerprints[path].append(key)
        candidate = _candidate(unit, library[scope], row, sources[path])
        if candidate:
            candidates[path] = candidate
    for path, keys in fingerprints.items():
        findings[path]["shared_helpers"] = sum(len(uses[key]) > 1 for key in keys)
    return findings, candidates
