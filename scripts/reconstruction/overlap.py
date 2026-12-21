"""Separate independently witnessed storage intervals, keeping original order."""

from collections import defaultdict
from itertools import combinations
from pathlib import Path
import re

from artifacts import sha
from batch import encode
import parents
from restore import cleanup, comments
from flattened import _expand
from slot_map import match, runs
from structure import tokens
from verify import GLOBALS


def parse(data):
    ts = list(tokens(data.decode("latin1")))
    defs = {}
    slots = parents._slots(ts, False, defs)
    return ts, defs, slots


def intervals(slots):
    """A directive is a boundary even if the imported file declares no storage."""
    start = 0
    for i, item in enumerate((*slots, None)):
        if item is None or item.kind == "#":
            if i > start:
                yield start, tuple((s.kind, s.value) for s in slots[start:i])
            start = i + 1


def distinctive(pattern):
    if len(pattern) < 8 or len(set(pattern)) < 6:
        return False
    if any(v and not re.fullmatch(r"-?[0-9]+(?:\.[0-9]+)?", "".join(v)) for _, v in pattern):
        return False
    values = [float("".join(v)) for _, v in pattern if v]
    jumps = sum(b-a != 1 for a, b in zip(values, values[1:]))
    return len({k for k, _ in pattern}) > 1 or jumps >= 2 or any(
        abs(b-a) > len(pattern) for a, b in zip(values, values[1:]))


def independent(paths, rows, count):
    return (len({Path(p).stem.lower() for p in paths}) >= count
            and len({rows[p]["sha256"] for p in paths}) >= count)


def positions(pattern, groups):
    for offset, seq in groups:
        for i in range(len(seq)-len(pattern)+1):
            if seq[i:i+len(pattern)] == pattern:
                yield offset+i, i == 0, i+len(pattern) == len(seq)


def layout(block):
    """Find complete record instances. Never cut through an instance."""
    fields = defaultdict(list)
    for i, item in enumerate(block):
        if "." in item.name:
            fields[item.start].append(i)
    return tuple((v[0], len(v)) for v in fields.values())


def render(pattern, records, digest):
    """Share a record definition only when the explicit layouts agree."""
    names = [f"slot_{digest[:8]}_{i+1}" for i in range(len(pattern))]
    lines = []
    lengths = dict(records)
    i = 0
    while i < len(pattern):
        kind, value = pattern[i]
        if i in lengths:
            instance = names[i]
            lines.append(f"struct t_{instance} {{")
            for j in range(lengths[i]):
                field = f"field_{j+1}"
                lines.append(f"    {pattern[i+j][0]} {field};")
                names[i+j] = instance + "." + field
            lines.extend(["};", f"struct t_{instance} {instance};"])
            i += lengths[i]
        else:
            rhs = " = " + "".join(value) if value else ""
            lines.append(f"{kind} {names[i]}{rhs};")
            i += 1
    return names, ("\r\n".join(lines) + "\r\n").encode()


def candidates(sources, rows, game, headers, taken, storage_headers):
    """Yield one transaction per candidate. Re-scan after every accepted block."""
    units, groups = {}, {}
    for p, data in sorted(sources.items()):
        if b"GLOB_" in data and "sha256" in rows[p].get("baseline", {}):
            units[p] = parse(data)
            groups[p] = list(intervals(units[p][2]))
    sequences = sorted({seq for spans in groups.values() for _, seq in spans if len(seq) >= 8})
    patterns = set(sequences)
    for a, b in combinations(sequences, 2):
        for i, _, length in runs(a, b, 8):
            patterns.add(a[i:i+length])
    library = {k: parents._template(v) for k, v in sorted(headers.items()) if k != "nwscript"}
    # Never carve a short variant out of an intact longer known layout.
    protected = defaultdict(list)
    for stem in library:
        expanded = _expand(stem, library, set())
        if expanded and len(expanded) >= 8:
            full = tuple((s.kind, s.value) for _, s in expanded)
            for p, spans in groups.items():
                protected[p].extend((i, i+len(full)) for i, _, _ in positions(full, spans))
    existing = {}
    for stem in sorted(storage_headers):
        template = library.get(stem, ())
        if template and all(s.kind != "#" for s in template):
            key = tuple((s.kind, s.value) for s in template)
            existing.setdefault(key, []).append(stem)
            patterns.add(key)
    for pattern in sorted(patterns, key=lambda x: (x not in existing, -len(x), x)):
        if not distinctive(pattern):
            continue
        old = existing.get(pattern, [])
        if len(old) > 1 or (not old and match(pattern, library)):
            continue
        hits, layouts = {}, set()
        for p, spans in groups.items():
            offsets = list(positions(pattern, spans))
            if len(offsets) != 1:
                continue
            i, left, right = offsets[0]
            slots = units[p][2]
            end = i + len(pattern)
            if any(a <= i and end <= b and b-a > len(pattern) for a, b in protected[p]):
                continue
            if ((i and slots[i-1].start == slots[i].start)
                    or (end < len(slots) and slots[end-1].start == slots[end].start)):
                continue
            block = slots[i:end]
            if len({s.name for s in block}) != len(block):
                continue
            hits[p] = i, left, right, block
            if layout(block):
                layouts.add(layout(block))
        if not hits or len(layouts) > 1:
            continue
        if old:
            alias, = old
            names = [s.name for s in library[alias]]
            body = headers[alias]
            if layouts and layout(library[alias]) not in layouts:
                continue
        else:
            if not independent(hits, rows, 3):
                continue
            # Both ends must be separately observed at real declaration boundaries.
            if not all(independent([p for p, v in hits.items() if v[side]], rows, 2)
                       for side in (1, 2)):
                continue
            digest = sha(encode(pattern))
            alias = "slots_" + digest[:10]
            if alias in taken:
                continue
            names, body = render(pattern, next(iter(layouts), ()), digest)
        key = GLOBALS[game] + "/" + alias + ".nss"
        edits, notes = {}, {}
        for p, (i, left, right, block) in hits.items():
            ts, defs, slots = units[p]
            if any(s.kind == "#" and s.name == alias for s in slots):
                continue
            mapping = dict(zip((s.name for s in block), names))
            trial = parents._apply(sources[p], ts, defs, alias, block, mapping)
            if not trial or not all(c in trial for c in comments(sources[p])):
                continue
            edits[p] = cleanup(trial)
            notes[p] = dict(rule="shared_storage", method="overlap", include=alias,
                            logical_header=alias, header=key, header_sha256=sha(body),
                            symbols=mapping, start=i, length=len(pattern), left=left, right=right,
                            reused=bool(old))
        if edits and (old or edits.keys() == hits.keys()):
            yield key, body, edits, notes
