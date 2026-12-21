"""Synthetic coverage for reversible, debug-labelled module overlays."""

from unittest import TestCase, main

if __package__:
    from .module_headers import recover
else:
    from module_headers import recover


DIR = "TSL/Vanilla/Modules/mod/"
A, B, C = [DIR + stem + ".nss" for stem in "abc"]
EXE = DIR + "k_inc_alpha.nss"
SOURCE = (b'// preserve preface\r\n#include "common"\r\n'
          b'void sub2();\r\nvoid sub1();\r\n'
          b'void sub2() { PrintInteger(3); }\r\n'
          b'void sub1() { AurPostString("k_inc_alpha: Win() entered",5,5,1.0); '
          b'/* keep sub1 */ sub2(); }\r\n'
          b'void main(){sub1(); PrintString("sub1");} // end\r\n')
SIBLING = SOURCE.replace(b"sub2", b"sub8").replace(b"sub1", b"sub3")
PAIR = {A: SOURCE, B: SIBLING, EXE: b"void main(){}"}


class ModuleHeaderTests(TestCase):
    def test_exact_alias_and_comments(self):
        edits, headers, notes = recover(PAIR)
        self.assertEqual(set(edits), {A, B})
        header, = headers
        self.assertNotEqual(header, EXE)
        note, = notes[A]
        self.assertEqual(note["logical_header"], "k_inc_alpha")
        self.assertEqual(note["header"], header)
        self.assertEqual(note["symbols"]["sub1"], "Win")
        self.assertEqual(note["symbols"]["sub2"], notes[B][0]["symbols"]["sub8"])
        self.assertLessEqual(len(note["include"]), 16)
        self.assertIn(b"void Win()", headers[header])
        self.assertNotIn(b"void sub", headers[header])
        self.assertIn(b'Win(); PrintString("sub1");', edits[A])
        for fragment in (b'// preserve preface', b'#include "common"',
                         b'/* keep sub1 */', b'// end'):
            self.assertIn(fragment, edits[A])
        self.assertEqual((edits, headers, notes), recover(dict(reversed(PAIR.items()))))
        self.assertEqual(recover(PAIR | headers | edits), ({}, {}, {}))
        conflicting = PAIR | {header.upper(): b"void main(){}"}
        self.assertNotIn(header, recover(conflicting)[1])

    def test_transitive_variant(self):
        changed = SOURCE.replace(b"PrintInteger(3);", b"PrintInteger(4);")
        edits, headers, notes = recover(PAIR | {C: changed})
        self.assertEqual(set(edits), {A, B, C})
        self.assertEqual(len(headers), 2)
        self.assertEqual(notes[A][0]["variants"], 2)
        self.assertNotEqual(notes[A][0]["variant"], notes[C][0]["variant"])
        self.assertIn(b"PrintInteger(4)", headers[notes[C][0]["header"]])

    def test_subset(self):
        def deeper(src):
            return src.replace(b"PrintInteger(3);", b"sub9();").replace(
                b"void sub", b"void sub9(){PrintInteger(3);}\r\nvoid sub", 1)
        subset = (b"void sub4(){PrintInteger(3);}\nvoid sub6(){sub4();}\n"
                  b"void main(){sub6();}\n")
        inputs = {A: deeper(SOURCE), B: deeper(SIBLING), C: subset}
        edits, headers, notes = recover(inputs)
        self.assertEqual(len(headers), 1)
        self.assertEqual(notes[C][0]["rule"], "debug_include_subset")
        self.assertEqual(set(notes[C][0]["symbols"]), {"sub4", "sub6"})
        self.assertNotIn(b"void sub", edits[C])
        inputs[C] = subset.replace(b"PrintInteger(3)", b"PrintInteger(4)")
        self.assertNotIn(C, recover(inputs)[0])

    def test_ignore_false_anchors_and_cycles(self):
        self.assertEqual(recover({A: SOURCE, "K1/Modules/mod/a.nss": SOURCE}), ({}, {}, {}))
        for invalid in (SIBLING.replace(b"AurPostString", b"Generic"),
                        SIBLING.replace(b"PrintInteger(3)", b"sub3()"),
                        SIBLING.replace(b"PrintInteger(3)", b"PrintInteger(intGLOB_1)"),
                        SIBLING.replace(b"void sub3();", b"void sub3(int n=0);"),
                        SIBLING.replace(b"sub8(); }", b"sub77(); }")):
            self.assertEqual(recover({A: SOURCE, B: invalid}), ({}, {}, {}))


if __name__ == "__main__":
    main()
