"""Propose parent includes from an ordered run of child directives and globals.

An include may own a struct variable that decompiled into primitive globals.
The names here are hypotheses about the matching header version. A match does
not prove historical provenance or bytecode equality.
"""

from collections import Counter
from functools import lru_cache
import re
from typing import NamedTuple

if __package__:
    from .structure import functions, placeholder, tokens
else:
    from structure import functions, placeholder, tokens


_NAME = re.compile(r"[A-Za-z_]\w*", re.ASCII)
_SCALARS = {"int", "object", "float", "string", "effect", "talent", "event", "location"}


class Slot(NamedTuple):
    kind: str
    name: str
    value: tuple
    start: int
    end: int


def _slots(ts, header, definitions=None):
    """Token offsets are indices. Model only simple declarations and flat structs."""
    w = [t.text for t in ts]
    bodies = {}
    if header:
        for f in functions(ts):
            if f.name in {"main", "StartingConditional"}:
                return ()
            bodies[f.start] = f.end
    result = []
    structs = {}
    i = 0
    while i < len(w):
        if i in bodies:
            i = bodies[i]
            continue
        if w[i:i+2] == ["#", "include"] and i+2 < len(w):
            ref = w[i+2]
            if not re.fullmatch(r'"[A-Za-z_]\w*"', ref, re.ASCII):
                return ()
            result.append(Slot("#", ref[1:-1].lower(), (), i, i+3))
            i += 3
            continue
        if i+2 >= len(w) or not _NAME.fullmatch(w[i+1]):
            return () if header else tuple(result)
        kind, name, op = w[i:i+3]
        if kind == "struct" and op == "{":
            if not header and placeholder(name) != "struct_type":
                return ()
            j, fields = i+3, []
            while j+2 < len(w) and w[j] in _SCALARS and w[j+2] == ";":
                fields.append((w[j], w[j+1]))
                j += 3
            if not fields or w[j:j+2] != ["}", ";"] or name in structs:
                return ()
            if definitions is not None:
                definitions[name] = (i, j+2)
            structs[name] = fields
            i = j+2
            continue
        if kind == "struct" and name in structs and w[i+3:i+4] == [";"]:
            if not header and placeholder(op) != "global":
                return ()
            for typ, field in structs[name]:
                result.append(Slot(typ, op+"."+field, (), i, i+4))
            i += 4
            continue
        if not header and (kind not in _SCALARS or placeholder(name) != "global"):
            break  # Limit proposals to the decompiler's initial declaration block.
        try:
            j = w.index(";", i+2)
        except ValueError:
            return ()
        if header and op == "(" and w[j-1] == ")":
            i = j+1
            continue
        if kind not in _SCALARS or op not in ("=", ";"):
            return ()
        value = w[i+3:j]
        if len(value) == 4 and value[:2] == ["(", "-"] and value[-1] == ")":
            value = value[1:3]
        if "," in value or (op == "=" and not value):
            return ()
        result.append(Slot(kind, name, tuple(value), i, j+1))
        i = j+1
    return tuple(result)


@lru_cache(maxsize=128)
def _template(data):
    return _slots(list(tokens(data.decode("latin1"))), True)


def _expand(name, library, direct, seen):
    """Preserve present child includes, expand absent ones in declaration order."""
    if name in seen or not library.get(name):
        return None
    seen.add(name)
    flat = []
    for s in library[name]:
        if s.kind != "#":
            flat.append(s)
        elif s.name in direct:
            if s.name in seen or s.name not in library:
                return None
            seen.add(s.name)
            flat.append(s)
        else:
            child = _expand(s.name, library, direct, seen)
            if child is None:
                return None
            flat.extend(child)
    return flat


