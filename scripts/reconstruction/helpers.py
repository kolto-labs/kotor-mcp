"""Recover helper aliases by matching complete token streams in reachable headers.

Matching supplies candidate edits only. Recompile each candidate before accepting
it. No score or tie breaker can turn an ambiguous fingerprint into a match.
"""

from collections import Counter, defaultdict
from functools import lru_cache
import re

if __package__:
    from .structure import functions, placeholder, tokens
else:
    from structure import functions, placeholder, tokens

_TYPE = {"int", "float", "string", "vector", "object", "effect", "event", "location", "talent"}
_ID = re.compile(r"[A-Za-z_]\w*", re.ASCII)
_OP = {op: level for level, group in enumerate((
    ("||",), ("&&",), ("|",), ("^",), ("&",), ("==", "!="),
    ("<", ">", "<=", ">="), ("<<", ">>", ">>>"), ("+", "-"), ("*", "/", "%"),
    ("!", "~", "++", "--"), (".",)
), 1) for op in group}


def _imports(w):
    return tuple(w[i+2][1:-1].lower() for i in range(len(w)-2)
                 if w[i] == "#" and w[i+1] == "include" and w[i+2].startswith('"'))


def _params(seq):
    """Plain typed parameters and single-token defaults only."""
    result = []
    i = 0
    while i < len(seq):
        if i+1 >= len(seq) or seq[i] not in _TYPE or not _ID.fullmatch(seq[i+1]):
            return None
        kind, name = seq[i:i+2]
        i += 2
        default = None
        if i+1 < len(seq) and seq[i] == "=":
            default = seq[i+1]
            i += 2
        if i < len(seq) and seq[i] != ",":
            return None
        result.append((kind, name, default))
        i += 1
    return result


@lru_cache(maxsize=128)
def _header(data):
    ts = list(tokens(data.decode("latin1")))
    words = tuple(t.text for t in ts)
    return words, tuple(functions(ts)), _imports(words)


def _closure(w, headers):
    found = {}
    pending = list(_imports(w))
    while pending:
        stem = pending.pop()
        if stem in found:
            continue
        if stem not in headers or stem == "nwscript":
            return ()
        found[stem] = headers[stem]
        pending.extend(_header(headers[stem])[2])
    return tuple(sorted(found.items()))


def _pairs(w):
    stack, close = [], {}
    for i, word in enumerate(w):
        if word in ("(", "{"):
            stack.append(i)
        elif word in (")", "}"):
            if not stack:
                return {}
            close[stack.pop()] = i
    return close


def _unwrap_else(w, close):
    """else { if (...) {...} [else {...}] } and else if (...) ..."""
    skip = set()
    for i in range(1, len(w)-2):
        if w[i-1:i+3] != ("else", "{", "if", "(") or i+2 not in close:
            continue
        block = close[i+2]+1
        if block not in close or w[block] != "{":
            continue
        end = close[block]+1
        if w[end:end+2] == ("else", "{") and end+1 in close:
            end = close[end+1]+1
        if end == close.get(i):
            skip.update((i, end))
    return skip


def _body(w, defaults):
    """Canonicalize redundant grouping without reassociating binary operators."""
    close = _pairs(w)
    skip = _unwrap_else(w, close)
    # A frame tracks the weakest operator, argument count and opening index.
    stack, out = [], []
    for i, word in enumerate(w):
        if i in skip:
            continue
        if word == "(":
            prev = w[i-1] if i else ""
            call = prev != "return" and (_ID.fullmatch(prev) or prev == "@self")
            stack.append([100, 0, len(out), prev if call else None])
        elif word == ")":
            if not stack:
                return None
            level, commas, start, name = stack.pop()
            if name is not None:
                count = 0 if len(out) == start+1 else commas+1
                extra = defaults.get(name, ())[count:]
                if extra and None not in extra:
                    for value in extra:
                        if count:
                            out.append(",")
                        out.append(value)
                        count += 1
            else:
                left = _OP.get(out[start-1], 0) if start else 0
                right = _OP.get(w[i+1], 0) if i+1 < len(w) else 0
                # Binary operators associate to the left. Keep unary signs
                # outside groups and retain right-nested equal-precedence trees.
                if start and out[start-1] in {"+", "-"} and (
                        start < 2 or out[start-2] in _OP or out[start-2] in {"(", "=", ",", "return"}):
                    left = _OP["!"]
                if level > left and level >= right:
                    del out[start]
                    if stack:
                        stack[-1][0] = min(stack[-1][0], level)
                    continue
        elif stack:
            if word == ",":
                stack[-1][1] += 1
            stack[-1][0] = min(stack[-1][0], _OP.get(word, 100))
        out.append(word)
    return None if stack else tuple(out)


def _lower(words):
    """Normalize simple declaration lists and for loops with no continue edges."""
    out = []
    close = _pairs(words)
    steps = {}
    i = 0
    while i < len(words):
        if i in steps:
            out.extend(steps[i])
        # Only uninitialized scalar lists of the form "object a, b;".
        if words[i] in _TYPE and (not i or words[i-1] in {";", "{", "}"}):
            j = i+1
            while j+1 < len(words) and _ID.fullmatch(words[j]) and words[j+1] == ",":
                j += 2
            if (j > i+1 and j+1 < len(words) and _ID.fullmatch(words[j])
                    and words[j+1] == ";"):
                for name in words[i+1:j+1:2]:
                    out.extend((words[i], name, ";"))
                i = j+2
                continue
        if words[i] == "for" and i+1 in close:
            j = close[i+1]
            init = words[i+2]
            if (j > i+7 and _ID.fullmatch(init) and words[i+3] == ";"
                    and words[j-3:j] in ((";", init, "++"), (";", init, "--"))
                    and j+1 in close and words[j+1] == "{"
                    and "continue" not in words[j+2:close[j+1]]):
                out.extend((init, ";", "while", "(", *words[i+4:j-3], ")"))
                steps[close[j+1]] = (init, words[j-1], ";")
                i = j+1
                continue
        out.append(words[i])
        i += 1
    return tuple(out)


