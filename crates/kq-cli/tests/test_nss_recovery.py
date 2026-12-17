"""Synthetic cases. Run with python3 -B crates/kq-cli/tests/test_nss_recovery.py."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src" / "cmd"))
from recover_nss import (
    repair_treasure,
    scope_case_vectors,
    replace,
    generic_positions,
    ordered_globals,
    mixed_combat,
    match_call_graph,
    Library,
)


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

    def test_recursive_graph_rejects_inconsistent_bindings(self):
        original = {"sub1": "sub2(); sub2();", "sub2": "sub1();"}
        target = {"Round": "Heal(); Heal();", "Heal": "Round();"}
        self.assertEqual(
            match_call_graph(original, target, "sub1", "Round"),
            {"sub1": "Round", "sub2": "Heal"},
        )
        target["Round"] = "Heal(); Round();"
        self.assertIsNone(match_call_graph(original, target, "sub1", "Round"))
        self.assertIsNone(match_call_graph(target, original, "Round", "sub1"))

    def test_generic_and_utility_order(self):
        for first in (0, 1):
            ref = (
                bytes(21)
                + bytes.fromhex("02 03 04 03 00 00 00")
                + bytes([first])
                + bytes(2992)
                + bytes.fromhex("2a 00")
            )
            [fixed] = ordered_globals("void main() {}", ref)
            expected = "generic" if first else "utility"
            self.assertTrue(fixed.startswith('#include "k_inc_' + expected + '"'))
            self.assertEqual(list(ordered_globals(fixed, ref)), [])
            self.assertEqual(list(ordered_globals("void main() {}", ref[:-1])), [])

    def test_generic_follows_initialized_object(self):
        source = 'object oBoss = GetObjectByTag("Boss", 0);\nvoid main() { GN_SetSpawnInCondition(1); }'
        [fixed] = generic_positions(source)
        self.assertIn(';\n\n#include "k_inc_generic"\nvoid main()', fixed)
        self.assertEqual(list(generic_positions(fixed)), [])
        self.assertEqual(
            list(generic_positions(source.replace("GN_SetSpawnInCondition", "Other"))),
            [],
        )

    def test_mixed_helpers_keep_local_wrapper(self):
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "k_inc_fakecombat.nss").write_text(
                "void Fake(object o) { ActionAttack(o); }"
            )
            (root / "k_inc_utility.nss").write_text(
                "void Util(object o) { ClearAllActions(); }"
            )
            library = Library(root)
            source = """// Could not recompile
void sub3(object o) { ActionAttack(o); }
void sub2(object o) { ClearAllActions(); }
void sub1(object o) { sub3(o); sub2(o); }
void main() { sub1(OBJECT_SELF); }"""
            fixed = mixed_combat(source, library)
            self.assertIn("void sub1(object o) { Fake(o); Util(o); }", fixed)
            self.assertNotIn("void sub3", fixed)
            self.assertIsNone(mixed_combat(fixed, library))
            self.assertIsNone(
                mixed_combat(source.replace("sub3(o)", "sub9(o)"), library)
            )

    def test_rename_ignores_strings_and_comments(self):
        self.assertEqual(
            replace('int1 = F("int1"); // int1', {"int1": "nUser"}),
            'nUser = F("int1"); // int1',
        )


if __name__ == "__main__":
    unittest.main()
