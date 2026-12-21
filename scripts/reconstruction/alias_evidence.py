"""Disambiguate identical helper bodies using two external source clues.

The module must agree with a unique area annotation in the function body.
Its resref must also preserve a distinctive fragment of the function name.
The empirical tail frequency is a measure of accidental lexical overlap
under a random same-game resref, never a posterior probability of authorship.
"""

from functools import lru_cache
from pathlib import PurePosixPath
import re

if __package__:
    from .context_alias import _areas
else:
    from context_alias import _areas


def _stem(path):
    # Strip the shared k_<project>_ prefix before comparing script-specific text.
    name = PurePosixPath(path).stem.lower()
    return re.sub(r"^k_[a-z0-9]+_", "", name).replace("_", "")


@lru_cache(maxsize=512)
def _suffixes(symbol):
    """Start only on a word boundary. Drop get/set and local/global boilerplate."""
    words = re.findall(r"[A-Z]+(?=[A-Z][a-z]|\b)|[A-Z]?[a-z]+|[0-9]+", symbol)
    if words and words[0] in ("Get", "Set"):
        words.pop(0)
    if words and words[-1] in ("Local", "Global"):
        words.pop()
    return tuple("".join(words[i:]).lower() for i in range(len(words)))


def _score(fragment, symbol):
    best = 0
    for suffix in _suffixes(symbol):
        for size in range(min(len(fragment), len(suffix)), max(3, best), -1):
            if suffix[:size] in fragment and suffix[:size].isalpha():
                best = size
                break
    return best


class AliasEvidence:
    """Prepare a frozen distribution over distinct K1 module script resrefs."""

    def __init__(self, sources):
        self.names = {PurePosixPath(p).stem.lower() for p in sources
                      if p.startswith("K1/Modules/") and p.lower().endswith(".nss")}
        self.fragments = tuple(_stem(n) for n in sorted(self.names))
        self._counts = {}

    def _count(self, names, size):
        key = (names, size)
        if key not in self._counts:
            # Compare against every alias tested, including out-of-area competitors.
            prefixes = {s[:size] for name in names for s in _suffixes(name)
                        if len(s) >= size and s[:size].isalpha()}
            self._counts[key] = sum(any(p in text for p in prefixes) for text in self.fragments)
        return self._counts[key]

    def evidence(self, path, choices, headers):
        """Require a unique lexical winner among eligible typed body aliases (prefer reachable definitions)."""
        script = PurePosixPath(path)
        choices = tuple(choices)
        if (script.parts[:2] != ("K1", "Modules") or len(choices) < 2
                or script.stem.lower() not in self.names):
            return None
        scores = [(_score(_stem(path), name), (stem, name)) for stem, name in choices]
        best = max(s for s, _ in scores)
        winners = [pair for score, pair in scores if score == best]
        if not best or len(winners) != 1:
            return None
        stem, name = winners[0]
        module = _areas(headers[stem]).get(name) if stem in headers else None
        if not module or not script.parent.name.lower().endswith("_" + module):
            return None
        count = self._count(tuple(sorted(n for _, n in choices)), best)
        # A random distinct script name must pass the lexical test at most 1% of the time.
        if count * 100 > len(self.names):
            return None
        return dict(choice=winners[0], module=module, length=best, hits=count, total=len(self.names))

    def choose(self, path, choices, headers):
        result = self.evidence(path, choices, headers)
        return result and result["choice"]


_VARIANT = re.compile(r"([a-zA-Z_]\w*)_v[0-9a-f]{8}", re.ASCII)


def variant_hints(sources, eligible, index, headers):
    """Name candidate wrappers whose callees have already been extracted as variants.

    The index predates generated headers. Accept a call to a uniquely defined
    variant only if its unsuffixed counterpart is visible with identical types.
    Canonicalize only for naming. Keep the variant call and original body intact.
    """
    from collections import defaultdict
    import helpers
    import shared

    hints = {}
    for path in sorted(eligible):
        words, funcs, _ = helpers._header(sources[path])
        if not any(_VARIANT.fullmatch(t) for t in words):
            continue
        library = defaultdict(list)
        for stem, data in helpers._closure(words, headers):
            w, defs, _ = helpers._header(data)
            for fn in defs:
                library[fn.name].append((stem, w, fn))
        aliases = {}
        for name, defs in library.items():
            match = _VARIANT.fullmatch(name)
            if not match or len(defs) != 1 or len(library.get(match[1], ())) != 1:
                continue
            stem, w, fn = defs[0]
            original = (library[match[1]][0][0], match[1])
            signature = shared.signature(w, fn, ())
            if ((stem, name) not in index.types and signature
                    and signature[:2] == index.types.get(original)):
                aliases[name] = match[1]
        for fn in funcs:
            if fn.name not in eligible[path]:
                continue
            called = shared.links(words, fn, aliases)
            if not called:
                continue
            normalized = list(words)
            for i in range(fn.body+1, fn.end-1):
                if words[i] in aliases and words[i+1] == "(" and words[i-1] != ".":
                    normalized[i] = aliases[words[i]]
            signature = helpers._signature(tuple(normalized), fn, index.constants, index.defaults)
            candidates = index.bodies.get(signature, ())
            if len(candidates) == 1:
                stem, target = candidates[0]
                if len(library.get(target, ())) == 1 and library[target][0][0] == stem:
                    hints.setdefault(path, {})[fn.name] = (stem, target)
    return hints
