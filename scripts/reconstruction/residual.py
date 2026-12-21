"""Detect release-specific copies of header globals and indirect imports."""

import re
from functools import lru_cache

import parents
from structure import tokens


def value(slot):
    # Do not conflate engine constants without checking the actual table.
    return slot.kind, slot.value


@lru_cache(maxsize=4)
def boolean_values(table):
    return {k.decode(): v.decode() for k, v in re.findall(
        rb'(?m)^int\s+(TRUE|FALSE)\s*=\s*([01])\s*;', table)}


def layout(data):
    if b"GLOB_" not in data:
        return (), (), ()
    ts = list(tokens(data.decode("latin1")))
    slots = parents._slots(ts, False)
    direct = tuple(s.name for s in slots if s.kind == "#")
    fields = tuple(s for s in slots if s.kind != "#")
    if not fields or any(s.kind == "#" for s in slots[len(direct):]):
        return (), (), ()
    return ts, direct, fields


@lru_cache(maxsize=256)
def _header(data):
    fields = parents._template(data)
    return tuple(s.name for s in fields if s.kind == "#"), tuple(s for s in fields if s.kind != "#")


def _alternatives(headers, direct, fields):
    constants = boolean_values(headers["nwscript"])
    for stem, header in sorted(headers.items()):
        if stem == "nwscript" or stem in direct:
            continue
        deps, expected = _header(header)
        if len(expected) != len(fields) or (deps and deps != direct):
            continue
        mismatches = []
        for i, (a, b) in enumerate(zip(fields, expected)):
            if a.kind != b.kind or "." in a.name or "." in b.name:
                break
            if a.value != tuple(constants.get(w, w) for w in b.value):
                if not (a.kind == "int" and len(a.value) == len(b.value) == 1
                        and a.value[0].isdigit() and b.value[0].isdigit()):
                    break
                mismatches.append(i)
        else:
            yield stem, deps, expected, mismatches


def _flatten(stem, headers, seen):
    if stem in seen:
        return []
    seen.add(stem)
    deps, fields = _header(headers[stem])
    result = []
    for name in deps:
        if name not in headers:
            return None
        expanded = _flatten(name, headers, seen)
        if expanded is None:
            return None
        result.extend(expanded)
    return result + list(fields)


def recover(data, headers, stats, support):
    ts, direct, fields = layout(data)
    if len(fields) < 8 or not direct:
        return data, []
    options = list(_alternatives(headers, direct, fields))
    if len(options) != 1:
        return data, []
    stem, deps, expected, differences = options[0]
    mapping = {f.name: g.name for f, g in zip(fields, expected)}
    if len(mapping) != len(fields) or len(set(mapping.values())) != len(fields):
        return data, []
    if set(mapping.values()).intersection(t.text for t in ts):
        return data, []
    if differences:
        # Require a repeated version with a single run of changed integer
        # initializers and an exact uncommon anchor outside that run.
        if (not deps or support < 5 or differences[-1]-differences[0]+1 != len(differences)
                or len(differences)*2 >= len(fields)
                or not any(f.kind == "string" and f.value for f in fields)):
            return data, []
        if any(i and t.text in mapping and ts[i-1].text in parents._SCALARS | {"."}
               and i-1 not in {s.start for s in fields} for i,t in enumerate(ts)):
            return data, []
        # Reuse declaration spellings only. Never replace the differing values.
        parts, pos = [], 0
        for t in ts:
            if t.text in mapping:
                parts.extend([data[pos:t.start], mapping[t.text].encode("ascii")])
                pos = t.end
        return b"".join(parts+[data[pos:]]), [dict(rule="variant_names", header=stem,
            symbols=mapping, distinct_sources=support, differing_slots=differences)]

    # If a leaf is only observed transitively, prefer a uniquely supported
    # direct parent whose unresolved storage consists of exactly that leaf.
    if deps or stats[stem]["direct"] or len(set(map(value, fields))) < 6:
        return data, []
    choices = []
    for outer, prior in sorted(stats.items()):
        if outer in direct or outer not in headers or prior["direct"] < 10 or prior["score"] < .90:
            continue
        seen = set()
        for key in direct:
            _flatten(key, headers, seen)
        remaining = _flatten(outer, headers, seen)
        if stem in seen and remaining == list(expected):
            choices.append(outer)
    if len(choices) != 1:
        return data, []
    changed = parents._apply(data, ts, {}, choices[0], fields, mapping)
    if changed is None:
        return data, []
    return changed, [dict(rule="indirect_storage", include=choices[0], header=stem,
                          symbols=mapping, support=stats[choices[0]])]
