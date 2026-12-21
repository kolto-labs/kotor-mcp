"""Identify shared helper implementations without depending on decompiler numbering."""

from collections import Counter, defaultdict
from functools import lru_cache
import hashlib

import helpers
from structure import functions, placeholder, tokens


def digest(values):
    return hashlib.sha256("\0".join(values).encode("latin1")).hexdigest()


def shape(words, fn):
    """Preserve literals, operations and binding relationships. Mask local spellings."""
    local, result = {}, []
    for i in range(fn.start, fn.end):
        word = words[i]
        if i == fn.start+1:
            word = "@self"
        elif i > fn.start+1 and words[i-1] in helpers._TYPE and helpers._ID.fullmatch(word):
            local.setdefault(word, "@" + str(len(local)))
        result.append(local.get(word, word))
    return result


def fingerprint(words, funcs):
    """Serialise the reachable local call graph in first-use order, including cycles."""
    bodies = {f.name: shape(words, f) for f in funcs if placeholder(f.name) == "function"}
    result = {}
    for name in bodies:
        queue = [name]
        ids = {name: "$0"}
        graph = []
        for node in queue:
            body = []
            for token in bodies[node]:
                if token in bodies:
                    if token not in ids:
                        ids[token] = "$" + str(len(ids))
                        queue.append(token)
                    token = ids[token]
                body.append(token)
            graph.append(digest(body))
        result[name] = digest(graph)
    return result


def signature(w, f, engine):
    """Ordered engine calls and literals survive most changes in decompiler formatting."""
    params = helpers._params(w[f.start+3:f.body-1])
    if params is None or w[f.start+1] != f.name:
        return None
    events = []
    for i in range(f.body+1, f.end-1):
        t = w[i]
        if t.startswith('"') or (w[i+1] == "(" and t in engine):
            events.append(t)
    return w[f.start], tuple(p[0] for p in params), tuple(events)


@lru_cache(maxsize=4)
def engine_names(table):
    w = helpers._header(table)[0]
    return frozenset(w[i] for i in range(len(w)-1) if w[i+1] == "(")


@lru_cache(maxsize=64)
def catalog(closure, table):
    candidates = defaultdict(list)
    counts = Counter()
    engine = engine_names(table)
    for stem, source in closure:
        words, funcs, _ = helpers._header(source)
        for f in funcs:
            counts[f.name] += 1
            key = signature(words, f, engine)
            if key and not placeholder(f.name):
                candidates[key].append((stem, f.name))
    return {key: hits[0] for key, hits in candidates.items() if len(hits) == 1 and counts[hits[0][1]] == 1}


def inspect(data, headers):
    ts = list(tokens(data.decode("latin1")))
    w = tuple(t.text for t in ts)
    funcs = list(functions(ts))
    keys = fingerprint(w, funcs)
    closure = helpers._closure(w, headers)
    lib = catalog(closure, headers["nwscript"])
    engine = engine_names(headers["nwscript"])
    for fn in funcs:
        if fn.name not in keys or fn.end-fn.body < 12:
            continue
        sig = signature(w, fn, engine)
        trace = sig[2] if sig else ()
        candidate = lib.get(sig)
        # Repeated calls to a single API, apart from distinctive literal arguments,
        # can implement many unrelated operations.
        if len(set(trace)) < 3 or len(trace) < 5:
            candidate = None
        yield fn.name, keys[fn.name], candidate, trace


def substitute(data, mapping):
    """Drop definitions and matching prototypes. Reject non-call uses and collisions."""
    ts = list(tokens(data.decode("latin1")))
    w = tuple(t.text for t in ts)
    defs = [f for f in functions(ts) if f.name in mapping]
    if (Counter(f.name for f in defs) != Counter(mapping.keys())
            or set(mapping.values()).intersection(w)
            or len(set(mapping.values())) != len(mapping)):
        return None
    omit = {}
    uses = defaultdict(list)
    for i, word in enumerate(w):
        if word in mapping:
            uses[word].append(i)
    for f in defs:
        omit[f.start] = f.end
        for i in uses[f.name]:
            if w[i+1:i+2] != ("(",) or not i or w[i-1] == ".":
                return None
            if i == f.start+1 or w[i-1] not in helpers._TYPE | {"void"}:
                continue
            end = i-1 + f.body-f.start
            if w[i-1:end] != w[f.start:f.body] or w[end:end+1] != (";",):
                return None
            omit[i-1] = end+1
    parts, tail = [], 0
    for i, t in enumerate(ts):
        if t.start < tail:
            continue
        if i in omit:
            parts.append(data[tail:t.start])
            tail = ts[omit[i]-1].end
        elif t.text in mapping:
            parts.extend([data[tail:t.start], mapping[t.text].encode("ascii")])
            tail = t.end
    return b"".join(parts + [data[tail:]])


def links(w, f, fnames):
    return tuple(w[i] for i in range(f.body+1, f.end-1) if w[i+1] == "(" and w[i] in fnames)


@lru_cache(maxsize=64)
def library_graph(closure, table):
    defs = [(stem, w, f) for stem, data in closure for w, funcs, _ in [helpers._header(data)]
            for f in funcs]
    names = Counter(f.name for _, _, f in defs)
    engine = engine_names(table)
    info = {f.name: (stem, signature(w, f, engine), links(w, f, names))
            for stem, w, f in defs if names[f.name] == 1}
    return {k: v for k, v in info.items() if v[1]}


def expand(data, headers, seeds):
    """Bind a wrapper's helper calls positionally only when the signatures agree."""
    w, funcs, _ = helpers._header(data)
    table = headers["nwscript"]
    library = library_graph(helpers._closure(w, headers), table)
    names = set(library).union(f.name for f in funcs)
    specs = {f.name: (signature(w, f, engine_names(table)), links(w, f, names))
             for f in funcs if placeholder(f.name) == "function"}
    claims = defaultdict(set)
    pending = list(seeds.items())
    while pending:
        old, new = pending.pop()
        if new in claims[old] or old not in specs or new not in library or new in w:
            continue
        sig, children = specs[old]
        _, expected, targets = library[new]
        if sig != expected:
            continue
        if len(children) != len(targets) or any(
            (a not in specs and a != b) or (a in specs and (b not in library or specs[a][0] != library[b][1]))
            for a, b in zip(children, targets)
        ):
            continue
        claims[old].add(new)
        pending.extend(zip(children, targets))
    counts = Counter(n for group in claims.values() for n in group)
    return {k: n for k, group in claims.items() if len(group) == 1
            for n in group if counts[n] == 1}


def branches(data, seeds, mapping):
    """Only consider whole call subgraphs, including recursive and mutual calls."""
    words, funcs, _ = helpers._header(data)
    names = {g.name for g in funcs if placeholder(g.name) == "function"}
    edges = {f.name: set(links(words, f, names)) for f in funcs}
    groups = {}
    for name in sorted(seeds.keys() & mapping.keys()):
        seen, pending = set(), [name]
        while pending:
            node = pending.pop()
            if node not in seen:
                seen.add(node)
                pending.extend(edges[node])
        if seen <= mapping.keys():
            groups[name] = frozenset(seen)
    return dict(sorted(groups.items()))
