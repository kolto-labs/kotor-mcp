"""Overlapping global declaration intervals and ambiguous boundaries."""

import unittest
import overlap


def block(values, start=1):
    return b"".join(f"int intGLOB_{i} = {n};\n".encode() for i, n in enumerate(values, start))


A = block([1, 2, 3, 5, 9, 14, 22, 40])
B = block([4, 3, 7, 5, 9, 11, 22, 49], 10)
ENTRY = b"void main(){PrintInteger(intGLOB_1);}"


def find(raw, headers=None, seeds=()):
    sources = {f"K1/{i}.nss": data + ENTRY for i, data in enumerate(raw)}
    rows = {p: {"sha256": data, "baseline": {"sha256": "ok"}} for p, data in sources.items()}
    return list(overlap.candidates(sources, rows, "K1", headers or {}, set(headers or {}), seeds))


class OverlapTests(unittest.TestCase):
    def test_opposite_orders_and_single(self):
        (key, body, edits, notes), = find([A+B, B+A, A])
        self.assertEqual(len(edits), 3)
        self.assertEqual([r["start"] for r in notes.values()], [0, 8, 0])
        self.assertEqual(edits["K1/1.nss"].splitlines()[:8], B.splitlines())
        self.assertTrue(edits["K1/0.nss"].startswith(b'#include'))
        self.assertEqual(body.count(b"int slot_"), 8)
        self.assertEqual(key, find([A, B+A, A+B])[0][0])

    def test_barriers_and_multiplicity(self):
        split = A.replace(b"int intGLOB_5", b'#include "existing"\nint intGLOB_5')
        self.assertFalse(find([A, A+B, split, A+A.replace(b"intGLOB_", b"intGLOB_9")]))
        self.assertFalse(find([A, A, A+B]))
        self.assertFalse(find([A+B, A+B+b" ", A+B+b"\n"], {"full": A+B}))

    def test_do_not_shorten_longer_known_header(self):
        short = A.replace(b"intGLOB_", b"slot_test_")
        self.assertFalse(find([A+B], {"short": short, "full": A+B}, ["short"]))
        (_, body, edits, notes), = find([B+A], {"short": short, "full": A+B}, ["short"])
        self.assertEqual(body, short)
        self.assertTrue(notes["K1/0.nss"]["reused"])
        self.assertIn(b'PrintInteger(slot_test_1)', edits["K1/0.nss"])

    def test_struct_binds_flat_users(self):
        record = b"struct structtype1 {int x; object y;}; struct structtype1 structGLOB_1;"
        flat = b"int intGLOB_20; object objectGLOB_1;"
        (_, body, edits, _), = find([record+A, flat+A, flat+A+B])
        self.assertIn(b"struct t_slot_", body)
        self.assertTrue(all(b"structtype1" not in data for data in edits.values()))

    def test_abstain_on_unobserved_end(self):
        self.assertFalse(find([A+block([n], 11) for n in (8, 9, 10)]))


if __name__ == "__main__":
    unittest.main()
