"""Infer module-local include variants from repeated debug messages.

This creates hypotheses only. Validate each consumer independently using
the exact generated header and the same external include context.
"""

from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import PurePosixPath
import re

if __package__:
    from .structure import functions, placeholder, tokens
else:
    from structure import functions, placeholder, tokens


_LABEL = re.compile(
    r'"([A-Za-z_]\w*): ([A-Za-z_]\w*)(?:\(\))?(?: entered)?"', re.ASCII)
_ENTRY = {"main", "StartingConditional"}


def _digest(value):
    return sha256(repr(value).encode("latin1")).hexdigest()


def _label(word):
    match = _LABEL.fullmatch(word)
    if match and "inc" in match[1].lower().split("_") and match[2] not in _ENTRY:
        return match[1].lower(), match[2]


class _Script:
    """Fingerprint generated helpers while binding local call edges to bodies."""

    def __init__(self, data, *, self_calls=False):
        self.data = data
        self.ts = list(tokens(data.decode("latin1")))
        w = self.words = [t.text for t in self.ts]
        self.by_key = {}
        self.labels = {}
        self.dependencies = {}
        self.prototypes = {}
        fs = list(functions(self.ts))
        defs = {f.name: f for f in fs}
        if len(fs) != len(defs) or not _ENTRY.intersection(defs):
            return
        self.defs = defs
        # Only top-level, identical prototypes are safe to remove.
        depth = 0
        for i, word in enumerate(w):
            depth += (word == "{") - (word == "}")
            if depth or word not in defs or not i:
                continue
            f = defs[word]
            if i == f.start + 1:
                continue
            size = f.body - f.start
            j = i-1 + size
            if w[i-1:j] != w[f.start:f.body] or w[j:j+1] != [";"] or word in self.prototypes:
                return
            self.prototypes[word] = (i-1, j+1)
        keys = {}
        pending = set()

        def fingerprint(name):
            if name in keys:
                return keys[name]
            f = defs.get(name)
            if (not f or name in pending or f.body < f.start+4 or w[f.start+1] != name
                    or "=" in w[f.start:f.body]):
                return None
            pending.add(name)
            deps = set()
            body = [w[f.start]]
            for i in range(f.start+2, f.end):
                token = w[i]
                kind = placeholder(token)
                if kind == "global" or token in _ENTRY:
                    return None
                if kind == "function":
                    if w[i+1:i+2] != ["("]:
                        return None
                    if self_calls and token == name:
                        body.append("@self")
                        continue
                    child = fingerprint(token)
                    if not child:
                        return None
                    deps.add(child)
                    token = "@" + child
                elif token in defs:
                    return None  # Do not move calls to script-local named helpers.
                body.append(token)
            key = _digest(body)
            self.dependencies[key] = deps
            keys[name] = key
            pending.remove(name)
            return key

        for f in fs:
            if placeholder(f.name) == "function":
                fingerprint(f.name)
        counts = Counter(keys.values())
        for name, key in keys.items():
            if counts[key] != 1:
                continue
            self.by_key[key] = name
            j = defs[name].body+1
            # The first statement must actually log the literal. Merely
            # mentioning the include stem elsewhere is insufficient.
            if w[j:j+2] in (["AurPostString", "("], ["PrintString", "("]):
                label = _label(w[j+2])
                if label and w[j+3] in (",", ")"):
                    self.labels[key] = label

    def closure(self, roots):
        result, stack = set(), list(roots)
        while stack:
            k = stack.pop()
            if k not in self.by_key:
                return set()
            if k not in result:
                result.add(k)
                stack.extend(self.dependencies[k])
        return result

    def render(self, symbols, alias):
        """Return edited consumer and its proposed declarations and definitions."""
        if set(symbols.values()).intersection(self.words):
            return
        spans, prototypes, bodies = {}, [], []
        for name in symbols:
            f = self.defs[name]
            spans[f.start] = f.end
            if name in self.prototypes:
                start, end = self.prototypes[name]
                spans[start] = end
            # Keep comments in the original consumer. The generated header
            # uses only code tokens and whitespace from its representative.
            pieces = []
            for i in range(f.start, f.end):
                t = self.ts[i]
                if i > f.start:
                    gap = self.data[self.ts[i-1].end:t.start]
                    pieces.append(gap if not gap.strip() else b" ")
                if i == f.body:
                    prototypes.append(b"".join(pieces).rstrip() + b";")
                pieces.append(symbols.get(t.text, t.text).encode("latin1"))
            bodies.append(b"".join(pieces))
        eol = b"\r\n" if b"\r\n" in self.data else b"\n"
        parts, tail, installed = [], 0, False
        for i, t in enumerate(self.ts):
            if t.start < tail:
                continue
            if i in spans:
                parts.append(self.data[tail:t.start])
                if not installed:
                    if self.data[:t.start].split(b"\n")[-1].strip():
                        parts.append(eol)
                    parts.extend([b'#include "' + alias.encode("ascii") + b'"', eol])
                    installed = True
                for j in range(i+1, spans[i]):
                    gap = self.data[self.ts[j-1].end:self.ts[j].start]
                    if gap.strip():
                        parts.extend([gap, eol])
                tail = self.ts[spans[i]-1].end
                if self.data[tail:].startswith(eol):
                    tail += len(eol)
            elif t.text in symbols:
                if self.words[i+1:i+2] != ["("]:
                    return
                parts.extend([self.data[tail:t.start], symbols[t.text].encode("ascii")])
                tail = t.end
        header = eol.join(prototypes) + eol*2 + (eol*2).join(bodies) + eol
        return b"".join(parts + [self.data[tail:]]), header


