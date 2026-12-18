import unittest

from compiled import proposal
from variants import indent_header


class CompiledTest(unittest.TestCase):
    def test_evidence_gate(self):
        record = dict(exact_bytecode_match=True, baseline_sha256="a", reconstructed_sha256="a")
        src = b"// caveat\nsub1();"
        out = b"// caveat\nKnown();"
        self.assertTrue(proposal(src, out, record, "a"))
        self.assertFalse(proposal(src, b"Known();", record, "a"))
        self.assertFalse(proposal(src, src, record, "a"))
        with self.assertRaises(ValueError):
            proposal(src, out, record, "b")
        with self.assertRaises(ValueError):
            proposal(src, out, dict(record, exact_bytecode_match=False), "a")

    def test_header_strings_do_not_change_depth(self):
        text = b'void Run() {\nPrintString("}");\nif (x) {\nRun();\n}\n}\n'
        out = indent_header(text)
        self.assertIn(b'\n\tif (x) {\n\t\tRun();\n\t}', out)
        self.assertEqual(indent_header(out), out)
