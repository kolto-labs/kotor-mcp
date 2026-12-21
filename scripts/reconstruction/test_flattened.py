"""Header reconstruction with conflicting or incomplete parent evidence."""

import unittest

from flattened import recover


def fields(prefix, values):
    return b"".join(f"int {prefix}{n} = {value};\n".encode()
                    for n, value in enumerate(values))


LEAF = fields("FLAG", [7, 19, 5, 3])
PARENT = (b'int NEW_FIELD = 99;\n#include "leaf"\nobject ACTOR;\n'
          + fields("ID", range(100, 128)))
HEADERS = {"leaf": LEAF, "parent": PARENT}
DATA = (fields("intGLOB_", [7, 19, 5, 3]) + b"object objectGLOB_1;\n"
        + fields("intGLOB_2", range(100, 128))
        + b'void main(){PrintInteger(intGLOB_0); PrintString("intGLOB_0");}')


class FlattenedTest(unittest.TestCase):
    def test_intact_child_only(self):
        headers = HEADERS | {"other": PARENT.replace(b"99", b"88")}
        out, edits = recover(DATA, headers)
        self.assertEqual([h["include"] for h in edits], ["leaf"])
        self.assertEqual(edits[0]["context_slots"], {"other": 33, "parent": 33})
        self.assertEqual(edits[0]["direct_parent"], "unresolved")
        self.assertIn(b'#include "leaf"\nobject objectGLOB_1;', out)
        self.assertIn(b'PrintInteger(FLAG0); PrintString("intGLOB_0");', out)
        self.assertEqual(recover(out, headers), (out, []))
        self.assertEqual(recover(DATA, dict(reversed(headers.items()))), (out, edits))

    def test_no_guess(self):
        for wrong in (DATA.replace(b"= 7;", b"= 8;"),
                      DATA.replace(b"= 105;", b"= 106;"),
                      DATA.replace(b"PrintInteger", b"int FLAG0; PrintInteger"),
                      DATA.replace(b"PrintInteger", b"int intGLOB_1; PrintInteger"),
                      fields("intGLOB_8", [7, 19, 5, 3]) + DATA):
            self.assertEqual(recover(wrong, HEADERS), (wrong, []))
        for headers in (HEADERS | {"another": LEAF},
                        HEADERS | {"parent": b'#include "missing"\n' + PARENT},
                        HEADERS | {"parent": b'#include "parent"\n' + PARENT}):
            self.assertEqual(recover(DATA, headers), (DATA, []))

    def test_adjacent_wrapper_needs_helper_calls(self):
        headers = {
            "nwscript": b"int TRUE=1;",
            "base": b"int A=9;",
            "nested": b'#include "base"\n',
            "extras": (b"int X=TRUE; int Y=2; int Z=3; int W=4; "
                       b"int Twice(int a){return a*2+1;} int Half(int a){return a/2-1;}"),
            "outer": (b'#include "nested"\n#include "extras"\n'
                      b'int Both(int a){return Twice(a)+Half(a);}'),
        }
        data = (b'#include "base"\n' + fields("intGLOB_", [1, 2, 3, 4])
                + b"int sub1(int x){return x*2+1;} int sub2(int x){return x/2-1;} "
                b"int sub3(int x){return sub1(x)+sub2(x);} void main(){sub3(intGLOB_3);}")
        out, edits = recover(data, headers)
        self.assertEqual(edits[0]["include"], "outer")
        self.assertEqual(out.split(), b'#include "outer" void main(){Both(W);}'.split())
        self.assertEqual(recover(out, headers), (out, []))
        for wrong in (data.replace(b"sub1(x)+", b"sub1(x)-"),
                      data.replace(b"x/2", b"x/4"),
                      data + b'\n#include "extras"\n',
                      b'#include "base"\n'+data):
            self.assertEqual(recover(wrong, headers), (wrong, []))
        for wrong in (headers | {"other": headers["outer"]},
                      headers | {"nwscript": b"int TRUE=0;"}):
            self.assertEqual(recover(data, wrong), (data, []))


if __name__ == "__main__":
    unittest.main()
