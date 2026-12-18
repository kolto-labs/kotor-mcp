"""Content-indexed source facts and reverse include dependencies for frozen runs.

Only query the index from a compatible, complete usage scan. Cache immutable
syntax facts by hash. Re-resolve paths on every refresh to catch new shadows.
"""

import json
import sqlite3
from contextlib import closing
from hashlib import sha256

import helpers
import shared

_SCHEMA = """
CREATE TABLE IF NOT EXISTS sources(
  path TEXT PRIMARY KEY, digest TEXT NOT NULL, origin TEXT NOT NULL, ncs TEXT, evidence TEXT
);
CREATE INDEX IF NOT EXISTS source_hash ON sources(digest);
CREATE INDEX IF NOT EXISTS artifact ON sources(ncs);
CREATE TABLE IF NOT EXISTS facts(digest TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS functions(
  digest TEXT, ordinal INTEGER, name TEXT, body TEXT, graph TEXT, calls TEXT,
  PRIMARY KEY(digest,ordinal)
);
CREATE INDEX IF NOT EXISTS by_graph ON functions(graph);
CREATE INDEX IF NOT EXISTS by_body ON functions(body);
CREATE TABLE IF NOT EXISTS dependencies(
  script TEXT, ordinal INTEGER, header TEXT, direct INTEGER, PRIMARY KEY(script,ordinal)
);
CREATE INDEX IF NOT EXISTS consumers ON dependencies(header,script);
CREATE TABLE IF NOT EXISTS paths(id INTEGER PRIMARY KEY, path TEXT UNIQUE);
CREATE TABLE IF NOT EXISTS masks(header TEXT PRIMARY KEY, consumers BLOB);
CREATE TABLE IF NOT EXISTS context(id INTEGER PRIMARY KEY, configuration TEXT);
"""


def facts(source):
    w, funcs, _ = helpers._header(source)
    graph = shared.fingerprint(w, funcs)
    for i, f in enumerate(funcs):
        calls = [w[j] for j in range(f.body+1, f.end-1) if w[j+1] == "(" and w[j].isidentifier()]
        yield i, f.name, shared.digest(shared.shape(w, f)), graph.get(f.name), json.dumps(calls)


def impact(db, changed):
    """Union transitive consumer bitsets for any number of changed dependencies."""
    bits = 0
    for name in changed:
        row = db.execute("SELECT consumers FROM masks WHERE header=?", (name,)).fetchone()
        if row:
            bits |= int.from_bytes(row[0], "little")
    return {p for i, p in db.execute("SELECT id,path FROM paths") if bits & (1 << i)}


def refresh(path, files, origins, dependencies, edits, context):
    """Replace the active manifest atomically. Return invalidated consumer paths."""
    with closing(sqlite3.connect(path)) as db, db:
        if db.execute("PRAGMA user_version").fetchone()[0] not in (0, 1):
            raise ValueError("Incompatible source index")
        db.executescript(_SCHEMA)
        db.execute("BEGIN IMMEDIATE")
        config = json.dumps(context, sort_keys=True)
        current = db.execute("SELECT configuration FROM context WHERE id=1").fetchone()
        old = {p: (digest, origin, ncs, evidence)
               for p, digest, origin, ncs, evidence in db.execute("SELECT * FROM sources")}
        docs = {}
        for p in sorted(files):
            record = edits.get(p, {})
            docs[p] = (sha256(files[p]).hexdigest(), origins[p], record.get("local_ncs"),
                       json.dumps(record.get("rules", []), sort_keys=True))
        changed = {p for p in old.keys() | docs.keys() if old.get(p) != docs.get(p)}
        previous = {}
        for p, h, direct in db.execute("SELECT script,header,direct FROM dependencies ORDER BY script,ordinal"):
            previous.setdefault(p, []).append((h, direct))
        edges = {p: values for p, values in dependencies.items() if values}
        rebound = {p for p in previous.keys() | edges.keys() if previous.get(p) != edges.get(p)}
        if not changed and not rebound and current == (config,):
            return []
        affected = changed | rebound | impact(db, changed)
        if current != (config,):
            affected.update(dependencies)
        for p in sorted(changed):
            db.execute("DELETE FROM sources WHERE path=?", (p,))
            if p in docs:
                digest = docs[p][0]
                db.execute("INSERT INTO sources VALUES (?,?,?,?,?)", (p, *docs[p]))
                if db.execute("INSERT OR IGNORE INTO facts VALUES (?)", (digest,)).rowcount:
                    db.executemany("INSERT INTO functions VALUES (?,?,?,?,?,?)",
                                   ((digest, *f) for f in facts(files[p])))
        db.execute("DELETE FROM dependencies")
        db.execute("DELETE FROM paths")
        db.execute("DELETE FROM masks")
        masks = {}
        for i, p in enumerate(sorted(dependencies)):
            db.execute("INSERT INTO paths VALUES (?,?)", (i, p))
            for j, (header, direct) in enumerate(dependencies[p]):
                db.execute("INSERT INTO dependencies VALUES (?,?,?,?)", (p, j, header, direct))
                masks[header] = masks.get(header, 0) | (1 << i)
        width = (len(dependencies)+7)//8
        db.executemany("INSERT INTO masks VALUES (?,?)",
                       ((h, mask.to_bytes(width, "little")) for h, mask in sorted(masks.items())))
        db.execute("INSERT OR REPLACE INTO context VALUES (1,?)", (config,))
        db.execute("PRAGMA user_version=1")
        return sorted((affected | impact(db, changed)) & dependencies.keys())
