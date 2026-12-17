"""Find complete leaf declaration blocks in decompilations containing structs."""

from collections import Counter
from functools import lru_cache
import math
import re

from includes import _Unit
from structure import placeholder, tokens


@lru_cache(maxsize=100)
def pattern(header):
    unit = _Unit(header)
    values = tuple(a[1] for a in unit.globals)
    if not unit.complete or len(values) < 6 or len(set(values)) < 4:
        return None
    # Conditional random-order null model for the observed multiset. This
    # ranks patterns by distinctiveness, not by probability of authorship.
    bits = (math.lgamma(len(values) + 1) - sum(math.lgamma(n+1) for n in Counter(values).values())) / math.log(2)
    return values, [g[0] for g in unit.globals], round(bits, 3)


def recover(data, headers):
    if b"GLOB_" not in data or b"#include" in data:
        return data, []
    ts = list(tokens(data.decode("latin1")))
    words = [t.text for t in ts]
    spans = []
    i = 0
    while i + 2 < len(ts):
        if words[i] == "struct":
            try:
                if words[i+2] == "{":
                    i = words.index("}", i) + 1
                i = words.index(";", i) + 1
                continue
            except ValueError:
                return data, []
        if placeholder(words[i+1]) != "global":
            break
        try:
            j = words.index(";", i+2)
        except ValueError:
            return data, []
        expr = words[i+3:j]
        if len(expr) == 4 and expr[:2] == ["(", "-"] and expr[-1] == ")":
            expr = expr[1:3]
        spans.append((i, j, (words[i], *expr)))
        i = j + 1
    rename, edits, evidence = {}, {}, []
    for key, header in sorted(headers.items()):
        if key == "nwscript" or not re.fullmatch(r"[a-zA-Z_]\w*", key) or b"#include" in header:
            continue
        pat = pattern(header)
        if not pat:
            continue
        values, names, bits = pat
        windows = [spans[i:i+len(values)] for i in range(len(spans)-len(values)+1)
                   if spans[i][2] == values[0]]
        matches = [block for block in windows if tuple(s[2] for s in block) == values
                   and all(a[1]+1 == b[0] for a,b in zip(block, block[1:]))]
        if len(matches) != 1 or bits < 32 or set(names).intersection(words):
            continue
        block = matches[0]
        mapping = {words[x+1]:name for (x, _, _), name in zip(block, names)}
        if len(mapping) != len(names) or set(mapping).intersection(rename):
            return data, []
        if set(mapping.values()).intersection(rename.values()):
            return data, []
        edits[block[0][0]] = (block[-1][1], key)
        rename.update(mapping)
        evidence.append(dict(rule="ordered_globals", include=key, symbols=mapping, order_bits=bits))
    if not edits:
        return data, []
    newline = b"\r\n" if b"\r\n" in data else b"\n"
    parts, tail = [], 0
    for i, t in enumerate(ts):
        if t.start < tail:
            continue
        if i in edits:
            end, key = edits[i]
            parts.extend([data[tail:t.start], newline, b'#include "' + key.encode('ascii') + b'"', newline])
            tail = ts[end].end
        elif t.text in rename:
            if i and words[i-1] in (".", "int", "object", "float", "string", "vector", "effect", "location"):
                return data, []
            parts.extend([data[tail:t.start],rename[t.text].encode("ascii")])
            tail = t.end
    return b"".join(parts + [data[tail:]]), evidence
