"""Negative controls for inference of separate, non-canonical implementation variants."""

from hashlib import sha256
import unittest

from variants import propose

A, B, C = "K1/a.nss", "K1/b.nss", "K1/c.nss"
BODY = b'{PrintString("one"); PrintString("two"); PrintInteger(Random(7));}'
LEAF = b"void sub1()" + BODY + b"\r\n"
CHAIN = b"void sub2()" + BODY.replace(b"Random(7)", b"Random(8)").replace(b"{", b"{sub1();")
ENTRY = b"\r\nvoid main(){sub1();}\r\n"
SINGLE = LEAF + ENTRY
PAIRS = {A: SINGLE, B: SINGLE.replace(b"sub1", b"sub9")}
NAMES = {A: {"sub1": ("k_inc_status", "SendStatus")}}


def infer(src, hints=None, rows=None, taken=()):
    eligible = {p: {"sub1", "sub2", "sub3", "sub4", "sub9"} for p in src}
    if rows is None:
        rows = {p: {"sha256": sha256(d).hexdigest()} for p, d in src.items()}
    return propose(src, eligible, rows, "K1", set(taken), hints or {})


class VariantTests(unittest.TestCase):
    def test_single_requires_unique_hint(self):
        self.assertFalse(infer(PAIRS)[0])
        result = infer(PAIRS, NAMES)
        self.assertEqual(result, infer(dict(reversed(PAIRS.items())), NAMES))
        edits, headers, notes = result
        self.assertEqual(set(edits), {A, B})
        path, = headers
        self.assertTrue(path.startswith("K1/Data/scripts.bif/"))
        note, = notes[B]
        self.assertEqual(note["logical_header"], "k_inc_status")
        self.assertEqual(note["header_sha256"], sha256(headers[path]).hexdigest())
        self.assertTrue(note["symbols"]["sub9"].startswith("SendStatus_v"))
        self.assertIn(BODY, headers[path])
        self.assertLessEqual(len(note["include"]), 16)
        self.assertNotIn(path, infer(PAIRS, NAMES, taken=[note["include"].upper()])[1])
        self.assertFalse(infer(PAIRS | edits, NAMES)[0])
        self.assertFalse(infer(PAIRS, NAMES | {B: {"sub9": ("other", "Send")}})[0])

    def test_duplicate_or_unrelated(self):
        self.assertFalse(infer({A: SINGLE, B: SINGLE}, NAMES)[0])
        self.assertFalse(infer({A: SINGLE, "K1/b/A.nss": PAIRS[B]}, NAMES)[0])
        self.assertFalse(infer(PAIRS, NAMES, dict.fromkeys(PAIRS, {"sha256": "same"}))[0])
        self.assertFalse(infer({A: SINGLE, "TSL/Vanilla/b.nss": PAIRS[B]}, NAMES)[0])
        self.assertFalse(infer({A: SINGLE, B: PAIRS[B].replace(b'"one"', b'"other"')}, NAMES)[0])

    def test_closed_graph(self):
        data = LEAF + CHAIN + ENTRY.replace(b"sub1", b"sub2")
        src = {A: data, B: data.replace(b"sub1", b"sub9")}
        edits, headers, notes = infer(src)
        self.assertEqual(len(headers), 1)
        self.assertEqual(set(notes[A][0]["symbols"]), {"sub1", "sub2"})
        self.assertNotIn(b"sub", edits[B])
        self.assertNotIn(b"sub", next(iter(headers.values())))
        # The leaf now has a larger support set. No group may duplicate
        # the leaf or silently omit its call from the extracted body.
        src[C] = SINGLE.replace(b"sub1", b"sub4")
        self.assertFalse(infer(src)[0])
        edits, headers, notes = infer(src, NAMES)
        self.assertEqual(len(headers), 1)
        self.assertEqual(set(notes[A][0]["symbols"]), {"sub1"})
        self.assertIn(b"void sub2", edits[B])

    def test_reject_private_names(self):
        for declaration, call in [(b"int secret;", b"secret"),
                                  (b"int hidden();", b"hidden()"),
                                  (b"int secret(){return 1;}", b"secret()"),
                                  (b"int intGLOB_1;", b"intGLOB_1")]:
            pair = {path: declaration + text.replace(b"Random(7)", call)
                    for path, text in PAIRS.items()}
            self.assertFalse(infer(pair, NAMES)[0])

    def test_disjoint_headers_shared_consumer(self):
        other = SINGLE.replace(b"sub1", b"sub3").replace(b"7", b"8")
        src = PAIRS | {A: other.split(b"void main")[0] + SINGLE, C: other}
        hints = {A: NAMES[A] | {"sub3": ("k_inc_status", "SendStatus")}}
        edits, headers, notes = infer(src, hints)
        self.assertEqual(len(headers), 2)
        self.assertEqual(len(notes[A]), 2)
        self.assertEqual(edits[A].count(b"#include"), 2)
        self.assertEqual(len({n["include"] for n in notes[A]}), 2)


if __name__ == "__main__":
    unittest.main()
