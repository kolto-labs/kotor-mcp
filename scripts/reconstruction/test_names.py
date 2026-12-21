"""Regression fixtures for grouped votes and conservative lexical renames."""

import json
import unittest

if __package__:
    from .names import learn, recover
else:
    from names import learn, recover


def training(n, name="nValue"):
    return {f"{i}.nss": f"void main(){{int {name}=GetValue({i});}}".encode()
            for i in range(n)}


class Votes(unittest.TestCase):
    def test_determinism_grouped_holdout(self):
        data = training(30)
        model = learn(data)
        self.assertEqual(model, learn(dict(reversed(list(data.items())))))
        self.assertEqual(model, json.loads(json.dumps(model)))
        self.assertEqual(model["holdout"], dict(folds=5, observations=30,
                                                predicted=30, correct=30))
        # Comments, renaming the function, and byte duplicates cannot
        # inflate support or cross the holdout boundary.
        data["other.nss"] = data["0.nss"].replace(b"main", b"example") + b" //other"
        data["duplicate.nss"] = data["1.nss"]
        self.assertEqual(model, learn(data))

    def test_abstain_with_low_support_or_conflict(self):
        self.assertFalse(learn(training(7))["rules"])
        model = learn(training(8))
        self.assertEqual(model["rules"]["int GetValue"]["score"], 0.9)
        self.assertEqual(model["holdout"]["predicted"], 0)
        self.assertFalse(learn({**training(8), "alt": training(1, "nAlt")["0.nss"]})["rules"])
        self.assertFalse(learn(training(50, "int1"))["rules"])

    def test_fallible_observed_names(self):
        model = learn({**training(100), "alt": training(1, "nAlt")["0.nss"]})
        self.assertEqual(model["holdout"]["predicted"], 101)
        self.assertEqual(model["holdout"]["correct"], 100)


class Scope(unittest.TestCase):
    model = learn(training(12))
    decl = b"int int1 = GetValue(intParam1);"

    def test_preserve_layout_and_comment_bytes(self):
        src = (b"void f(int intParam1) { // int1\xe4\r\n" + self.decl +
               b' if(int1){ Use("int1", int1); } }')
        out, edits = recover(src, self.model)
        self.assertEqual(out, (b"void f(int intParam1) { // int1\xe4\r\n"
                               b"int nValue = GetValue(intParam1);"
                               b' if(nValue){ Use("int1", nValue); } }'))
        self.assertEqual(len(edits), 1)
        self.assertEqual(len(edits[0]["offsets"]), 3)
        self.assertEqual(recover(out, self.model), (out, []))

    def test_sibling_scopes_are_disjoint(self):
        src = (b"void f(){ {int nValue;} {" + self.decl +
               b" Use(int1); } {int int3 = GetValue(); Use(int3);} }")
        out, edits = recover(src, self.model)
        self.assertEqual(len(edits), 2)
        self.assertEqual(out.count(b"nValue"), 5)
        self.assertEqual(recover(out, self.model), (out, []))

    def test_reject_ambiguous_bindings(self):
        for src in [
                b"int nValue; void f(){D Use(int1);}",
                b"void f(int nValue){D Use(int1);}",
                b"void f(){D Use(int1); {int nValue;}}",
                b"void f(){D Use(int1); {int int1;}}",
                b"void f(){D Use(int1); int x, int1;}",
                b"void f(){D Use(int1); for(int a, int1;;){}}",
                b"void f(){D Use(int1); Use(obj.int1);}",
                b"void f(){D Use(int1); int int2=GetValue(3); Use(int2);}",
                b"void f(){D Use(int1); int1();}",
                b"void f(){{D} Use(int1);}",
                b"void f(){Use(int1); D Use(int1);}",
                b"void f(){int int1=GetValue(int1); Use(int1);}",
                b"void f(){int int1=GetValue(1)+1; Use(int1);}",
                b"void f(){float float1=GetValue(1); Use(float1);}",
                b"void f(){D}"]:
            src = src.replace(b"D", self.decl)
            with self.subTest(src=src):
                self.assertEqual(recover(src, self.model), (src, []))


if __name__ == "__main__":
    unittest.main()


class Context(unittest.TestCase):
    def test_branch_and_named_lookup(self):
        data = {f"{i}": (f'void main(){{int nCode=EventId(); if(nCode=={i}) Use(nCode); '
                          f'object oGuard=Find("Guard", {i}); Act(oGuard);}}').encode() for i in range(20)}
        model = learn(data, context=True)
        self.assertEqual(model, learn(dict(reversed(data.items())), context=True))
        self.assertEqual(model["holdout"]["correct"], 40)
        raw = data["1"].replace(b"nCode", b"int1").replace(b"oGuard", b"object2")
        self.assertEqual(recover(raw, model)[0], data["1"])
        self.assertEqual(recover(data["1"], model), (data["1"], []))
        for wrong in (b"void main(){int int1=EventId();switch(int1){}}",
                      b"void main(){int int1=EventId();if(Other())Use(int1);}",
                      b'void main(){object object2=Find("Other",1);Act(object2);}'):
            self.assertEqual(recover(wrong, model), (wrong, []))
