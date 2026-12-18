"""Adversarial tests for support-partitioned NWScript include proposals."""

from hashlib import sha256
import unittest

from graph_variants import propose


A, B, C = "K1/a.nss", "K1/b.nss", "K1/c.nss"
LEAF = b"int sub1(){return GetHitDice(OBJECT_SELF);}\n"
ROOT = b"void sub2(){PrintInteger(sub1()); PrintInteger(Random(7)); PrintInteger(8);}\n"
MAIN = b"void main(){sub2();}\n"
FULL = LEAF + ROOT + MAIN
PAIR = {A: FULL, B: FULL.replace(b"sub1", b"sub9")}


def infer(sources, hints=None, taken=(), names=None):
    rows = {p: {"sha256": sha256(d).hexdigest()} for p, d in sources.items()}
    eligible = {p: names or {"sub1", "sub2", "sub9"} for p in sources}
    return propose(sources, eligible, rows, "K1", set(taken), hints or {})


class GraphVariants(unittest.TestCase):
    def test_larger_leaf_support_and_directive_order(self):
        src = PAIR | {C: LEAF + b"void main(){PrintInteger(sub1());}"}
        edits, headers, notes = infer(src)
        self.assertEqual((edits, headers, notes), infer(dict(reversed(src.items()))))
        self.assertEqual(set(edits), {A, B, C})
        self.assertEqual(len(headers), 2)
        leaf, root = notes[A]
        self.assertEqual(notes[C][0]["include"], leaf["include"])
        self.assertEqual(root["prerequisites"], [leaf["include"]])
        self.assertLess(edits[A].index(leaf["include"].encode()),
                        edits[A].index(root["include"].encode()))
        self.assertIn(leaf["symbols"]["sub1"].encode(), headers[root["header"]])
        self.assertNotIn(b"sub1(", headers[root["header"]])
        self.assertFalse(infer(src | edits)[0])

    def test_cycle_is_atomic(self):
        first = b"void sub1();\nvoid sub2();\n"
        cycle = first + ROOT + b"void sub1(){if(Random(2)) sub2();}\n" + MAIN
        # The fixture only exercises call-graph spelling, not compiler typing.
        cycle = cycle.replace(b"PrintInteger(sub1());", b"sub1(); PrintInteger(100);")
        inputs = {A: cycle, B: cycle.replace(b"sub1", b"sub9")}
        edits, headers, notes = infer(inputs)
        self.assertEqual(len(headers), 1)
        self.assertEqual(set(notes[A][0]["symbols"]), {"sub1", "sub2"})
        self.assertNotIn(b"sub1", edits[A])
        self.assertNotIn(b"sub9", edits[B])
        self.assertFalse(infer(inputs, names={"sub2"})[0])

    def test_conflicting_hints_do_not_establish_identity(self):
        hints = {A: {"sub1": ("lib", "Left")}, B: {"sub9": ("lib", "Right")}}
        _, headers, notes = infer(PAIR, hints)
        self.assertEqual(notes[A][0]["name_hints"], {})
        alias = notes[A][0]["include"]
        self.assertLessEqual(len(alias), 16)
        self.assertTrue(set(headers).isdisjoint(infer(PAIR, taken=[alias.upper()])[1]))

    def test_no_support_or_private_dependencies(self):
        self.assertFalse(infer({A: FULL, B: FULL})[0])
        self.assertFalse(infer({A: FULL, "K1/other/A.nss": PAIR[B]})[0])
        self.assertFalse(infer({A: FULL, B: PAIR[B].replace(b"Random(7)", b"Random(8)")})[0])
        self.assertFalse(infer({A: FULL, B: PAIR[B].replace(b"GetHitDice", b"GetLevel")})[0])
        self.assertFalse(infer({p: b"int x;\n" + d.replace(b"OBJECT_SELF", b"x")
                                for p, d in PAIR.items()})[0])
        self.assertFalse(infer({p: b"int x();\n" + d.replace(b"OBJECT_SELF", b"x()")
                                for p, d in PAIR.items()})[0])

    def test_literal_bound_slot_and_comment_protection(self):
        decl = b"int intGLOB_1 = 1;\n"
        src = {p: decl + d.replace(b"Random(7)", b"Random(/* note */ intGLOB_1)")
               for p, d in PAIR.items()}
        edits, headers, _ = infer(src)
        self.assertIn(b"/* note */", edits[A])
        self.assertIn(decl.rstrip(), edits[B])
        self.assertNotIn(b"/* note */", next(iter(headers.values())))
        src[B] = src[B].replace(b"= 1;", b"= 2;")
        self.assertFalse(infer(src)[0])

    def test_trivial_singletons_remain_inline(self):
        data = LEAF + b"void main(){PrintInteger(sub1());}"
        self.assertFalse(infer({A: data, B: data.replace(b"sub1", b"sub9")})[0])


if __name__ == "__main__":
    unittest.main()
