"""Disambiguate identical helper bodies with shared literal call arguments."""

from collections import Counter, defaultdict
from functools import lru_cache
import re

import helpers
from structure import functions, placeholder, tokens


def literals(words):
    """Look at a call's first token, allowing extra expression grouping."""
    out = defaultdict(set)
    for i, word in enumerate(words):
        if word.startswith('"') and len(word) >= 14:
            j = i-1
            while j >= 0 and words[j] == "(":
                j -= 1
            if j >= 0 and j < i-1 and helpers._ID.fullmatch(words[j]):
                out[words[j]].add(word)
    return out


@lru_cache(maxsize=64)
def repeated(closure, table):
    constants, defaults, _ = helpers._index(closure, table)
    names = Counter()
    targets = defaultdict(list)
    messages = defaultdict(set)
    for stem, data in closure:
        words, funcs, _ = helpers._header(data)
        for name, strings in literals(words).items():
            for literal in strings:
                messages[literal].add(name)
        for f in funcs:
            names[f.name] += 1
            sig = helpers._signature(words, f, constants, defaults)
            if sig and sig[1] == ("string",):
                targets[sig].append((f.name, stem))
    return ({sig: dict(group) for sig, group in targets.items()
             if len(group) > 1 and all(names[name] == 1 for name, _ in group)},
            dict(messages))


def recover(data, headers):
    if b"#include" not in data or not re.search(rb"\bsub\d+\s*\(\s*string\s", data):
        return data, []
    ts = list(tokens(data.decode("latin1")))
    w = tuple(t.text for t in ts)
    closure = helpers._closure(w, headers)
    table = headers["nwscript"]
    matches, messages = repeated(closure, table)
    if not matches:
        return data, []
    constants, defaults, _ = helpers._index(closure, table)
    args = literals(w)
    by_name = defaultdict(list)
    for f in functions(ts):
        by_name[f.name].append(f)
    chosen = {}
    for old, defs in by_name.items():
        if placeholder(old) != "function" or len(defs) != 1 or len(args[old]) < 2:
            continue
        f = defs[0]
        choices = matches.get(helpers._signature(w, f, constants, defaults))
        if not choices:
            continue
        shared = sorted(args[old].intersection(messages))
        names = set().union(*(messages[s] for s in shared))
        if len(shared) < 2 or len(names) != 1:
            continue
        name, = names
        if name in w or name not in choices:
            continue
        spans = [(f.start, f.end)]
        for i, word in enumerate(w):
            if word != old or i == f.start+1:
                continue
            if w[i+1:i+2] != ("(",) or not i or w[i-1] == ".":
                break
            if w[i-1] in helpers._TYPE | {"void"}:
                end = i+f.body-f.start-1
                if w[i-1:end] != w[f.start:f.body] or w[end:end+1] != (";",) or len(spans) > 1:
                    break
                spans.append((i-1, end+1))
        else:
            chosen[old] = (name, choices[name], spans, shared)
    used = Counter(v[0] for v in chosen.values())
    rename, omit, evidence = {}, {}, []
    for old, (new, stem, spans, strings) in chosen.items():
        if used[new] == 1:
            rename[old] = new
            omit.update(spans)
            evidence.append(dict(rule="literal_caller", include=stem, symbols={old:new},
                                 literals=strings))
    if not evidence:
        return data, []
    parts, pos = [], 0
    for i, t in enumerate(ts):
        if t.start < pos:
            continue
        if i in omit:
            parts.append(data[pos:t.start])
            pos = ts[omit[i]-1].end
        elif t.text in rename:
            parts.extend([data[pos:t.start], rename[t.text].encode("ascii")])
            pos = t.end
    return b"".join(parts+[data[pos:]]), evidence
