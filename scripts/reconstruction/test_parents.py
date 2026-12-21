"""Parent hypotheses need evidence beyond the presence of leaf directives."""

import unittest

if __package__:
    from .parents import recover
else:
    from parents import recover


LIB = {
    "a": b"int FLAG = 3;",
    "b": b"int ID = 15; int VALUE = 5;",
    "outer": (b'#include "a"\n#include "b"\n'
              b'struct Pair { int x; object obj; }; struct Pair state; int OTHER = 2;'),
}

RUN = b'#include "a"\r\nint intGLOB_1 = 15; int intGLOB_2 = 5;\r\n'
FLAT = (RUN + b'int intGLOB_3; object objectGLOB_1; int intGLOB_4 = 2;\r\n'
        b'void main(){ intGLOB_3 = intGLOB_1; objectGLOB_1 = OBJECT_SELF; }')
STRUCT = (b'struct structtype1 { int int1; object object1; };\r\n' + RUN +
          b'struct structtype1 structGLOB_1; int intGLOB_4 = 2;\r\n'
          b'void main(){int int1 = 42; structGLOB_1.int1 = int1; PrintString("intGLOB_1");}')


class ParentTests(unittest.TestCase):
    def test_flat(self):
        changed, evidence = recover(FLAT, LIB)
        self.assertEqual(changed, b'#include "outer"\r\n'
                         b'void main(){ state.x = ID; state.obj = OBJECT_SELF; }')
        self.assertEqual(evidence[0]["children"], ["a"])
        self.assertEqual(recover(changed, LIB), (changed, []))
        self.assertEqual(recover(FLAT, dict(reversed(LIB.items()))), (changed, evidence))

    def test_explicit(self):
        changed, evidence = recover(STRUCT, LIB)
        self.assertNotIn(b"structtype1", changed)
        self.assertIn(b'int int1 = 42; state.x = int1; PrintString("intGLOB_1");', changed)
        self.assertEqual(evidence[0]["symbols"]["structGLOB_1.int1"], "state.x")
        for invalid in (STRUCT.replace(b"object object1", b"int object1"),
                        STRUCT.replace(b".int1", b".misspelled"),
                        STRUCT.replace(b"int int1 = 42", b"struct structtype1 local")):
            self.assertEqual(recover(invalid, LIB), (invalid, []))

    def test_recursive(self):
        more = b'int A=1; int B=2; int C=3; int D=4;'
        lib = LIB | {"root": b'#include "outer"\n' + more}
        raw = FLAT.replace(b"void main", b"int intGLOB_5=1; int intGLOB_6=2; "
                           b"int intGLOB_7=3; int intGLOB_8=4; void main")
        changed, evidence = recover(raw, lib)
        self.assertTrue(changed.startswith(b'#include "root"'))
        self.assertEqual([e["include"] for e in evidence], ["outer", "root"])

    def test_nested_overlapping_matches(self):
        lib = LIB | {"util": b"int X = 1;", "root": b'#include "util"\n#include "outer"\n'
                     b'int A=1; int B=2; int C=3; int D=4;'}
        raw = b'#include "util"\n' + FLAT.replace(b"void main", b"int intGLOB_5=1; int intGLOB_6=2; "
                                                b"int intGLOB_7=3; int intGLOB_8=4; void main")
        changed, evidence = recover(raw, lib)
        self.assertTrue(changed.startswith(b'#include "root"'))
        self.assertEqual([e["include"] for e in evidence], ["outer", "root"])

    def test_unrelated_wrapper(self):
        raw = b'#include "utility"\n' + FLAT
        lib = LIB | {"utility": b"int HELPER = 2;",
                     "module": b'#include "utility"\n#include "outer"'}
        changed, evidence = recover(raw, lib)
        self.assertTrue(changed.startswith(b'#include "utility"\n#include "outer"'))
        self.assertEqual([e["include"] for e in evidence], ["outer"])

    def test_no_guess(self):
        for wrong in (FLAT.replace(b"= 15", b"= 16"), FLAT.replace(b"intGLOB_1;", b"intGLOB_1; int intGLOB_1;"),
                      FLAT.replace(b"void main(){", b"void main(){int ID;")):
            self.assertEqual(recover(wrong, LIB), (wrong, []))
        for lib in (LIB | {"ambiguous": LIB["outer"]},
                    LIB | {"b": b'#include "outer"'},
                    LIB | {"outer": LIB["outer"] + b'void main(){}'}):
            self.assertEqual(recover(FLAT, lib), (FLAT, []))


if __name__ == "__main__":
    unittest.main()
