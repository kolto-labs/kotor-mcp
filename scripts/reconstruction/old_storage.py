"""Factor repeated, independently attested versions of named header storage.

Preserve the consumer's declarations and initializers. Importing the named
library itself could change the values or allocate a second set of globals.
Every proposal requires a separate full compiler comparison for every caller.
"""

from collections import defaultdict

from artifacts import sha
from description_length import witnesses
import helpers
from module_headers import _Script
import parents
from restore import cleanup, comments
import shared
from variants import _header_name
from verify import GLOBALS


def _prefix(script, rule, template):
    """Accept the complete ordered import and storage block, with known changes only."""
    direct = [s for s in template if s.kind == "#"]
    fields = [s for s in template if s.kind != "#"]
    if (not direct or not fields or set(rule["symbols"].values()) != {s.name for s in fields}
            or len(rule["symbols"]) != len(fields)):
        return
    i = 0
    for slot in template:
        if slot.kind == "#":
            i += 3
        else:
            try:
                i = script.words.index(";", i) + 1
            except ValueError:
                return
    if i >= len(script.ts):
        return
    start, end = script.ts[0].start, script.ts[i-1].end
    block = script.data[start:end]
    if comments(block):
        return
    observed = parents._template(block)
    if [(s.kind, s.name) for s in observed] != [(s.kind, s.name) for s in template]:
        return
    differences = []
    for j, (a, b) in enumerate(zip((s for s in observed if s.kind != "#"), fields)):
        if a.value == b.value:
            continue
        if (a.kind != "int" or len(a.value) != 1 or len(b.value) != 1
                or not a.value[0].isdigit() or not b.value[0].isdigit()):
            return
        differences.append(j)
    if differences and differences == rule["differing_slots"]:
        return start, end, block


def _helpers(scripts, eligible, rows, index, owner):
    """Select only independently repeated leaf bodies corroborated by the owner."""
    support = defaultdict(dict)
    candidates = {}
    for p, script in scripts.items():
        for key, name in script.by_key.items():
            if name not in eligible.get(p, ()) or script.dependencies[key]:
                continue
            sig = helpers._signature(tuple(script.words), script.defs[name],
                                     index.constants, index.defaults)
            choices = index.bodies.get(sig, ())
            labels = sorted({label for stem, label in choices if stem == owner})
            if labels:
                support[key][p] = name
                candidates[key] = labels
    symbols, evidence, bodies = defaultdict(dict), {}, []
    for key, users in sorted(support.items()):
        peers = list(witnesses(users, rows))
        if len(peers) < 2:
            continue
        labels = candidates[key]
        name = labels[0] if len(labels) == 1 else "helper_v" + key[:8]
        if name in evidence or any(name in script.words for script in scripts.values()):
            continue
        donor = peers[0]
        rendered = scripts[donor].render({users[donor]: name}, "unused")
        if not rendered:
            continue
        for p, old in users.items():
            symbols[p][old] = name
        evidence[name] = dict(candidates=labels, representative=donor, witnesses=len(peers))
        bodies.append(rendered[1])
    return symbols, evidence, bodies


