import unittest

from counterfactuals import proposals
from resolve import Index


class ProbeTests(unittest.TestCase):
    def test_alias_visibility_does_not_discard_competitors(self):
        body = b"(int n) { return n + 10 + 1; }"
        index = Index({"nwscript": b"", "a": b"int First" + body, "z": b"int Other" + body})
        source = b'#include "a"\nint sub1' + body + b'\nvoid main() { int i = sub1(2); }'
        trials = list(proposals(source, "sub1", index))
        self.assertEqual([item[:3] for item in trials], [("a", "First", True), ("z", "Other", False)])
        self.assertIn(b"First(2)", trials[0][-1])
        self.assertIn(b'#include "z"', trials[1][-1])
        with self.assertRaises(ValueError):
            list(proposals(source, "sub2", index))
