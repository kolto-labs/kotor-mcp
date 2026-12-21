import unittest
from progress import summarize


class ProgressTests(unittest.TestCase):
    def test_no_local_proof_from_compile_success(self):
        source = dict(includes=[], entrypoints=["main"], placeholders={"local": 2}, flags=[])
        row = dict(path="K1/s.nss", scope="K1", sha256="s", structure=source, original={},
                   source_identity="unestablished", baseline=dict(sha256="digest", status="uncompared"))
        bad = dict(row, path="K1/e.nss", baseline=dict(status="compile_error"))
        other = dict(row, scope="TSL/TSLRCM")
        first, second, summary = summarize([row, bad, other], {}, None)
        self.assertEqual(first["status"], "unchanged")
        self.assertIsNone(first["rebuilt_ncs_sha256"])
        self.assertIn("resolve_baseline_build", second["remaining"])
        self.assertEqual(summary["K1"]["after_placeholder_tokens"], 4)
        self.assertEqual(summary["K1"]["paths"], 2)
