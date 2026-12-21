"""Adversarial include inference checks on synthetic NSS."""

from unittest import TestCase, main

if __package__:
    from .includes import analyze
else:
    from includes import analyze


LIB = "K1/Data/scripts.bif/my_inc.nss"
TARGET = "K1/Modules/test/m.nss"
HELPER = b"int IsLarge(int x){if(x>9){return TRUE;} return FALSE;}"
SCRIPT = (b"int sub1(int intParam1);\r\n"
          b"int sub1(int intParam1){if((intParam1>9)){return 1;}return 0;}\r\n"
          b"void main(){PrintString(\"sub1\"); sub1(1);} // sub1")
LIB_GLOBALS = b"".join(f"int FLAG_{i} = -{i};\n".encode() for i in range(6))
GLOBALS = b"".join(f"int intGLOB_{i} = (-{i});\n".encode() for i in range(6))


def corpus(script=SCRIPT, library=HELPER):
    return {LIB: library, TARGET: script, "K1/h.nss": b'#include "MY_INC"\nvoid main(){}'}


class IncludeTests(TestCase):
    def test_graph(self):
        sources = corpus(b'// #include "no"\n#include "my_inc"\nvoid main(){}',
                         b'#include "h"\n#include "missing"')
        row = analyze(sources)[0][TARGET]
        self.assertEqual(row["direct"], ["my_inc"])
        self.assertEqual(row["dependencies"], [LIB, "K1/h.nss"])
        self.assertEqual(row["missing"], ["missing"])
        self.assertTrue(row["diagnostics"])

    def test_rename_and_idempotence(self):
        sources = corpus()
        result, edits = analyze(sources)
        self.assertEqual((result, edits), analyze(dict(reversed(sources.items()))))
        self.assertEqual(result[TARGET]["candidates"][0]["symbols"], {"sub1": "IsLarge"})
        changed = edits[TARGET]
        self.assertIn(b'#include "my_inc"\r\n', changed)
        self.assertIn(b'PrintString("sub1"); IsLarge(1);} // sub1', changed)
        self.assertNotIn(b"int sub1", changed)
        self.assertFalse(analyze(sources | edits)[1])

    def test_wrong_game_duplicate_or_executable(self):
        sources = corpus()
        sources["TSL/Vanilla/m.nss"] = SCRIPT
        self.assertNotIn("TSL/Vanilla/m.nss", analyze(sources)[1])
        sources["K1/other/MY_INC.nss"] = HELPER
        result, edits = analyze(sources)
        self.assertEqual(result["K1/h.nss"]["ambiguous"], ["MY_INC"])
        self.assertFalse(edits)
        self.assertFalse(analyze(corpus(library=HELPER + b"void main(){}"))[1])

    def test_conflicting_evidence(self):
        alternate = {"K1/other.nss": HELPER.replace(b"IsLarge", b"IsBig"),
                     "K1/ref.nss": b'#include "other"\nvoid main(){}'}
        self.assertFalse(analyze(corpus() | alternate)[1])
        self.assertFalse(analyze(corpus(SCRIPT.replace(b">9", b">8")))[1])
        self.assertFalse(analyze(corpus(b"int IsLarge;" + SCRIPT))[1])

    def test_global_alignment(self):
        sources = corpus(GLOBALS + b"void main(){intGLOB_1++;}", LIB_GLOBALS)
        changed = analyze(sources)[1][TARGET]
        self.assertIn(b'#include "my_inc"', changed)
        self.assertIn(b"FLAG_1++", changed)
        self.assertFalse(analyze(corpus(sources[TARGET].replace(b"-5", b"-9"), LIB_GLOBALS))[1])
        self.assertFalse(analyze(corpus(GLOBALS.replace(b"GLOB_", b"GLOB_1") +
                                        sources[TARGET], LIB_GLOBALS))[1])

    def test_shadowing(self):
        script = GLOBALS + b"void main(){int intGLOB_1 = 6; PrintInteger(intGLOB_1);}"
        self.assertFalse(analyze(corpus(script, LIB_GLOBALS))[1])

    def test_defaults_and_local_collisions(self):
        lib = b"int Real(int a = 2){return a + 3 + 1;}"
        target = b"int sub1(int x = 1){return x + 3 + 1;} void main(){PrintInteger(sub1());}"
        self.assertFalse(analyze(corpus(target, lib))[1])
        target = b"int sub1(int x){return x + 3 + 1;} void main(){int sub1=10;PrintInteger(sub1);}"
        self.assertFalse(analyze(corpus(target, lib))[1])

    def test_shared_is_not_provenance(self):
        script = SCRIPT.replace(b"return 1;", b"PrintString(\"high\"); return 1;")
        sources = {"K1/module/a.nss": script, "K1/b.nss": script, "TSL/Vanilla/c.nss": script}
        result, edits = analyze(sources)
        self.assertFalse(edits)
        self.assertEqual(result["K1/b.nss"]["shared_helpers"], 1)
        self.assertEqual(result["TSL/Vanilla/c.nss"]["shared_helpers"], 0)


if __name__ == "__main__":
    main()
