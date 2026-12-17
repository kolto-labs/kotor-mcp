"""Synthetic cases. Run with python3 -B crates/kq-cli/tests/test_nss_recovery.py."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src" / "cmd"))
from recover_nss import repair_treasure, scope_case_vectors, replace


class RecoveryTests(unittest.TestCase):
    def test_treasure_assignment_precedes_comparison(self):
        source = (
            '// Byte code does not match\n\nif ((i = FindSubString(s, "[") >= 0)) {}'
        )
        fixed = repair_treasure(source)
        self.assertEqual(fixed, 'if (((i = FindSubString(s, "[")) >= 0)) {}')
        self.assertIsNone(repair_treasure(fixed))
        self.assertIsNone(repair_treasure(source.split("\n", 2)[-1]))

    def test_vector_lifetime_stops_before_break(self):
        source = """// Byte code does not match

void main() {
\tswitch (1) {
\t\tcase 4:
\t\t\tvector struct2 = GetPositionFromLocation(GetLocation(OBJECT_SELF));
\t\t\tSetFacingPoint(struct2);
\t\t\tbreak;
\t}
}
"""
        fixed = scope_case_vectors(source)
        self.assertIn("SetFacingPoint(vFacingPoint);\n\t\t\t}\n\t\t\tbreak;", fixed)
        self.assertIsNone(scope_case_vectors(fixed))
        self.assertIsNone(scope_case_vectors(source + source))

    def test_rename_ignores_strings_and_comments(self):
        self.assertEqual(
            replace('int1 = F("int1"); // int1', {"int1": "nUser"}),
            'nUser = F("int1"); // int1',
        )


if __name__ == "__main__":
    unittest.main()
