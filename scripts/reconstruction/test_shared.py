"""Negative controls for cross-script include inference and evidence provenance."""

import unittest

import discover
import helpers
import shared

TABLE = b"void PrintString(string text); int Random(int limit); void PrintInteger(int n);"
BODY = b'{PrintString("one"); PrintString("two"); PrintInteger(Random(7));}'
LIB = {"lib": b"void Log()" + BODY, "nwscript": TABLE}
SOURCE = b'#include "lib"\nvoid sub2(); void sub2()' + BODY + b' void main(){sub2();}'


class GraphTests(unittest.TestCase):
    def fingerprint(self, data):
        w, funcs, _ = helpers._header(data)
        return shared.fingerprint(w, funcs)

    def test_numbering_and_recursion(self):
        a = b"void sub1(){int int1=3;sub2(int1);} void sub2(int x){sub1();}"
        b = a.replace(b"sub1", b"sub88").replace(b"int1", b"nCount")
        self.assertEqual(self.fingerprint(a)["sub1"], self.fingerprint(b)["sub88"])
        for other in (a.replace(b"3", b"4"), a.replace(b"sub1();", b"sub2(3);")):
            self.assertNotEqual(self.fingerprint(a)["sub1"], self.fingerprint(other)["sub1"])

    def test_unique_owner_and_independent_support(self):
        inputs = {"K1/a.nss": SOURCE, "K1/b.nss": SOURCE.replace(b"sub2", b"sub1")}
        hashes = {k: discover.sha(v) for k, v in inputs.items()}
        self.assertFalse(discover.families(inputs, LIB, dict.fromkeys(inputs, "duplicate"))[1])
        renamed = {"K1/A.nss": SOURCE, "K1/m/a.nss": inputs["K1/b.nss"]}
        self.assertFalse(discover.families(renamed, LIB, {k:k for k in renamed})[1])
        ambiguous = dict(LIB, lib=LIB["lib"] + b"void Other()" + BODY)
        self.assertFalse(discover.families(inputs, ambiguous, hashes)[1])
        self.assertFalse(discover.propose(inputs, LIB, hashes,
                         lambda trials: {k:dict(status="different") for k in trials})[0])
        probe = lambda trials: {k:dict(status="exact") for k in trials}
        changes, notes, families = discover.propose(inputs, LIB, hashes, probe)
        self.assertEqual(changes.keys(), inputs.keys())
        self.assertIn(b"main(){Log();}", changes["K1/a.nss"])
        self.assertFalse(discover.propose(changes, LIB, hashes, probe)[0])
        self.assertEqual((changes, notes, families),
                         discover.propose(dict(reversed(list(inputs.items()))), LIB, hashes, probe))

    def test_incomplete_call_graph_and_shadowed_names(self):
        root = SOURCE.replace(b'PrintString("one");', b'sub1();PrintString("one");')
        raw = b'void sub1(){}\n' + root
        self.assertFalse(shared.branches(raw, {"sub2":1}, {"sub2":"Log"}))
        self.assertEqual(shared.branches(raw, {"sub2":1}, {"sub2":"Log", "sub1":"Log2"}),
                         {"sub2":{"sub1", "sub2"}})
        for bad in (SOURCE+b" int Log;", SOURCE+b" int x=sub2;",
                    SOURCE.replace(b"sub2(); void", b"sub2(int x); void")):
            self.assertIsNone(shared.substitute(bad, {"sub2":"Log"}))

    def test_engine_trace_cannot_overrule_an_extra_named_call(self):
        source = SOURCE.replace(b'PrintString("one");', b'Other();PrintString("one");')
        headers = dict(LIB, lib=b"void Other(){} " + LIB["lib"])
        self.assertFalse(shared.expand(source, headers, {"sub2": "Log"}))
