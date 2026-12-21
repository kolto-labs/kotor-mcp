"""Use module IDs in header comments to rank otherwise identical K1 helpers."""

from functools import lru_cache
from pathlib import PurePosixPath
import re

if __package__:
    from .structure import _LEX, functions, tokens
else:
    from structure import _LEX, functions, tokens


_MODULE = re.compile(r"\b[a-z]{3,4}_?m[0-9]{2}[a-z]{0,2}\b", re.ASCII)
_AREA = re.compile(r"\barea\s+(" + _MODULE.pattern + r")", re.ASCII)


@lru_cache(maxsize=32)
def _areas(data):
    """Only body comments can supply evidence. A repeated definition is ambiguous."""
    source = data.decode("latin1")
    ts = list(tokens(source))
    result = {}
    for fn in functions(ts):
        comments = [match[0].lower() for match in
                    _LEX.finditer(source, ts[fn.body].end, ts[fn.end-1].start)
                    if match.lastgroup == "comment"]
        ids = {m for text in comments for m in _MODULE.findall(text)}
        explicit = {m for text in comments for m in _AREA.findall(text)}
        if fn.name not in result and len(ids) == 1 and ids == explicit:
            result[fn.name] = next(iter(ids))
        else:
            result[fn.name] = None
    return result


def choose(path, choices, headers):
    """Select a unique area annotation among canonical matches, or abstain.

    The caller supplies all matching definitions from the reachable headers.
    A missing annotation on *any* candidate prevents disambiguation. The name
    is still a hypothesis even if substituting it reproduces every NCS byte.
    """
    script = PurePosixPath(path)
    choices = tuple(choices)
    if script.parts[:2] != ("K1", "Modules") or len(choices) < 2:
        return None
    matches = []
    for stem, name in choices:
        if stem not in headers:
            return None
        module = _areas(headers[stem]).get(name)
        if module is None:
            return None
        if script.parent.name.lower().endswith("_" + module):
            matches.append((stem, name))
    return matches[0] if len(matches) == 1 else None
