"""Infer shared storage where no known header accounts for a complete run."""

from collections import Counter, defaultdict
from pathlib import Path
import re

from artifacts import sha
from batch import encode
import parents
from restore import cleanup, comments
from slot_map import declarations, match
from verify import GLOBALS


def distinctive(pattern):
    """Reject short lists, counters and repeated zeros without additional anchors."""
    if len(pattern) < 8 or len(set(pattern)) < 6:
        return False
    if not all(len(value) == 1 and re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", value[0])
               for _, value in pattern):
        return False
    if len({kind for kind, _ in pattern}) > 1:
        return True
    values = [float(v[0]) for _, v in pattern]
    return any(abs(a-b) > len(pattern) for a, b in zip(values, values[1:]))


def propose(sources, rows, game, headers, taken):
    library = {k: parents._template(v) for k, v in headers.items() if k != "nwscript"}
    support = defaultdict(dict)
    for p, data in sorted(sources.items()):
        if b"GLOB_" not in data or "sha256" not in rows[p].get("baseline", {}):
            continue
        slots, ts = declarations(data)
        group = [s for s in slots if s.kind != "#"]
        pattern = tuple((s.kind, s.value) for s in group)
        if (not distinctive(pattern) or len({s.name for s in group}) != len(group)
                or any(a.end != b.start for a, b in zip(group, group[1:]))):
            continue
        support[pattern][p] = group, ts
    edits, additions, notes = {}, {}, {}
    for pattern, peers in support.items():
        if (len({Path(p).stem.lower() for p in peers}) < 3
                or len({rows[p]["sha256"] for p in peers}) < 3 or match(pattern, library)):
            continue
        digest = sha(encode(pattern))
        alias = "slots_" + digest[:10]
        if alias in taken:
            continue
        key = GLOBALS[game] + "/" + alias + ".nss"
        names = [f"slot_{digest[:8]}_{i+1}" for i in range(len(pattern))]
        body = "".join(f"{kind} {name} = {v[0]};\r\n" for (kind, v), name in zip(pattern, names)).encode()
        candidates, uses = {}, defaultdict(set)
        for p, (group, ts) in peers.items():
            mapping = dict(zip((s.name for s in group), names))
            data = parents._apply(sources[p], ts, {}, alias, group, mapping)
            if not data or not all(c in data for c in comments(sources[p])):
                continue
            counts = Counter(t.text for t in ts)
            for n, symbol in mapping.items():
                if counts[n] > 1:
                    uses[symbol].add(p)
            candidates[p] = cleanup(data), mapping
        anchors = sorted(n for n, paths in uses.items() if len({Path(p).stem.lower() for p in paths}) >= 2
                         and len({rows[p]["sha256"] for p in paths}) >= 2)
        if (not anchors or len({Path(p).stem.lower() for p in candidates}) < 3
                or len({rows[p]["sha256"] for p in candidates}) < 3):
            continue
        additions[key] = body
        for p, (data, mapping) in candidates.items():
            edits[p] = data
            notes[p] = [dict(rule="shared_storage", include=alias, logical_header=alias, header=key,
                             header_sha256=sha(body), symbols=mapping, common_uses=anchors)]
    return edits, additions, notes
