"""Find intact leaf declarations inside otherwise incompatible header layouts.

An exact run extending well beyond the leaf is evidence for its *storage*.
Its original direct parent may remain ambiguous. Never import a parent with
missing, additional or reordered globals to obtain a closer-looking result.
"""

from collections import Counter
from functools import lru_cache

import helpers
import parents
from residual import boolean_values
from structure import tokens


def _key(slot, constants):
    return slot.kind, tuple(constants.get(word, word) for word in slot.value)


def _expand(name, library, seen):
    """Track the declaring header of every slot. Reject unknown layouts."""
    if name in seen or not library.get(name):
        return None
    seen.add(name)
    result = []
    for field in library[name]:
        if field.kind == "#":
            sub = _expand(field.name, library, seen)
            if not sub:
                return None
            result.extend(sub)
        else:
            result.append((name, field))
    return result


@lru_cache(maxsize=8)
def _layouts(items):
    constants = boolean_values(dict(items).get("nwscript", b""))
    library = {k: parents._template(v) for k, v in items
               if k != "nwscript" and parents._NAME.fullmatch(k)}
    leaves, expanded = {}, {}
    for stem, slots in library.items():
        if all(f.kind != "#" for f in slots):
            if len(slots) >= 4 and all("." not in f.name for f in slots):
                values = tuple(_key(f, constants) for f in slots)
                leaves[stem] = (values, slots)
            continue
        layout = _expand(stem, library, set())
        if layout:
            expanded[stem] = (tuple(n for n, _ in layout),
                              tuple(_key(f, constants) for _, f in layout))
    return leaves, expanded


def _context(values, start, length, offset, expected):
    """Count the maximal exact contiguous match containing the entire leaf."""
    left = 0
    while left < min(start, offset) and values[start-left-1] == expected[offset-left-1]:
        left += 1
    right = length
    while (start+right < len(values) and offset+right < len(expected)
           and values[start+right] == expected[offset+right]):
        right += 1
    run = values[start-left:start+right]
    # Require independent anchors beyond the leaf. A long run of consecutive
    # integer flags alone carries little information about header identity.
    mixed = len({kind for kind, _ in run}) >= 2
    signed = sum(bool(value and value[0] == "-") for _, value in run)
    if (len(run) >= 32 and len(run) >= length+12 and len(set(run)) >= 14
            and (mixed or signed >= 3)):
        return len(run)


def _matches(slots, leaves, expanded):
    values = tuple(_key(s, {}) for s in slots)
    counts = Counter(v for v, _ in leaves.values())
    for leaf, (pattern, fields) in leaves.items():
        length = len(fields)
        if counts[pattern] != 1 or len(set(pattern)) < 4:
            continue
        positions = [i for i in range(len(values)-length+1) if values[i:i+length] == pattern]
        if len(positions) != 1:
            continue
        start, = positions
        block = slots[start:start+length]
        if any("." in s.name for s in block) or any(
                a.end != b.start for a, b in zip(block, block[1:])):
            continue
        mapping = {s.name: f.name for s, f in zip(block, fields)}
        if len(mapping) != length or len(set(mapping.values())) != length:
            continue
        witnesses = {}
        for outer, (owners, expected) in expanded.items():
            if leaf not in owners:
                continue
            offset = owners.index(leaf)
            matched = _context(values, start, length, offset, expected)
            if matched:
                witnesses[outer] = matched
        yield start, leaf, block, mapping, witnesses


def _wrapper(data, ts, slots, start, leaf, block, mapping, expanded, headers):
    """An adjacent direct dependency plus an intact leaf may explain a wrapper.

    Require independent body matches to functions owned both by the wrapper
    and by the leaf. A sequence of directives alone cannot identify a wrapper.
    """
    if not start or slots[start-1].kind != "#" or b"sub" not in data:
        return None
    direct = slots[start-1]
    imports = [s.name for s in slots if s.kind == "#"]
    if len(imports) != len(set(imports)) or leaf in imports or direct.name in expanded:
        return None
    trials = []
    for name, (owners, _) in expanded.items():
        prefix = len(owners)-len(block)
        if name in imports or prefix < 1 or owners != (direct.name,)*prefix + (leaf,)*len(block):
            continue
        trial = parents._apply(data, ts, {}, name, (direct, *block), mapping)
        if not trial:
            continue
        changed, hits = helpers.recover(trial, headers)
        matches = Counter(h["include"] for h in hits)
        if matches[name] and matches[leaf] >= 2:
            evidence = dict(rule="flattened_wrapper", include=name,
                            children=[direct.name, leaf], symbols=mapping)
            trials.append((changed, [evidence, *hits]))
    return trials[0] if len(trials) == 1 else None


def recover(data: bytes, headers: dict[str, bytes]) -> tuple[bytes, list[dict]]:
    """Propose complete header substitutions for subsequent binary verification."""
    if b"GLOB_" not in data:
        return data, []
    ts = list(tokens(data.decode("latin1")))
    slots = parents._slots(ts, False)
    if not slots or helpers._imports(tuple(t.text for t in ts)) != tuple(
            s.name for s in slots if s.kind == "#"):
        return data, []
    leaves, expanded = _layouts(tuple(sorted(headers.items())))
    matches = sorted(_matches(slots, leaves, expanded))
    if any(a[0]+len(a[2]) > b[0] for a, b in zip(matches, matches[1:])):
        return data, []
    if any(s.kind == "#" for s in slots):
        # An already imported header may transitively supply one of the
        # matched layouts. Only consolidate the independently proven wrapper.
        if len(matches) == 1:
            start, leaf, block, mapping, _ = matches[0]
            result = _wrapper(data, ts, slots, start, leaf, block, mapping, expanded, headers)
            if result:
                return result
        return data, []
    counts = Counter(s.name for s in slots)
    evidence = []
    # Right to left so earlier token offsets remain valid. Refresh tokens
    # after each edit because uses can appear after the declaration range.
    for _, leaf, block, mapping, witnesses in reversed(matches):
        if not witnesses or any(counts[n] != 1 for n in mapping):
            continue
        changed = parents._apply(data, ts, {}, leaf, block, mapping)
        if changed is not None:
            data = changed
            ts = list(tokens(data.decode("latin1")))
            evidence.append(dict(rule="intact_leaf", include=leaf, symbols=mapping,
                                 context_slots=witnesses, direct_parent="unresolved"))
    if not evidence:
        return data, []
    data, hits = helpers.recover(data, headers)
    return data, [*reversed(evidence), *hits]
