"""Guards for variant storage, ambiguous aliases and private helpers."""

import unittest

import old_storage
import resolve


class OldStorageTests(unittest.TestCase):
    prefix = b'#include "child"\nint TIME = 9;\nstring LABEL = "A";\n'
    header = prefix.replace(b"9;", b"22;")
    header += b"int Price(){return TimeNow(1);} int Rate(){return TimeNow(1);}"
    source = b"// evidence\n" + prefix + b"int sub1(){return TimeNow(1);} void main(){PrintInteger(sub1());}"
    sources = {"K1/a.nss": source, "K1/b.nss": source.replace(b"sub1", b"sub2")}

    def trial(self, sources, *, status="exact", known=False, duplicate=False, eligible=True):
        rows = {p: {"sha256": "same" if duplicate else p} for p in sources}
        rules = [dict(rule="variant_names", symbols={"intGLOB_1": "TIME", "stringGLOB_1": "LABEL"},
                      differing_slots=[0], header="source")]
        if known:
            rules.append(dict(rule="shared_storage", strategy="variant_storage"))
        records = {p: dict(pair=dict(status=status), rules=rules) for p in rows}
        allowed = {p: {"sub1", "sub2"} for p in sources} if eligible else {}
        index = resolve.Index({"nwscript": b"", "source": self.header, "child": b""})
        return old_storage.propose(sources, allowed, rows, "K1", set(), {}, records=records, index=index)

    def test_observed_initializer_and_neutral_helper(self):
        edits, additions, notes = self.trial(self.sources)
        self.assertEqual(set(edits), set(self.sources))
        header, = additions.values()
        self.assertIn(b"int TIME = 9;", header)
        self.assertNotIn(b"22;", header)
        self.assertIn(b"int helper_v", header)
        self.assertNotIn(b"Price", header)
        for p, data in edits.items():
            self.assertIn(b"// evidence", data)
            self.assertNotIn(b"TIME", data)
            self.assertIn(b"PrintInteger(helper_v", data)
            note, = notes[p]
            hint, = note["helpers"].values()
            self.assertEqual(hint["candidates"], ["Price", "Rate"])
            self.assertEqual(note["witnesses"], 2)
        self.assertEqual(self.trial(dict(reversed(list(self.sources.items())))), (edits, additions, notes))
        self.assertFalse(self.trial(edits)[0])
        self.assertFalse(self.trial(self.sources, known=True)[0])

    def test_without_helper_eligibility(self):
        edits, additions, notes = self.trial(self.sources, eligible=False)
        self.assertEqual(len(edits), 2)
        self.assertIn(b"sub1", edits["K1/a.nss"])
        self.assertFalse(notes["K1/a.nss"][0]["symbols"])
        self.assertNotIn(b"TimeNow(", next(iter(additions.values())))

    def test_reject_weak_or_conflicting_evidence(self):
        self.assertFalse(self.trial(self.sources, duplicate=True)[0])
        self.assertFalse(self.trial(self.sources, status="different")[0])
        self.assertFalse(self.trial({"K1/a.nss": self.source, "K1/z/A.nss": self.source})[0])
        for changed in (self.prefix.replace(b"9;", b"22;"), self.prefix.replace(b"9;", b"10;"),
                        self.prefix.replace(b'"A"', b'"B"'), self.prefix.replace(b"int ", b"float "),
                        self.prefix.replace(b"child", b"other"), self.prefix.replace(b"9;", b"9; // note")):
            src = self.sources | {"K1/b.nss": self.source.replace(self.prefix, changed)}
            self.assertFalse(self.trial(src)[0])


if __name__ == "__main__":
    unittest.main()


class ReuseTests(unittest.TestCase):
    def test_unique_companion_and_full_initializer_required(self):
        p = "K1/a.nss"
        src = (b'#include "base"\nint intGLOB_3=17;\nint sub1(){return Read(1);}'
               b'void main(){PrintInteger(sub1());}')
        records = {p: {"rules": [{"strategy":"variant_storage","include":"lifted"}]}}
        headers = {"base": b"", "lifted": b'#include "base"\nint VALUE=17; int helper_v01234567(){return Read(1);}'}

        def test(data):
            return old_storage.reuse({p:data}, {p: {"sub1"}}, {}, "K1", records, headers)[0]
        self.assertIn(b'helper_v01234567()', test(src)[p])
        self.assertFalse(test(src.replace(b"17;", b"18;")))
        self.assertFalse(test(src.replace(b"base", b"other")))
        headers["lifted"] += b"int another(){return Read(1);}"
        self.assertFalse(test(src))
