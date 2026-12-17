"""Conservative literal byte code length for repeated, closed helper definitions."""

from collections import defaultdict
from hashlib import sha256
from pathlib import PurePosixPath

from graph_variants import _keys, _insert_after_declarations
from module_headers import _Script
from restore import comments
from variants import _header_name, indent_header
from verify import GLOBALS


def witnesses(paths, rows):
    """Do not let duplicate installations of a ResRef pay for a new include."""
    stems, hashes = set(), set()
    for path in sorted(paths):
        name, digest = PurePosixPath(path).stem.casefold(), rows[path]["sha256"]
        if name not in stems and digest not in hashes:
            stems.add(name)
            hashes.add(digest)
            yield path


def propose(sources, eligible, rows, game, taken, hints):
    """Try one exact isolated definition per candidate, without inventing an owner."""
    support = defaultdict(dict)
    for path in sorted(eligible):
        script = _Script(sources[path], self_calls=True)
        keys, closures = _keys(script, eligible[path])
        for key, name in keys.items():
            f = script.defs[name]
            # Decline thin wrappers and bodies with another anonymous callee.
            if closures[key] != {key} or (f.end - f.body < 20 and (f.end - f.body < 12 or len(eligible[path]) > 1)):
                continue
            support[key][path] = name

    edits, additions, notes = {}, {}, defaultdict(list)
    reserved = {n.lower() for n in taken}
    for key, users in sorted(support.items()):
        independent = list(witnesses(users, rows))
        if len(independent) < 2:
            continue
        alias = _header_name("shared", key, reserved)
        path = GLOBALS[game] + "/" + alias + ".nss"
        directive = f'#include "{alias}"'.encode("ascii")
        replacement = "helper_v" + key[:8]
        staged = {}
        for p, name in users.items():
            script = _Script(edits.get(p, sources[p]), self_calls=True)
            if name not in getattr(script, "defs", {}):
                break
            result = script.render({name: replacement}, alias)
            if not result:
                break
            body, header = result
            after = _insert_after_declarations(body, directive)
            if not after or any(c not in after for c in comments(script.data)):
                break
            staged[p] = after, header
        else:
            donor = independent[0]
            header = indent_header(staged[donor][1])
            # Fixed-width length prefix per file. Charge the header name, body,
            # and every caller's import and replacement references.
            gain = sum(len(edits.get(p, sources[p])) - len(staged[p][0])
                       for p in independent) - len(header) - len(path) - 8
            if gain <= 0:
                continue
            additions[path] = header
            reserved.add(alias)
            for p, name in users.items():
                edits[p] = staged[p][0]
                notes[p].append(dict(rule="shared_variant", strategy="description_length",
                                     include=alias, logical_header="shared", header=path,
                                     header_sha256=sha256(header).hexdigest(),
                                     symbols={name: replacement}, representative=donor, variant=key,
                                     saved_bytes=gain, witnesses=len(independent)))
    return edits, additions, dict(notes)
