"""Lift co-supported routines and nested support sets into inferred headers.

A shared child can have more callers than any of its parents. Partition by
exact support, emitting the largest sets first. A mutual recursion cycle
must stay in one partition. No claim of an original header or spelling is
made. The caller must check every pair and discard incomplete support sets.
"""

from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import PurePosixPath
import re

from module_headers import _Script
from restore import cleanup, comments, indent
from structure import placeholder
from variants import _header_name, _independent, _local_names, indent_header
from verify import GLOBALS


def _keys(script, eligible):
    """Hash ordered call closures, including edges back to earlier nodes."""
    if not hasattr(script, "defs"):
        return {}, {}
    words = script.words
    private = _local_names(script)
    if private is None:
        return {}, {}
    # A struct field is not a script global. The private-name index
    # intentionally over-approximates those names. Keep top-level tokens
    # only, retaining each struct type and each variable using that type.
    depth = 0
    outer = set()
    for word in words:
        depth += (word == "{") - (word == "}")
        if depth == 0:
            outer.add(word)
    private.intersection_update(outer)
    # Allow only simple literal-bound int slots, keeping both original
    # spelling and initializer in the evidence. Storage stays in the caller.
    globals_ = {}
    stop = min(f.start for f in script.defs.values())
    for i in range(stop - 4):
        if (words[i] == "int" and placeholder(words[i+1]) == "global"
                and words[i+2] == "=" and words[i+3].isdigit() and words[i+4] == ";"):
            globals_[words[i+1]] = words[i+3]

    bodies = {}
    for name in sorted(eligible & script.defs.keys()):
        f = script.defs[name]
        if (placeholder(name) != "function" or words[f.start+1] != name
                or "=" in words[f.start:f.body]):
            continue
        tokens = words[f.start:f.end]
        if any(t in private and t not in globals_ for t in tokens):
            continue
        if any(placeholder(t) == "global" and t not in globals_ for t in tokens):
            continue
        bodies[name] = tokens

    keys, closures = {}, {}
    for root in bodies:
        queue = [root]
        ids = {root: "@0"}
        graph = []
        for node in queue:
            if node not in bodies:
                break
            for word in bodies[node]:
                if word in script.defs or placeholder(word) == "function":
                    if word not in ids:
                        ids[word] = "@" + str(len(queue))
                        queue.append(word)
                    word = ids[word]
                elif word in globals_:
                    word += "=" + globals_[word]
                graph.append(word)
        else:
            keys[root] = sha256("\0".join(graph).encode("latin1")).hexdigest()
            closures[root] = set(queue)
    # Identical aliases in one consumer do not establish which one to move.
    counts = Counter(keys.values())
    unique = {k: name for name, k in keys.items() if counts[k] == 1}
    children = {k: {keys[n] for n in closures[name]} for k, name in unique.items()}
    return unique, children


def _clusters(scripts, eligible, rows):
    support, dependencies, sizes = defaultdict(dict), {}, {}
    for path, script in scripts.items():
        unique, closures = _keys(script, eligible[path])
        for k, name in unique.items():
            support[k][path] = name
            dependencies[k] = closures[k]
            f = script.defs[name]
            sizes[k] = f.end - f.body

    # This is a partial order: an eligible child must occur in every
    # consumer of the root. All equal-support keys share one header.
    groups = defaultdict(set)
    for key, users in support.items():
        if (_independent(users, rows)
                and all(users.keys() <= support[dep].keys() for dep in dependencies[key])):
            groups[tuple(users)].add(key)
    selected = set()
    for paths, group in groups.items():
        parent = PurePosixPath(paths[0]).parent
        module = parent.parent.name == "Modules" and all(
            PurePosixPath(p).parent == parent for p in paths)
        for key in group:
            # The exact same caller set and a substantial companion body give
            # small helpers more support than an isolated short match.
            if module and sizes[key] >= 12:
                script = scripts[paths[0]]
                f = script.defs[support[key][paths[0]]]
                resources = {word for word in script.words[f.body:f.end]
                             if re.fullmatch(r'"[A-Za-z][A-Za-z0-9_]{5,15}"', word)}
                if len(resources) >= 2 or (len(group) > 1 and max(sizes[k] for k in group) >= 20):
                    selected.update(dependencies[key])
            # Exclude unanchored wrappers. A small routine can be supported
            # by its occurrence inside an independently repeated larger graph.
            if sizes[key] >= 20 and (len(dependencies[key]) > 1 or len(group) > 1):
                selected.update(dependencies[key])
    for paths, group in sorted(groups.items(), key=lambda g: (-len(g[0]), g[0])):
        keys = tuple(sorted(group & selected))
        if keys:
            yield paths, keys, support, set.union(*(dependencies[k] for k in keys)) - group


def _insert_after_declarations(data, directive):
    """Make earlier imports and slots available before the lifted definitions."""
    if data.count(directive) != 1:
        return
    text = data.replace(directive, b"", 1)
    script = _Script(text, self_calls=True)
    if not hasattr(script, "defs"):
        return
    pos = script.ts[min(f.start for f in script.defs.values())].start
    return indent(cleanup(text[:pos] + b"\n" + directive + b"\n" + text[pos:]))


def propose(sources, eligible, rows, game, taken, hints):
    """Return candidate sources, generated headers, and evidence for raw-pair checks."""
    scripts = {p: _Script(sources[p], self_calls=True)
               for p in sorted(sources.keys() & eligible.keys())
               if eligible[p] and p.startswith(game + "/")}
    reserved = {name.lower() for name in taken}
    reserved.update(PurePosixPath(p).stem.lower() for p in sources)
    edits, additions, notes, placed = {}, {}, defaultdict(list), {}
    for paths, keys, support, children in _clusters(scripts, eligible, rows):
        if not children <= placed.keys():
            continue
        labels = {}
        for key in keys:
            claims = {tuple(hints[p][name]) for p, name in support[key].items()
                      if name in hints.get(p, {})}
            if len(claims) == 1:
                labels[key] = next(iter(claims))
        owners = {v[0] for v in labels.values()}
        logical = next(iter(owners)) if len(owners) == 1 else "shared"
        digest = sha256("".join(keys).encode("ascii")).hexdigest()
        alias = _header_name(logical, digest, reserved)
        header = GLOBALS[game] + "/" + alias + ".nss"
        names = {k: labels.get(k, ("", "helper"))[1] + "_v" + k[:8] for k in keys}
        if len(set(names.values())) != len(names):
            continue
        staged = {}
        for path in paths:
            script = _Script(edits[path], self_calls=True) if path in edits else scripts[path]
            symbols = {support[k][path]: names[k] for k in keys}
            result = script.render(symbols, alias)
            if not result:
                break
            body, lifted = result
            after = _insert_after_declarations(body, f'#include "{alias}"'.encode("ascii"))
            if not after or any(c not in after for c in comments(script.data)):
                break
            staged[path] = after, lifted, symbols
        else:
            donor = paths[0]
            additions[header] = indent_header(staged[donor][1])
            reserved.add(alias)
            placed.update(dict.fromkeys(keys, alias))
            for p, (after, _, symbols) in staged.items():
                edits[p] = after
                notes[p].append(dict(rule="shared_variant", strategy="support_graph",
                                     include=alias, logical_header=logical, header=header,
                                     header_sha256=sha256(additions[header]).hexdigest(),
                                     symbols=symbols, representative=donor, variant=digest,
                                     prerequisites=sorted({placed[k] for k in children}),
                                     name_hints={names[k]: labels[k] for k in labels}))
    return edits, additions, dict(notes)