def propose(sources, eligible, rows, game, taken, hints, *, records, index):
    """Group exact byte prefixes from prior verified variant_names observations."""
    groups = defaultdict(dict)
    for p in sorted(records.keys() & sources.keys()):
        record = records[p]
        if not p.startswith(game + "/") or record.get("pair", {}).get("status") != "exact":
            continue
        rules = record["rules"]
        if any(r.get("strategy") == "variant_storage" for r in rules):
            continue
        variants = [r for r in rules if r["rule"] == "variant_names"]
        if len(variants) != 1:
            continue
        rule = variants[0]
        owner = rule["header"]
        script = _Script(sources[p])
        template = parents._template(index.headers.get(owner, b""))
        prefix = _prefix(script, rule, template)
        if prefix:
            start, end, block = prefix
            groups[owner, block][p] = (script, start, end)
    reserved = set(taken)
    edits, additions, notes = {}, {}, {}
    for (owner, block), group in sorted(groups.items()):
        peers = list(witnesses(group, rows))
        if len(peers) < 2:
            continue
        scripts = {p: entry[0] for p, entry in group.items()}
        symbols, evidence, bodies = _helpers(scripts, eligible, rows, index, owner)
        body = b"\r\n".join(line.lstrip() for line in block.splitlines()) + b"\r\n"
        body += b"".join(b"\r\n" + code for code in bodies)
        digest = sha(body)
        alias = _header_name(owner, digest, reserved)
        path = GLOBALS[game] + "/" + alias + ".nss"
        staged = {}
        for p, (script, start, end) in group.items():
            data = script.data[:start] + f'#include "{alias}"'.encode() + script.data[end:]
            if symbols[p]:
                data = shared.substitute(data, symbols[p])
            if not data or any(c not in cleanup(data) for c in comments(script.data)):
                break
            staged[p] = cleanup(data)
        else:
            reserved.add(alias)
            additions[path] = body
            edits.update(staged)
            for p in staged:
                notes[p] = [dict(rule="shared_storage", strategy="variant_storage", include=alias,
                                 logical_header=owner, header=path, header_sha256=digest,
                                 symbols=symbols[p], helpers=evidence, representative=peers[0],
                                 witnesses=len(peers), prefix_sha256=sha(block))]
    return edits, additions, notes


def reuse(sources, eligible, rows, game, records, headers):
    """Reuse a verified variant after a different import supplies its dependencies.

    Match the complete ordered storage signature and at least one entire helper
    body. Only a unique generated symbol may replace a call. The historical
    aliases remain unresolved.
    """
    known = {r["include"] for p, d in records.items() if p.startswith(game+"/")
             for r in d["rules"] if r.get("strategy") == "variant_storage"}
    catalog = defaultdict(list)
    for stem in sorted(known):
        template = parents._template(headers[stem])
        dependencies = {s.name for s in template if s.kind == "#"}
        fields = [s for s in template if s.kind != "#"]
        if not fields or not dependencies:
            continue
        words, funcs, _ = helpers._header(headers[stem])
        by_body = defaultdict(list)
        for f in funcs:
            by_body[tuple(words[f.start:f.start+1]+words[f.start+2:f.end])].append(f.name)
        key = tuple((s.kind, s.value) for s in fields)
        catalog[key].append((stem, fields, dependencies, by_body))
    edits, notes = {}, {}
    for p in sorted(eligible):
        data = sources[p]
        if b"GLOB_" not in data:
            continue
        script = _Script(data)
        if not hasattr(script, "defs"):
            continue
        fields = [s for s in parents._slots(script.ts, False) if s.kind != "#"]
        if not fields or any("." in s.name for s in fields):
            continue
        choices = catalog[tuple((s.kind, s.value) for s in fields)]
        if len(choices) != 1:
            continue
        stem, named, required, library = choices[0]
        if not required <= dict(helpers._closure(script.words, headers)).keys():
            continue
        symbols = {}
        for name in sorted(eligible[p] & script.defs.keys()):
            f = script.defs[name]
            hit = library.get(tuple(script.words[f.start:f.start+1]+script.words[f.start+2:f.end]), ())
            if len(hit) == 1:
                symbols[name] = hit[0]
        if not symbols:
            continue
        mapping = {a.name: b.name for a, b in zip(fields, named)}
        after = parents._apply(data, script.ts, {}, stem, fields, mapping)
        if after:
            after = shared.substitute(after, symbols)
        if after and all(c in cleanup(after) for c in comments(data)):
            edits[p] = cleanup(after)
            notes[p] = [dict(rule="header_graph", method="variant_layout", symbols=symbols,
                             include=stem, storage=mapping, dependency_sha256=sha(headers[stem]))]
    return edits, notes
