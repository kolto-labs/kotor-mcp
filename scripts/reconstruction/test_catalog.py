from pathlib import Path
import sqlite3
import tempfile
import unittest
import catalog
import description_length
from graph_variants import propose


class CatalogTests(unittest.TestCase):
    def test_incremental_and_rebinding(self):
        with tempfile.TemporaryDirectory() as t:
            path = Path(t)/"catalog.db"
            files = {"a": b"void main(){}", "b": b"void main(){}", "global": b"int x;"}
            deps = {"a": [("global", 0)], "b": []}

            def update(game=1):
                return catalog.refresh(path, files, dict.fromkeys(files, "checkout"), deps, {}, game)

            self.assertEqual(update(), ["a", "b"])
            self.assertEqual(update(), [])
            files["global"] = b"int y;"
            self.assertEqual(update(), ["a"])
            files["local"] = b"int y;"
            deps["a"] = [("local", 1)]
            self.assertEqual(update(), ["a"])
            self.assertEqual(update(2), ["a", "b"])
            db = sqlite3.connect(path)
            self.addCleanup(db.close)
            self.assertEqual(catalog.impact(db, ["global"]), set())
            self.assertEqual(catalog.impact(db, ["local"]), {"a"})
            self.assertEqual(db.execute("SELECT count(*) FROM functions").fetchone()[0], 1)

    def test_two_module_references_are_local_evidence_only(self):
        src = b'void sub1(){CreateObject(1,"my_actor",GetLocation(GetWaypointByTag("my_target")),0);}'
        data = {"K1/Modules/m/a.nss": src+b"void main(){sub1();}",
                "K1/Modules/m/b.nss": src+b"void main(){sub1();sub1();}"}

        def extract(inputs):
            return propose(inputs, {p: {"sub1"} for p in inputs},
                           {p: dict(sha256=p) for p in inputs}, "K1", set(), {})[0]
        self.assertEqual(len(extract(data)), 2)
        self.assertFalse(extract({p.replace("/m/b", "/n/b"): d for p, d in data.items()}))
        self.assertFalse(extract({p: d.replace(b"my_actor", b"my_target") for p, d in data.items()}))

    def test_cost_and_witness_gate(self):
        src = b'void sub1(){PrintString("a somewhat longer distinctive shared implementation");PrintString("more");PrintString("end");PrintInteger(12345);}'
        data = {f"K1/{n}.nss": src+b"void main(){sub1();}" for n in "abcd"}
        rows = {p: dict(sha256=p) for p in data}

        def infer():
            return description_length.propose(data, {p: {"sub1"} for p in data},
                                              rows, "K1", set(), {})
        edits, headers, notes = infer()
        self.assertEqual(len(edits), 4)
        self.assertEqual(len(headers), 1)
        self.assertTrue(all(v[0]["saved_bytes"] > 0 for v in notes.values()))
        for row in rows.values():
            row["sha256"] = "duplicate"
        self.assertFalse(infer()[0])
