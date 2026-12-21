"""Negative controls for source recovery and the final write boundary."""

import gzip
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from apply_recovery import manifest
from artifacts import sha
from batch import encode
import blocks
import residual
from restore import cleanup, comments, donors, priors
import wrappers


class RestoreTests(unittest.TestCase):
    def test_structured_leaf(self):
        header = b"".join(f"int X{i}={i*i};".encode() for i in range(14))
        original = b"struct S{int x;};" + header.replace(b"X", b"intGLOB_") + b"void main(){F(intGLOB_2);}"
        edited, evidence = blocks.recover(original, {"test": header})
        self.assertIn(b'#include "test"', edited)
        self.assertIn(b"F(X2)", edited)
        self.assertGreater(evidence[0]["order_bits"], 32)
        self.assertEqual(blocks.recover(original, {"test": header, "other": header}), (original, []))

    def test_deduplicate_priors_and_require_unique_peer(self):
        row = dict(scope="K1", path="K1/Data/scripts.bif/x.nss", sha256="a",
                   structure=dict(entrypoints=["main"], includes=["a"], placeholders={}),
                   baseline=dict(sha256="b"),
                   include_analysis=dict(direct=["a"], dependencies=["a.nss", "c.nss"]))
        self.assertEqual(priors([row, row])["c"], dict(direct=0, total=1, score=0.333333))
        self.assertTrue(donors([row]))
        self.assertFalse(donors([row, dict(row, path="K1/Data/scripts.bif/X.nss")]))

    def test_release_drift(self):
        values = b"".join(f"int FLAG_{i}={i};".encode() for i in range(8)) + b'string TAG="anchor";'
        headers = {"nwscript": b"", "parent": b'#include "child"\n' + values}
        raw = headers["parent"].replace(b"FLAG_", b"intGLOB_").replace(b"TAG", b"stringGLOB_1")
        raw = raw.replace(b"=5;", b"=50;") + b"void main(){F(intGLOB_5);}"
        self.assertEqual(residual.recover(raw, headers, {}, 2), (raw, []))
        fixed, ev = residual.recover(raw, headers, {}, 12)
        self.assertEqual(ev[0]["differing_slots"], [5])
        self.assertIn(b"FLAG_5=50;", fixed)
        self.assertIn(b"F(FLAG_5)", fixed)
        self.assertNotIn(b'#include "parent"', fixed)

    def test_storage_requires_unique_supported_wrapper(self):
        lib = {"nwscript": b"", "a": b"int A=0;", "outer": b'#include "a"\n#include "inner"',
               "inner": b"".join(f"int X{i}={i*i};".encode() for i in range(10))}
        raw = b'#include "a"\n' + lib["inner"].replace(b"X", b"intGLOB_") + b"void main(){}"
        stats = {"inner": {"direct": 0}, "outer": {"direct": 12, "score": .92}}
        fixed, _ = residual.recover(raw, lib, stats, 1)
        self.assertIn(b'#include "outer"', fixed)
        lib["duplicate"] = lib["outer"]
        stats["duplicate"] = stats["outer"]
        self.assertEqual(residual.recover(raw, lib, stats, 1), (raw, []))

    def test_wrapper_needs_own_helper(self):
        lib = {"leaf": b"int X=5;", "outer": b'#include "leaf"\nvoid F(int x){Test(x+2);}'}
        raw = b'#include "leaf"\nvoid sub1(int i){Test(i+2);} void main(){sub1(1);}'
        fixed, _ = wrappers.recover(raw, lib)
        self.assertIn(b'#include "outer"', fixed)
        self.assertIn(b"F(1)", fixed)
        self.assertEqual(wrappers.recover(raw, lib | {"duplicate":lib["outer"]}), (raw, []))

    def test_comments_and_cleanup(self):
        raw = b'// caveat\r\n// Globals\r\n  \r\n#include "leaf"\r\n\r\n\r\nvoid main(){F("//");}\r\n'
        fixed = cleanup(raw)
        self.assertEqual(comments(fixed), [b"// caveat"])
        self.assertEqual(cleanup(fixed), fixed)

    def test_write_preflight(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            key = "K1/a.nss"
            path = root/"src"/key
            edit = root/"accepted"/key
            for file in (path, edit):
                file.parent.mkdir(parents=True)
            path.write_bytes(b"a")
            edit.write_bytes(b"b")
            row = dict(path=key, sha256=sha(b"a"), baseline=dict(sha256="c"),
                       structure=dict(entrypoints=["main"]), include_analysis=dict(dependencies=[]))
            (root/"inventory.jsonl.gz").write_bytes(gzip.compress(encode(row)))
            item = dict(path=key, before=sha(b"a"), after=sha(b"b"), local_ncs="c",
                        rules=[dict(rule="leaf")], pair=dict(status="exact", first_difference=None,
                                                             before_bytes=42, after_bytes=42))
            (root/"decisions.jsonl").write_bytes(encode(item))
            pending, ledger = manifest(root/"src", root, root)
            self.assertEqual(pending, [(path, b"b")])
            path.write_bytes(b"b")
            self.assertEqual(manifest(root/"src", root, root), ([], ledger))
            path.write_bytes(b"edit")
            with self.assertRaises(ValueError):
                manifest(root/"src", root, root)
