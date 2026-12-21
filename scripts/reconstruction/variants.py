"""Lift repeated implementations into inferred headers without substituting a library body.

The evidence is shared code and its set of consumers. A name hint alone cannot
justify a substitution. Each caller still needs its own full binary comparison.
"""

from collections import defaultdict
from hashlib import sha256
from pathlib import PurePosixPath
import re

from module_headers import _Script
from verify import GLOBALS
from structure import tokens

_ID = re.compile(r"[a-zA-Z_]\w*", re.ASCII)


def _local_names(script):
    """Collect caller-private storage, types and unresolved external prototypes."""
    w = script.words
    skip = {f.start: f.end for f in script.defs.values()}
    skip.update(script.prototypes.values())
    names = set()
    i = 0
    while i < len(w):
        if i in skip:
            i = skip[i]
        elif w[i:i+2] == ["#", "include"]:
            i += 3
        elif w[i] == "#":
            return None
        elif w[i] == "struct":
            names.update(w[i+1:i+3])
            i += 3
        else:
            # A top-level name followed by ; , = or ( may declare a variable
            # or an external prototype. Conservatively exclude those references.
            if _ID.fullmatch(w[i]) and i+1 < len(w) and w[i+1] in (";", ",", "=", "("):
                names.add(w[i])
            i += 1
    return names


def _independent(paths, rows):
    return (len({PurePosixPath(p).stem.casefold() for p in paths}) >= 2
            and len({rows[p]["sha256"] for p in paths}) >= 2)


def _index(sources, eligible, rows, game):
    scripts, support = {}, defaultdict(list)
    for path in sorted(sources.keys() & eligible.keys()):
        if not eligible[path] or not path.startswith(game + "/"):
            continue
        script = _Script(sources[path], self_calls=True)
        if not script.by_key:
            continue
        private = _local_names(script)
        if private is None:
            continue
        scripts[path] = script
        for key, name in script.by_key.items():
            if name not in eligible[path]:
                continue
            f = script.defs[name]
            if private.isdisjoint(script.words[f.start:f.end]):
                support[key].append(path)
    groups = defaultdict(set)
    for key, paths in support.items():
        if _independent(paths, rows):
            groups[tuple(paths)].add(key)
    return scripts, groups


def _select(scripts, paths, group, hints):
    """Exclude partial graphs. Include small leaves only when a retained root needs them."""
    first = scripts[paths[0]]
    substantial, inferred = set(), {}
    for key in sorted(group):
        name = first.by_key[key]
        f = first.defs[name]
        # A dozen punctuation tokens in a wrapper are weak evidence.
        closure = first.closure([key])
        if f.end - f.body < 20 or not closure or not closure <= group:
            continue
        claims = {tuple(hints[p][scripts[p].by_key[key]]) for p in paths
                  if hints.get(p, {}).get(scripts[p].by_key[key])}
        if len(claims) == 1:
            stem, label = next(iter(claims))
            if _ID.fullmatch(stem) and _ID.fullmatch(label):
                inferred[key] = (stem.lower(), label)
        substantial.add(key)
    if not inferred and len(substantial) < 2:
        return (), {}
    keys = first.closure(substantial)
    if not keys or not keys <= group:
        return (), {}
    return tuple(sorted(keys)), inferred


def _header_name(owner, digest, reserved):
    seed = digest
    while True:
        alias = owner[:7] + "_" + seed[:8]
        if alias not in reserved:
            return alias
        seed = sha256(seed.encode("ascii")).hexdigest()


def indent_header(data):
    """Restore block indentation for generated, comment-free braced routines."""
    if b"/*" in data or b"//" in data or b"#" in data:
        return data
    result = []
    depth = 0
    for line in data.splitlines(keepends=True):
        words = [t.text for t in tokens(line.decode("latin1"))]
        if not words:
            result.append(line)
            continue
        count = depth - (words[0] == "}")
        depth += words.count("{") - words.count("}")
        if min(count, depth) < 0:
            return data
        result.append(b"\t" * count + line.lstrip(b" \t"))
    return data if depth else b"".join(result)


def propose(sources, eligible, rows, game, taken, hints, *, reindent=False):
    """Return sparse edits, generated global header bytes, and per-consumer evidence.

    Use the exact transitive token identity from module_headers. Each identity
    belongs to just one support set, so no extracted helper is duplicated across
    headers. Distinct source paths alone do not establish independent support.
    """
    scripts, groups = _index(sources, eligible, rows, game)
    reserved = {n.lower() for n in taken}
    reserved.update(PurePosixPath(p).stem.lower() for p in sources)
    edits, additions, notes = {}, {}, defaultdict(list)
    for paths, group in sorted(groups.items()):
        keys, labels = _select(scripts, paths, group, hints)
        if not keys:
            continue
        owners = {stem for stem, _ in labels.values()}
        logical = next(iter(owners)) if len(owners) == 1 else "shared"
        digest = sha256("".join(keys).encode("ascii")).hexdigest()
        alias = _header_name(logical, digest, reserved)
        header = GLOBALS[game] + "/" + alias + ".nss"
        names = {k: labels.get(k, ("", "helper"))[1] + "_v" + k[:8] for k in keys}
        if len(set(names.values())) != len(keys):
            continue
        results = {}
        for path in paths:
            script = _Script(edits[path], self_calls=True) if path in edits else scripts[path]
            if not set(keys) <= script.by_key.keys():
                continue
            symbols = {script.by_key[k]: names[k] for k in keys}
            rendered = script.render(symbols, alias)
            if rendered is not None:
                results[path] = (*rendered, symbols)
        if not _independent(results, rows):
            continue
        donor = min(results)
        additions[header] = results[donor][1]
        if reindent:
            additions[header] = indent_header(additions[header])
        reserved.add(alias)
        header_sha = sha256(additions[header]).hexdigest()
        for path, (after, _, symbols) in results.items():
            edits[path] = after
            notes[path].append(dict(rule="shared_variant", include=alias,
                                    logical_header=logical, header=header, header_sha256=header_sha,
                                    symbols=symbols, representative=donor, variant=digest,
                                    name_hints={names[k]: labels[k] for k in sorted(labels)}))
    return edits, additions, dict(notes)
