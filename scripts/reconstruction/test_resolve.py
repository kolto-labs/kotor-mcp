"""Controls for storage alignment, direct replacement and repeated implementations."""

from collections import defaultdict
import unittest

import helpers
import resolve
import slot_map
import storage
import variants


class AlignmentTests(unittest.TestCase):
    def test_runs_handle_shift_barrier_and_duplicates(self):
        a, b, c, barrier = ("int", ("1",)), ("object", ()), ("int", ("2",)), ("#", ())
        target = [a, a, b, c, barrier, a, b]
        peer = [c, a, a, b, c, barrier, a, b]
        hits = list(slot_map.runs(target, peer, 2))
        self.assertIn((0, 1, 4), hits)
        self.assertIn((5, 2, 2), hits)
        self.assertIn((1, 6, 2), hits)
        self.assertNotIn((1, 2, 3), hits)
        self.assertFalse(any(length > 4 for _, _, length in hits))

    def test_wrappers_preserve_owner(self):
        from parents import _template
        lib = {"parent": _template(b'#include "leaf"'), "leaf": _template(b'int Marker = 3;')}
        hits = slot_map.match((("int", ("3",)),), lib)
        self.assertEqual(set(hits), {"parent", "leaf"})
        self.assertEqual(hits["parent"], hits["leaf"])
        self.assertFalse(slot_map.match((("float", ("3",)),), lib))

    def test_shared_storage_requires_use_and_original_support(self):
        prefix = b"".join(f"int intGLOB_{i} = {i};".encode() for i in range(1, 8))
        prefix += b"int intGLOB_8 = 200;"
        data = {f"K1/{i}.nss": prefix + b"void main(){PrintInteger(intGLOB_3);}" + b" "*i
                for i in range(3)}
        rows = {p: dict(sha256=p, baseline={"sha256": "test"}) for p in data}

        def infer(inputs, headers=None):
            return storage.propose(inputs, rows, "K1", headers or {}, set())

        edits, additions, notes = infer(data)
        self.assertEqual(len(edits), 3)
        self.assertEqual(len(additions), 1)
        self.assertNotIn(b"intGLOB_", edits["K1/1.nss"])
        self.assertFalse(infer(edits)[0])
        self.assertFalse(infer(data, {"known": prefix})[0])
        self.assertFalse(infer({p: d.replace(b"200", b"8") for p, d in data.items()})[0])
        self.assertFalse(infer({p: d.replace(b"(intGLOB_3)", b"(3)") for p, d in data.items()})[0])
        rows["K1/2.nss"]["sha256"] = "K1/1.nss"
        self.assertFalse(infer(data)[0])


class MatchingTests(unittest.TestCase):
    def test_trace_proposes_only_after_probe(self):
        header = b'void F(){PrintString("hi"); PrintString("bye");}'
        data = b'void sub1(){PrintString("hi", ""); PrintString("bye");} void main(){sub1();}'
        headers = {"nwscript": b"void PrintString(string s);", "lib": header}
        index = resolve.Index(headers)
        path = "K1/x.nss"
        def trial(status):
            return resolve.direct({path: data}, {path: {"sub1"}}, index,
                                  lambda edits: {p: {"status": status} for p in edits}, defaultdict(dict))
        self.assertFalse(trial("different")[0])
        edits, notes, _ = trial("exact")
        self.assertIn(b'#include "lib"', edits[path])
        self.assertEqual(notes[path][0]["method"], "events")
        index = resolve.Index(headers | {"alt": header})
        self.assertFalse(trial("exact")[0])

    def test_nested_owner_is_not_reimported(self):
        data = b'#include "parent"\nvoid sub1(){PrintString("x");} void main(){sub1();}'
        reachable = helpers._closure(helpers._header(data)[0], {"parent": b'#include "lib"', "lib": b""})
        rewritten = resolve.render(data, {"sub1": ("lib", "F", "tokens")}, dict(reachable))
        self.assertEqual(rewritten.count(b"#include"), 1)
        self.assertIn(b"F();", rewritten)

    def test_recursion_stays_bound(self):
        a = b"int sub1(int n){if(n>0){return sub1(n-1);}return 0;}void main(){sub1(2);}"
        src = {"K1/a.nss": a, "K1/b.nss": a.replace(b"sub1", b"sub9")}
        eligible = {p: {"sub1", "sub9"} for p in src}
        rows = {p: {"sha256": p} for p in src}
        edits, additions, notes = variants.propose(src, eligible, rows, "K1", set(),
                                                    {"K1/a.nss": {"sub1": ("lib", "Count")}})
        self.assertEqual(len(edits), 2)
        body, = additions.values()
        self.assertNotIn(b"sub1", body)
        self.assertEqual(body.count(b"Count_v"), 3)


if __name__ == "__main__":
    unittest.main()
