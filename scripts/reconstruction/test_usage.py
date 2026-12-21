import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from apply_recovery import generated_headers
from artifacts import sha
from usage import possible_owners, reach, residuals


class UsageTests(unittest.TestCase):
    def test_shared_children_and_shadow_order(self):
        graph = {"k1/m/x.nss":["parent", "shared"], "k1/data/parent.nss":["shared", "leaf"],
                 "k1/data/leaf.nss":[], "k1/data/shared.nss":[], "k1/m/shared.nss":[]}
        self.assertEqual(reach("K1/M/X.nss", graph, "K1/Data"),
                         (["k1/data/parent.nss", "k1/m/shared.nss"],
                          ["k1/data/shared.nss", "k1/data/leaf.nss"]))
        graph["k1/data/leaf.nss"] = ["parent"]
        with self.assertRaises(ValueError):
            reach("K1/M/X.nss", graph, "K1/Data")
        graph["k1/data/leaf.nss"] = ["missing"]
        with self.assertRaises(ValueError):
            reach("K1/M/X.nss", graph, "K1/Data")

    def test_shared_diagnostic_has_no_unique_owner(self):
        a = b'void Log(){ PrintString("A shared debug string"); }'
        self.assertTrue(possible_owners({"a":a}))
        self.assertFalse(possible_owners({"a":a, "b":a.replace(b"Log",b"Echo")}))

    def test_diagnostic_does_not_override_signature_conflict(self):
        body = b'void sub1(int n){ PrintString("A shared debug string"); PrintInteger(n); }'
        files = {"a.nss": body, "b.nss": body.replace(b"sub1", b"sub9")}
        rows = {p: {"sha256": sha(data)} for p, data in files.items()}
        header = body.replace(b"sub1", b"Log")
        for code, label in ((header, "same"), (header.replace(b"int n", b"object n"), "different")):
            group, = residuals(files, rows, {"debug": code}, "K1")
            self.assertEqual(group[4:8], ["debug", "Log", label, 1])

    def test_generated_header_is_bound_to_consumer_and_digest(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            root = out/"src"
            path = "K1/M/test.nss"
            name = "K1/M/part.nss"
            code = b'void Call(){}'
            for dest, data in ((out/"accepted"/path, b'#include "part"'), (out/"headers"/name, code)):
                dest.parent.mkdir(parents=True)
                dest.write_bytes(data)
            rule = dict(header=name, header_sha256=sha(code), include="part")
            def pending():
                return generated_headers(root, out, {path:dict(rules=[rule])}, {}, {})
            self.assertEqual(pending(), [(root/name,code)])
            (root/name).parent.mkdir(parents=True)
            (root/name).write_bytes(code)
            self.assertFalse(pending())
            (root/name).write_bytes(b"changed")
            with self.assertRaises(ValueError):
                pending()
            rule["header"] = "K1/elsewhere/part.nss"
            with self.assertRaises(ValueError):
                pending()

    def test_prior_trial_is_scoped_to_surviving_consumers(self):
        body = b'void sub1(){ PrintInteger(1); PrintInteger(2); }'
        files = {"a.nss": body, "b.nss": body.replace(b"sub1", b"sub2")}
        rows = {p: {"sha256": sha(data)} for p, data in files.items()}
        old = dict(candidates=[["lib", "Helper"]], status="different",
                   consumers=[["a.nss", "sub1"], ["b.nss", "sub3"]])
        def trial(groups):
            group, = residuals(files, rows, {}, "K1", groups)
            return group[8:13]
        self.assertEqual(trial({"old": old}), ["old", "lib", "Helper", "different", 1])
        other = dict(old, consumers=[["b.nss", "sub2"]])
        self.assertEqual(trial({"old": old, "other": other}), [""] * 5)


class AlternativeTests(unittest.TestCase):
    def test_multiple_names_never_collapse_to_one(self):
        from usage import alternatives
        body = b"(int n) { return n + 10 + 1; }"
        lib = {"z": b"int First" + body, "a": b"int Second" + body}
        generated = {"synthetic": b"int Inferred" + body}
        result = list(alternatives("K1", lib, generated, b""))
        self.assertEqual(result, [["K1", "synthetic", "Inferred", "ambiguous_library_alias",
                                   2, '["a::Second","z::First"]']])
        self.assertEqual(result, list(alternatives("K1", dict(reversed(list(lib.items()))), generated, b"")))
