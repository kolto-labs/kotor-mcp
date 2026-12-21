import tempfile
import unittest
from pathlib import Path

from provisional import declarations, generate, table, write_snapshot


class ProvisionalTests(unittest.TestCase):
    def test_metadata_order_and_defaults(self):
        metadata = declarations(b"""
raise RuntimeError("never import the package")
C = [ScriptConstant(DataType.INT, "C", -5)]
F = [
    ScriptFunction(DataType.INT, "Z", [ScriptParam(DataType.INT, "n", None)], "", ""),
    ScriptFunction(DataType.VOID, "A", [
        ScriptParam(DataType.STRING, "s", ""),
        ScriptParam(DataType.OBJECT, "o", OBJECT_INVALID),
        ScriptParam(DataType.VECTOR, "v", Vector3(0.0, 0.0, 0.0))
    ], "", "")
]
""")
        result = table(metadata["C"], metadata["F"])
        self.assertEqual(result.splitlines()[-3:], [
            b"int C = -5;",
            b"int Z(int n);",
            b'void A(string s = "", object o = OBJECT_INVALID, vector v = [0.0, 0.0, 0.0]);'
        ])

    def test_dedicated_inputs_and_archival_pin(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root) / "out"
            key = Path("K1/includes/a.nss")
            write_snapshot(out, {key: b"one"})
            write_snapshot(out, {key: b"one"})
            with self.assertRaises(ValueError):
                write_snapshot(out, {key: b"changed"})
            self.assertEqual((out / key).read_bytes(), b"one")
            with self.assertRaises(ValueError):
                generate(out / key, out)
            (out / "extra.nss").write_bytes(b"ambient")
            with self.assertRaises(ValueError):
                write_snapshot(out, {key: b"one"})
