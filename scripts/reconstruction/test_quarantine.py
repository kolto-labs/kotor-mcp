"""Negative controls for isolated TSL counterfactuals."""
import io
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

from quarantine import diagnosed, replace, run, select, site


class DiagnosticTests(unittest.TestCase):
    source = (b'void sub5(int n) { PrintInteger(n); }\r\n'
              b'void main(){ PrintString("sub5(OBJECT_INVALID)");\r\n'
              b'  DelayCommand(1.0, sub5(OBJECT_INVALID));\r\n'
              b'  // sub5(OBJECT_INVALID)\r\n'
              b'  PrintObject(OBJECT_INVALID); }')
    message = 'file.nss(3): Error: Type mismatch in argument "n" of call to "sub5"'

    def test_single_argument_probe(self):
        name, offset = diagnosed(self.source, self.message)
        self.assertEqual(site(self.source, name), offset)
        self.assertEqual(replace(self.source, offset, "1"), self.source.replace(
            b"sub5(OBJECT_INVALID));", b"sub5(1));"))
        self.assertEqual(replace(self.source, offset, "OBJECT_INVALID"), self.source)

    def test_ambiguous_and_stale(self):
        for data in (self.source.replace(b"int n", b"object n"),
                     self.source.replace(b"int n", b"int m"),
                     self.source.replace(b"int n", b"int n, int b"),
                     self.source.replace(b"1.0, ", b"sub5(OBJECT_INVALID), "),
                     self.source.replace(b"OBJECT_INVALID", b"OBJECT_SELF")):
            with self.subTest(data=data), self.assertRaises(ValueError):
                diagnosed(data, self.message)
        with self.assertRaises(ValueError):
            diagnosed(self.source, self.message.replace("(3)", "(2)"))
        with self.assertRaises(ValueError):
            replace(self.source, 0, "1")

    def test_ledger_filters_and_containment(self):
        header = "game\tpath\tfunction\tfingerprint\tstatus\n"
        row = "TSL/Vanilla\tTSL/Vanilla/a.nss\tsub5\thash\tbaseline_error\n"
        rows = header + row + row.replace("a.nss", "b.nss").replace("baseline_error", "other")
        self.assertEqual(select(io.StringIO(rows)), {"TSL/Vanilla/a.nss": {"sub5": "hash"}})
        with self.assertRaises(ValueError):
            select(io.StringIO(header + row.replace("a.nss", "../../b.nss")))

    def test_kept_outside_accepted_tree(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            args = SimpleNamespace(corpus=root / "input", report=root / "report",
                                   recovery=root / "recovery")
            for dest in (args.corpus, args.report, args.recovery / "accepted"):
                args.out = dest
                with self.assertRaisesRegex(ValueError, "outside"):
                    run(args)
                self.assertFalse(dest.exists())


if __name__ == "__main__":
    unittest.main()