def _groups(scripts):
    """Seed with labels seen in separate scripts. Keep callee variants distinct."""
    support = Counter(label for script in scripts.values() for label in set(script.labels.values()))
    seeds = {}
    for path, script in scripts.items():
        labels = {key: label for key, label in script.labels.items() if support[label] >= 2}
        if len(labels) != len(set(labels.values())) or len({label[0] for label in labels.values()}) != 1:
            continue
        family = next(iter(labels.values()))[0]
        closed = script.closure(labels)
        if closed and not (closed & (script.labels.keys() - labels.keys())):
            seeds[path] = (family, closed)
    groups = defaultdict(list)
    for path, (family, closed) in seeds.items():
        script = scripts[path]
        # A parallel, unlabeled wrapper may share the same callable helper.
        # Require exact repetition in another independently labelled script.
        selected = closed.copy()
        for key in script.by_key.keys() - closed:
            if key in script.labels or not script.dependencies[key].intersection(closed):
                continue
            if not script.dependencies[key] <= closed:
                continue
            if any(other != path and bucket == family and key in scripts[other].by_key
                   for other, (bucket, _) in seeds.items()):
                selected.add(key)
        groups[family, tuple(sorted(selected))].append(path)
    return groups


def _alias(family, variant, taken):
    i = 0
    while True:
        candidate = family[:10] + "_" + _digest((variant, i))[:5]
        if candidate not in taken:
            return candidate
        i += 1


def recover(sources: dict[str, bytes]) -> tuple[dict[str, bytes], dict[str, bytes], dict[str, list[dict]]]:
    """Return sparse consumer edits, generated headers and per-consumer evidence."""
    modules = defaultdict(list)
    taken = set()
    for path, data in sorted(sources.items()):
        p = PurePosixPath(path)
        taken.add(p.stem.lower())
        if b"#" in data:
            taken.update(name.decode().lower() for name in re.findall(rb'#\s*include\s*"(\w+)"', data))
        if path.startswith(("K1/Modules/", "TSL/Vanilla/Modules/")):
            modules[p.parent].append(path)

    edits, headers, notes = {}, {}, {}
    for directory, paths in modules.items():
        if sum(b"inc" in sources[p].lower() and b": " in sources[p] for p in paths) < 2:
            continue
        scripts = {p: _Script(sources[p]) for p in paths if b"sub" in sources[p]}
        groups = _groups(scripts)
        variants = Counter(group[0] for group in groups)
        consumers = {p for members in groups.values() for p in members}
        for (family, keys), members in sorted(groups.items()):
            donor = scripts[members[0]]
            variant = _digest(keys)
            names = {k: donor.labels[k][1] if k in donor.labels else "helper_" + k[:10]
                     for k in keys}
            if len(set(names.values())) != len(names):
                continue
            alias = (family if variants[family] == 1 and len(family) <= 16 and family not in taken
                     else _alias(family, variant, taken))
            header_path = str(directory / (alias + ".nss"))
            for path, script in scripts.items():
                if path in members:
                    included = keys
                else:
                    # An unlabeled sibling may use a complete subgraph. Never
                    # pick among competing headers or infer from a lone leaf.
                    if path in consumers or script.labels:
                        continue
                    included = tuple(k for k in keys if k in script.by_key)
                    if len(included) < 2 or not any(script.dependencies[k] for k in included):
                        continue
                    if script.closure(included) != set(included):
                        continue
                    if sum(len(set(script.by_key).intersection(group)) >= 2
                           for _, group in groups) != 1:
                        continue
                if set(names.values()).intersection(script.words):
                    continue
                symbols = {script.by_key[k]: names[k] for k in included}
                result = script.render(symbols, alias)
                if not result:
                    continue
                if header_path not in headers:
                    whole = donor.render({donor.by_key[k]: names[k] for k in keys}, alias)
                    if not whole:
                        break
                    headers[header_path] = whole[1]
                    taken.add(alias)
                edits[path] = result[0]
                notes[path] = [dict(rule="debug_include" if path in members else "debug_include_subset",
                                    logical_header=family, include=alias, header=header_path,
                                    variant=variant, variants=variants[family], symbols=symbols,
                                    labels=sorted(v[1] for k,v in donor.labels.items() if k in keys),
                                    representative=members[0], peers=members)]
    return edits, headers, notes