def _matches(slots, library):
    direct = [s.name for s in slots if s.kind == "#"]
    if len(set(direct)) != len(direct):
        return
    for name, template in library.items():
        if name in direct or not any(s.kind == "#" and s.name in direct for s in template):
            continue
        # Wrappers with no distinct storage can be unrelated module-specific
        # headers sharing the exact same nested dependencies.
        if not any(s.kind != "#" for s in template):
            continue
        flat = _expand(name, library, direct, set())
        if not flat:
            continue
        # Require a distinctive residual block, never an include sequence alone.
        values = [(s.kind, s.value) for s in flat if s.kind != "#"]
        if len(values) < 4 or len(set(values)) < 3:
            continue
        for start in range(len(slots)-len(flat)+1):
            block = slots[start:start+len(flat)]
            if all(a.kind == b.kind and a.value == b.value and
                   (a.kind != "#" or a.name == b.name) for a, b in zip(block, flat)):
                mapping = {a.name: b.name for a, b in zip(block, flat) if a.kind != "#"}
                if len(mapping) == len(values) == len(set(mapping.values())):
                    yield name, block, mapping


def _apply(data, ts, definitions, parent, block, mapping):
    start, end = block[0].start, block[-1].end
    names = Counter(t.text for t in ts)
    if any(value.split(".")[0] in names for value in mapping.values()):
        return
    # Only remove a generated struct definition used by a single recovered
    # instance. Qualified fields are bound to this instance, never replaced
    # as bare identifiers (e.g. int1 can also be a local).
    fields = {key.split(".")[0] for key in mapping if "." in key}
    skip = []
    for s in block:
        if "." in s.name:
            if "." not in mapping[s.name]:
                return
            typ = ts[s.start+1].text
            if names[typ] != 2:
                return
            a, b = definitions[typ]
            if b <= start:
                skip.append((ts[a].start, ts[b-1].end))
    begin, tail = ts[start].start, ts[end-1].end
    eol = b"\r\n" if b"\r\n" in data else b"\n"
    prefix = data[:begin]
    for a, b in sorted(set(skip), reverse=True):
        prefix = prefix[:a] + prefix[b:]
    parts = [prefix, b'#include "' + parent.encode("ascii") + b'"']
    if not data[tail:].startswith((b"\r", b"\n")):
        parts.append(eol)
    for i, t in enumerate(ts):
        if start <= i < end or (t.text not in mapping and t.text not in fields):
            continue
        if i < start or ts[i-1].text in _SCALARS or ts[i-1].text == ".":
            return
        key, stop = t.text, t.end
        if key in fields:
            if i+2 >= len(ts) or ts[i+1].text != ".":
                return
            key += "." + ts[i+2].text
            stop = ts[i+2].end
            if key not in mapping:
                return
        parts.extend([data[tail:t.start], mapping[key].encode("ascii")])
        tail = stop
    return b"".join(parts + [data[tail:]])


def recover(data: bytes, headers: dict[str, bytes]) -> tuple[bytes, list[dict]]:
    """Return stronger first-pass proposal bytes and the ordered evidence trail."""
    if b"#" not in data or b"GLOB_" not in data:
        return data, []
    library = {n: _template(d) for n, d in sorted(headers.items()) if n != "nwscript" and _NAME.fullmatch(n)}
    evidence = []
    while b"GLOB_" in data:
        ts = list(tokens(data.decode("latin1")))
        definitions = {}
        slots = _slots(ts, False, definitions)
        matches = list(_matches(slots, library))
        if not matches:
            break
        counts = Counter(s.name for s in slots)
        for index, (parent, block, mapping) in enumerate(matches):
            start, end = block[0].start, block[-1].end
            # A parent and its child can both match when two initial
            # directives are visible. Recover the inner dependency first,
            # then require the outer template to match again. Unrelated
            # overlaps, including identical spans, remain ambiguous.
            if any(other[0].start < end and other[-1].end > start
                   and not (other[0].start <= start and other[-1].end >= end
                            and len(other) > len(block)
                            and any(s.kind == "#" and s.name == parent for s in library[outer]))
                   for i, (outer, other, _) in enumerate(matches) if i != index):
                continue
            if any(counts[key] != 1 for key in mapping):
                continue
            changed = _apply(data, ts, definitions, parent, block, mapping)
            if changed is None:
                continue
            data = changed
            evidence.append({"rule": "ordered_parent_globals", "include": parent,
                             "children": [s.name for s in block if s.kind == "#"],
                             "symbols": mapping})
            break  # Each replacement removes at least four declarations.
        else:
            break
    return data, evidence
