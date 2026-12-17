"""Resolve headers with no storage of their own using *their* helper bodies."""

import re
from functools import lru_cache

import helpers
import includes
import parents


def recover(data, headers):
    if not re.search(rb"\bsub\d+\s*\(", data):
        return data, []
    direct = tuple(n.lower() for n in includes._direct(data))
    if not direct or len(direct) != len(set(direct)):
        return data, []
    # Only use a wrapper when it imports the already inferred headers, in
    # order. Additional imports must be fully parsed, storage-free leaves.
    matches = []
    for stem, header in sorted(headers.items()):
        if stem == "nwscript" or stem in direct:
            continue
        slots = parents._template(header)
        if not slots or any(s.kind != "#" or s.name not in headers for s in slots):
            continue
        deps = [s.name for s in slots]
        if tuple(n for n in deps if n in direct) != direct:
            continue
        if any(not empty_leaf(headers[n]) for n in deps if n not in direct):
            continue
        text = re.sub(rb'(?m)^[ \t]*#include "[a-zA-Z0-9_]+"[ \t]*\r?$', b'', data)
        if b"#include" in text:
            continue
        trial = b'#include "' + stem.encode("ascii") + b'"\r\n' + text
        changed, helpers_found = helpers.recover(trial, headers)
        if any(hit["include"] == stem for hit in helpers_found):
            matches.append((changed, [dict(rule="wrapper_helper", include=stem,
                                           children=list(direct)), *helpers_found]))
    return matches[0] if len(matches) == 1 else (data, [])


@lru_cache(maxsize=64)
def empty_leaf(header):
    unit = includes._Unit(header)
    return unit.complete and not unit.globals and not any(
        fn.name in {"main", "StartingConditional"} for fn in unit.functions)
