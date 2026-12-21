"""Lexical negative controls and generated-variant wrapper inference."""

from pathlib import Path
import unittest

from alias_evidence import AliasEvidence, variant_hints
import helpers
import resolve


class LexicalTests(unittest.TestCase):
    area = "K1/Modules/M17AD_Lodge_tat_m17ad/"
    path = area + "k_ptat_sellerfee.nss"
    choices = (("lib", "SetSellerFeeLocal"), ("lib", "SetTraderFeeLocal"))
    headers = {"lib": (
        b"void SetSellerFeeLocal(){ /* area tat_m17ad */ Call(); }"
        b"void SetTraderFeeLocal(){ /* area tat_m17ad */ Call(); }"
    )}
    others = ["K1/Modules/X/k_x_scene%d.nss" % i for i in range(99)]

    def test_order_and_frequency(self):
        study = AliasEvidence(self.others + [self.path])
        for choices in (self.choices, reversed(self.choices)):
            result = study.evidence(self.path, choices, self.headers)
            self.assertEqual(result, dict(choice=self.choices[0], module="tat_m17ad",
                                          length=9, hits=1, total=100))
        # Copies of another script in additional modules must not dilute frequency.
        copies = ["K1/Modules/Y%d/k_x_scene1.nss" % i for i in range(100)]
        study = AliasEvidence(self.others + copies + [self.path, self.area + "traderfee.nss"])
        self.assertIsNone(study.choose(self.path, self.choices, self.headers))

    def test_weak_conflicting_or_missing(self):
        for p in (self.path.replace("17ad", "17ae"), self.area + "sellerfeetraderfee.nss",
                  self.area + "sel.nss", self.area + "k_sellerfee_foo.nss",
                  self.path.replace("K1", "TSL/Vanilla")):
            study = AliasEvidence(self.others + [p])
            self.assertIsNone(study.choose(p, self.choices, self.headers))
        study = AliasEvidence(self.others + [self.path])
        self.assertIsNone(study.choose(self.path, self.choices, {}))
        self.assertIsNone(study.choose(self.path, self.choices, {"lib": self.headers["lib"] * 2}))


class VariantTests(unittest.TestCase):
    library = (b"int Inner(int x) { return x+1; }"
               b"int Outer(int x) { int y=Inner(x+2); return y; }")
    variant = b"int Inner_v1234abcd(int a) {return a+3;}"
    data = (b'#include "lib"\n#include "generated"\n'
            b'int sub1(int x) {int z=Inner_v1234abcd((x+2)); return z;}')

    def run_hints(self, lib, generated, data):
        headers = {"nwscript": b"", "lib": lib}
        return variant_hints({"a": data}, {"a": {"sub1"}}, resolve.Index(headers),
                             headers | {"generated": generated})

    def test_body_and_call_target(self):
        self.assertEqual(self.run_hints(self.library, self.variant, self.data),
                         {"a": {"sub1": ("lib", "Outer")}})
        for lib, variant, data in (
            (self.library, self.variant, self.data.replace(b"x+2", b"x+3")),
            (self.library, self.variant, self.data.replace(b'#include "generated"', b'')),
            (self.library, self.variant, self.data.replace(b'#include "lib"', b'')),
            (self.library, self.variant.replace(b"int a", b"float a"), self.data),
            (self.library, self.variant * 2, self.data),
            (self.library + self.library.replace(b"Outer", b"Also"), self.variant, self.data),
        ):
            self.assertFalse(self.run_hints(lib, variant, data))


def evaluate(corpus, table):
    """Hide known K1 script call names. Compare aliases with surviving spellings."""
    from collections import Counter

    headers = {p.stem: p.read_bytes() for p in
               sorted((corpus/"K1/Data/scripts.bif").glob("k_inc_*.nss"))}
    index = resolve.Index(headers | {"nwscript": table.read_bytes()})
    groups = {name: group for group in index.bodies.values() if len(group) > 1
              for _, name in group}
    paths = sorted(p.relative_to(corpus).as_posix() for p in
                   (corpus/"K1/Modules").rglob("*.nss"))
    study = AliasEvidence(paths)
    counts = Counter()
    for path in paths:
        data = (corpus/path).read_bytes()
        if b"#include" not in data:
            continue
        words = helpers._header(data)[0]
        closure = dict(helpers._closure(words, headers))
        for i, word in enumerate(words[:-1]):
            if word not in groups or words[i+1] != "(":
                continue
            choices = [pair for pair in groups[word] if pair[0] in closure]
            if len(choices) < 2:
                continue
            result = study.choose(path, choices, headers)
            counts["abstain" if not result else "agree" if result[1] == word else "disagree"] += 1
    return dict(counts)


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description="Evaluate on a pristine K1 source checkout")
    parser.add_argument("corpus", type=Path)
    parser.add_argument("table", type=Path)
    args = parser.parse_args()
    print(evaluate(args.corpus, args.table))
