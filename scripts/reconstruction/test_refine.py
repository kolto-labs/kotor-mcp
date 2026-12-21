import unittest

from provisional import complete_parameters
from refine import library, missing_includes, object_parameters


class RefinementTests(unittest.TestCase):
    def test_metadata_suffix(self):
        params = ["string sName", "int n = 0"]
        source = "void Start(int nDeck, string sName, int n=FALSE);"
        self.assertEqual(complete_parameters("Start", params, source), ["int nDeck", *params])
        self.assertEqual(complete_parameters("Start", params, source.replace("sName", "other")), params)
        self.assertEqual(complete_parameters("Start", params, source * 2), params)
        self.assertEqual(complete_parameters("F", [], "void F(INT n, OBJECT_ID o);"), ["int n", "object o"])

    def test_object_flow(self):
        script = (b"void sub1(int intParam1); void sub2(int intParam1){} "
                  b"void sub1(int intParam1){sub2(intParam1);} void main(){sub1(OBJECT_INVALID);}")
        candidate, evidence = object_parameters(script)
        self.assertEqual(candidate.count(b"object intParam1"), 3)
        self.assertEqual(evidence["functions"], ["sub1", "sub2"])
        self.assertIsNone(object_parameters(candidate))
        self.assertIsNone(object_parameters(b"void sub1(int intParam1) {} void main(){sub1(}"))
        self.assertIsNone(object_parameters(script[:-1] + b"sub2(42);}"))

    def test_competing_includes(self):
        headers = library("K1", {
            "K1/Data/scripts.bif/leaf.nss": b"void Helper(){int local=0;}",
            "K1/Data/scripts.bif/parent.nss": b'#include "leaf"\nint FLAG = 1;',
            "K1/Data/scripts.bif/main.nss": b"void main(){Helper();}",
        })
        self.assertNotIn("local", headers["leaf"][0])
        attempts = list(missing_includes(b"void main(){Helper(); F(FLAG);}", 'Undeclared identifier "Helper"', headers))
        self.assertEqual([e["include"] for _, e in attempts], ["leaf", "parent"])