def _signature(w, f, constants, defaults):
    params = _params(w[f.start+3:f.body-1])
    if params is None or w[f.start+1] != f.name:
        return None
    names = {name: f"@{i}" for i, (_, name, _) in enumerate(params)}
    if len(names) != len(params):
        return None
    body = []
    source = w[f.body+1:f.end-1]
    if "for" in source or "," in source:
        source = _lower(source)
    for i, word in enumerate(source):
        if i and source[i-1] in _TYPE and _ID.fullmatch(word):
            if word in names:
                return None
            names[word] = f"@{len(names)}"
        if not i or source[i-1] != ".":
            if word == f.name and source[i+1:i+2] == ("(",):
                word = "@self"
            else:
                word = names.get(word, constants.get(word, word))
        if re.fullmatch(r"\d+(?:\.\d*)?[Ff]", word):
            word = word[:-1] if "." in word else word[:-1] + ".0"
        body.append(word)
    canonical = _body(tuple(body), defaults)
    if canonical and len(canonical) >= 6:
        return w[f.start], tuple(p[0] for p in params), canonical


@lru_cache(maxsize=64)
def _index(closure, table):
    constants = {"TRUE": "1", "FALSE": "0"}
    engine = _header(table)[0]
    for i in range(len(engine)-4):
        if engine[i] in _TYPE and engine[i+2] == "=" and engine[i+4] == ";":
            constants[engine[i+1]] = engine[i+3]
    definitions = []
    defaults = {}
    for stem, data in (("nwscript", table), *closure):
        w, funcs, _ = _header(data)
        for i in range(2, len(w)):
            if w[i] != "(" or w[i-2] not in _TYPE | {"void"}:
                continue
            end = i+1
            while end < len(w) and w[end] not in {")", "{", ";"}:
                end += 1
            params = _params(w[i+1:end])
            if params and any(p[2] is not None for p in params):
                defaults[w[i-1]] = tuple(constants.get(p[2], p[2]) for p in params)
        definitions.extend((stem, w, f) for f in funcs)
    index = defaultdict(list)
    counts = Counter(f.name for _, _, f in definitions)
    for stem, w, f in definitions:
        if placeholder(f.name) or f.name in {"main", "StartingConditional"}:
            continue
        sig = _signature(w, f, constants, defaults)
        if sig:
            index[sig].append((stem, f.name))
    return constants, defaults, {s: v[0] for s, v in index.items()
                                if len(v) == 1 and counts[v[0][1]] == 1}


def recover(data: bytes, headers: dict[str, bytes]) -> tuple[bytes, list[dict]]:
    """Remove matching definitions and prototypes, replacing only call-site tokens."""
    if b"#" not in data or not re.search(rb"\bsub\d+\s*\(", data):
        return data, []
    ts = list(tokens(data.decode("latin1")))
    w = tuple(t.text for t in ts)
    closure = _closure(w, headers)
    if not closure:
        return data, []
    constants, defaults, index = _index(closure, headers.get("nwscript", b""))
    names = set(w)
    defs = [f for f in functions(ts) if placeholder(f.name) == "function"]
    counts = Counter(f.name for f in defs)
    spans = {}
    signatures = {}
    occurrences = defaultdict(list)
    for i, word in enumerate(w):
        if word in counts:
            occurrences[word].append(i)
    for f in defs:
        if counts[f.name] != 1 or "=" in w[f.start:f.body]:
            continue
        sig = _signature(w, f, constants, defaults)
        if not sig:
            continue
        spans[f.name] = [(f.start, f.end)]
        for i in occurrences[f.name]:
            if w[i+1:i+2] != ("(",) or (i and w[i-1] == "."):
                break
            if i == f.start+1 or not i or w[i-1] not in _TYPE | {"void"}:
                continue
            try:
                end = w.index(";", i+2)
            except ValueError:
                break
            if w[i-1:end] != w[f.start:f.body] or len(spans[f.name]) > 1:
                break
            spans[f.name].append((i-1, end+1))
        else:
            signatures[f.name] = sig
    rename, evidence = {}, []
    while signatures:
        matches = {}
        for old, (kind, types, body) in signatures.items():
            key = (kind, types, tuple(rename.get(t, t) for t in body))
            hit = index.get(key)
            if hit and hit[1] not in names:
                matches[old] = hit
        uses = Counter(matches.values())
        before = len(rename)
        for old, (stem, new) in matches.items():
            if uses[stem, new] == 1 and new not in rename.values():
                rename[old] = new
                evidence.append(dict(rule="header_helper_tokens", include=stem, symbols={old: new}))
            del signatures[old]
        if len(rename) == before:
            break
    if not rename:
        return data, []
    remove = {i: j for old in rename for i, j in spans[old]}
    parts, tail = [], 0
    for i, t in enumerate(ts):
        if t.start < tail:
            continue
        if i in remove:
            parts.append(data[tail:t.start])
            tail = ts[remove[i]-1].end
        elif t.text in rename:
            parts.extend((data[tail:t.start], rename[t.text].encode("ascii")))
            tail = t.end
    return b"".join(parts + [data[tail:]]), evidence
