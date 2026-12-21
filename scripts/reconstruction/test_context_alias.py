"""Controls for area-dependent interpretations of equivalent helpers."""

import unittest

if __package__:
    from .context_alias import choose
else:
    from context_alias import choose


class ContextAliasTests(unittest.TestCase):
    path = "K1/Modules/M17AD_Lodge_tat_m17ad/example.nss"
    options = [("lib", "Lodge"), ("lib", "Shop")]
    lodge = b"void Lodge(){ // This uses FLAG for NPC in area TAT_M17AD.\r\n Flag(); }"
    shop = b"void Shop(){ /* NPC in the area tat_m17ac */ Flag(); }"

    def test_order_and_exact_scope(self):
        headers = {"lib": self.lodge + self.shop}
        for choices in (self.options, reversed(self.options)):
            self.assertEqual(choose(self.path, choices, headers), ("lib", "Lodge"))
        for wrong in ("K1/Data/scripts.bif/example.nss", self.path.replace("K1", "TSL/Vanilla"),
                      self.path.replace("tat_m17ad", "tat_m17ad_extra"),
                      self.path.replace("tat_m17ad", "tat_m17aa")):
            self.assertIsNone(choose(wrong, self.options, headers))

    def test_missing_or_contradictory_annotations(self):
        for shop in (b"", self.shop * 2, self.shop.replace(b"17ac", b"17ad"),
                     self.shop.replace(b"17ac", b"17ac or tat_m17ae"),
                     b'void Shop(){PrintString("// area tat_m17ac");}',
                     b'// area tat_m17ac\nvoid Shop(){ Flag(); }'):
            self.assertIsNone(choose(self.path, self.options, {"lib": self.lodge + shop}))
        self.assertIsNone(choose(self.path, self.options, {}))
        self.assertIsNone(choose(self.path, self.options[:1], {"lib": self.lodge}))


def evaluate(corpus, table):
    """Hide existing K1 call names. Compare predictions with their source spelling."""
    from collections import Counter, defaultdict
    import helpers
    from context_alias import _areas

    sources = {p.relative_to(corpus).as_posix(): p.read_bytes()
               for p in sorted((corpus / "K1/Modules").rglob("*.nss"))}
    headers = {p.stem.lower(): p.read_bytes() for p in
               (corpus / "K1/Data/scripts.bif").glob("*.nss")}
    engine = table.read_bytes()
    controls = Counter()
    indexes = {}
    for path, data in sources.items():
        if b"#include" not in data:
            continue
        words = helpers._header(data)[0]
        closure = helpers._closure(words, headers)
        if closure not in indexes:
            constants, defaults, _ = helpers._index(closure, engine)
            candidates = defaultdict(list)
            for stem, source in closure:
                w, funcs, _ = helpers._header(source)
                for fn in funcs:
                    signature = helpers._signature(w, fn, constants, defaults)
                    if signature:
                        candidates[signature].append((stem, fn.name))
            indexes[closure] = {
                name: group for group in candidates.values()
                if len(group) > 1 and all(_areas(headers[k]).get(n) for k, n in group)
                for _, name in group
            }
        for i, word in enumerate(words[:-1]):
            group = indexes[closure].get(word)
            if group and words[i+1] == "(":
                choice = choose(path, group, headers)
                status = "abstain" if not choice else "agree" if choice[1] == word else "disagree"
                controls[status] += 1
    return dict(controls)


if __name__ == "__main__":
    import argparse
    from pathlib import Path
    parser = argparse.ArgumentParser(description="Evaluate against named calls in a pristine checkout")
    parser.add_argument("corpus", type=Path)
    parser.add_argument("table", type=Path)
    args = parser.parse_args()
    print(evaluate(args.corpus, args.table))
