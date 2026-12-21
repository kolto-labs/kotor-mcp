"""Tests for batch coverage, deterministic output and evidence boundaries."""

import gzip
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from artifacts import matches
from audit import audit
from structure import repair
from verify import stage


class BatchTests(unittest.TestCase):
    def test_malformed_identifiers(self):
        table = b"event CreateEvent(int a);"
        script = b'void main(){unknown unknown1 = CreateEvent(1011); object o@@@ = GetObjectByTag("@@@"); F(o@@@);}'
        fixed, edits = repair(script, table)
        self.assertEqual(fixed, b'void main(){event unknown1 = CreateEvent(1011); object o = GetObjectByTag("@@@"); F(o);}')
        self.assertEqual(len(edits), 3)
        self.assertEqual(repair(fixed, table), (fixed, []))
        ambiguous, _ = repair(script, table + b"int CreateEvent();")
        self.assertIn(b"unknown unknown1", ambiguous)
        mixed, _ = repair(script.replace(b"F(o@@@)", b"F(o)"), table)
        self.assertIn(b"o@@@", mixed)

    def test_module_boundaries(self):
        row = {"file": "modules/end_m01aa_s.rim", "module": "end_m01aa",
               "resref": "demo", "source": "module-rim"}
        self.assertTrue(matches("K1/Modules/M01AA_intro_end_m01aa/demo.nss", row))
        self.assertFalse(matches("K1/Modules/M01AA_intro_end_m01aa/demo.nss", dict(row, module="m01aa")))
        self.assertTrue(matches("K1/Modules/STUNT_03a_test/demo.nss", dict(row, module="stunt_03a")))
        self.assertTrue(matches("TSL/Vanilla/Modules/001EBO_test/demo.nss", dict(row, module="001ebo")))
        self.assertFalse(matches("TSL/TSLRCM/Modules/001EBO_test/demo.nss", dict(row, module="001ebo")))

    def test_case_conflict(self):
        with TemporaryDirectory() as tmp, self.assertRaises(ValueError):
            stage(Path(tmp), {"A/x.nss": b"", "a/y.nss": b""})

    def test_repeat_and_stale_candidates(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            corpus = root / "input"
            stage(corpus, {
                "K1/Data/scripts.bif/helpers.nss": b"int GetFoo(int x){if(x>9){return TRUE;} return FALSE;}",
                "K1/Data/scripts.bif/use.nss": b'#include "helpers"\nvoid main(){}',
                "K1/Modules/a/script.nss": b"int sub1(int intParam1){if(intParam1>9){return 1;}return 0;} void main(){sub1(1);}",
                "TSL/TSLRCM/Override/script.nss": b"void main(){}",
            })
            output = root / "run"
            candidates = root / "edits"
            cmd = [sys.executable, Path(__file__).with_name("batch.py"), corpus, output,
                   "--revision", "test", "--candidates", candidates]
            subprocess.check_output(cmd + ["--jobs", "1"])
            report = output / "inventory.jsonl.gz"
            before = report.read_bytes()
            subprocess.check_output(cmd + ["--jobs", "4"])
            self.assertEqual(before, report.read_bytes())
            rows = list(map(json.loads, gzip.decompress(before).splitlines()))
            self.assertEqual(len(rows), 4)
            self.assertEqual(rows[-1]["original"]["status"], "mod")
            self.assertEqual(len(list(candidates.rglob("*.nss"))), 1)
            audit(corpus, output, candidates, {})
            (candidates / "stale.nss").write_bytes(b"")
            with self.assertRaises(ValueError):
                audit(corpus, output, candidates, {})
            self.assertNotEqual(subprocess.run(cmd, capture_output=True).returncode, 0)


if __name__ == "__main__":
    unittest.main()
