"""Resolve empty helpers from observed symbolic arguments and header definitions."""

from collections import defaultdict
import re

from helpers import _closure, _header, _ID, _TYPE
from structure import functions, placeholder, tokens


_SYMBOL = re.compile(r"[A-Z][A-Z0-9]*_[A-Z0-9_]+")


def learn(sources):
    """One vote per distinct source for each standalone call with a named argument."""
    observations = defaultdict(lambda: defaultdict(set))
    seen = set()
    for digest, data in sources:
        if digest in seen:
            continue
        seen.add(digest)
        w = [t.text for t in tokens(data.decode("latin1"))]
        for i in range(1, len(w)-4):
            if (w[i-1] in {";", "{", "}"} and w[i+1] == "(" and w[i+3:i+5] == [")", ";"]
                    and _SYMBOL.fullmatch(w[i+2]) and _ID.fullmatch(w[i]) and not placeholder(w[i])):
                observations[w[i+2]][w[i]].add(digest)
    result = {}
    for symbol, choices in sorted(observations.items()):
        if len(choices) != 1:
            continue
        name, votes = next(iter(choices.items()))
        # With a uniform beta prior, eight unanimous observations give 0.90.
        if len(votes) >= 8:
            result[symbol] = dict(name=name, support=len(votes), example=min(votes),
                                  score=round((len(votes)+1)/(len(votes)+2), 6))
    return result


def empty(w, f):
    return (f.end == f.body+2 and f.body == f.start+6 and w[f.start] == "void"
            and w[f.start+3] in _TYPE and _ID.fullmatch(w[f.start+4]))


def recover(data, headers, model):
    """Only resolve one empty unary helper, requiring agreement at every call."""
    if not model or b"#include" not in data or not re.search(rb"\{\s*\}", data):
        return data, []
    ts = list(tokens(data.decode("latin1")))
    w = tuple(t.text for t in ts)
    targets = [f for f in functions(ts) if placeholder(f.name) == "function" and empty(w, f)]
    if len(targets) != 1:
        return data, []
    f, = targets
    spans = [(f.start, f.end)]
    args = {}
    for i, word in enumerate(w):
        if word != f.name or i == f.start+1:
            continue
        if i and w[i-1:i+5] == w[f.start:f.body] and w[i+5:i+6] == (";",) and len(spans) == 1:
            spans.append((i-1, i+6))
        elif (i and w[i-1] in {";", "{", "}"} and w[i+1:i+2] == ("(",)
              and w[i+3:i+5] == (")", ";") and w[i+2] in model):
            args[w[i+2]] = model[w[i+2]]
        else:
            return data, []
    names = {v["name"] for v in args.values()}
    if len(names) != 1 or names.intersection(w):
        return data, []
    name, = names
    found = []
    for stem, source in _closure(w, headers):
        hw, funcs, _ = _header(source)
        for fn in funcs:
            if fn.name == name:
                if not empty(hw, fn) or hw[fn.start+3] != w[f.start+3]:
                    return data, []
                found.append(stem)
    if len(found) != 1:
        return data, []
    remove = dict(spans)
    parts, tail = [], 0
    for i, t in enumerate(ts):
        if t.start < tail:
            continue
        if i in remove:
            parts.append(data[tail:t.start])
            tail = ts[remove[i]-1].end
        elif t.text == f.name:
            parts.extend([data[tail:t.start], name.encode("ascii")])
            tail = t.end
    return b"".join(parts+[data[tail:]]), [dict(rule="symbolic_caller", include=found[0],
                                                symbols={f.name:name}, arguments=args)]
