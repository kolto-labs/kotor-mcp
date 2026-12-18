"""Infer local name conventions from one release of NSS, without editing it.

Each distinct function shape votes once per (type, initializer callee, name).
Conflicting names still vote, even in identical shapes. The score is a
Laplace-smoothed frequency, not a probability of historical authenticity.
Cross-validation tests prediction of *observed* spellings with all functions
of each shape assigned to the same fold. It does not validate bytecode.
"""

import hashlib
import re
from collections import Counter, defaultdict

if __package__:
    from .structure import functions, placeholder, tokens
else:
    from structure import functions, placeholder, tokens


_TYPE = {"int", "object", "string", "float", "location", "vector", "talent",
         "effect", "event"}
_NAME = re.compile(r"[A-Za-z_]\w*", re.ASCII)
_FOLDS = 5


def _bindings(words, fn):
    """Single declarators with a complete, non-placeholder call initializer."""
    for i in range(fn.body + 1, fn.end - 6):
        if words[i] not in _TYPE or words[i-1] not in ("{", ";", "}"):
            continue
        name, eq, callee, start = words[i+1:i+5]
        if (eq != "=" or start != "(" or placeholder(callee)
                or not _NAME.fullmatch(callee) or not _NAME.fullmatch(name)):
            continue
        depth = 1
        for j in range(i+5, fn.end):
            word = words[j]
            if word in (";", "{", "}"):
                break
            depth += (word == "(") - (word == ")")
            if depth == 0:
                if words[j+1] == ";":
                    yield i+1, words[i] + " " + callee
                break


def _features(words, fn, context):
    """Refine a binding by a literal lookup key or immediate branch on its value."""
    for i, key in _bindings(words, fn):
        if not context:
            yield i, key
            continue
        arg = words[i+4]
        if words[i+5] in {",", ")"} and (arg.isdecimal() or arg.startswith('"')):
            yield i, key + " argument " + arg
            continue
        if arg != ")" or i+7 >= fn.end or words[i+6] not in {"if", "switch"}:
            continue
        j = i+7
        while j < fn.end and words[j] in {"(", "!"}:
            j += 1
        if j < fn.end and words[j] == words[i]:
            yield i, key + " branch " + words[i+6]


def _shape(words, fn):
    """Mask variable and function-definition names, retaining API calls."""
    normal = []
    for i in range(fn.body, fn.end):
        w = words[i]
        if _NAME.fullmatch(w) and (words[i+1] != "(" or placeholder(w)):
            w = "_"
        normal.append(w)
    return hashlib.sha256("\0".join(normal).encode("latin1")).digest()


def _rules(votes):
    rules = {}
    for key, counts in sorted(votes.items()):
        if not counts:
            continue
        name, support = counts.most_common(1)[0]
        total = sum(counts.values())
        # >= 90% even after one pseudo-vote each for and against.
        if 10 * (support + 1) >= 9 * (total + 2):
            rules[key] = dict(name=name, support=support, total=total,
                              score=round((support + 1) / (total + 2), 6))
    return rules


def learn(sources, *, context=False):
    """Learn a JSON-serializable model from a mapping of paths to bytes."""
    groups = set()
    examples = {}
    counts = defaultdict(Counter)
    folds = [Counter() for _ in range(_FOLDS)]
    seen = set()
    for path, data in sorted(sources.items()):
        digest = hashlib.sha256(data).hexdigest()
        if digest in seen or b"=" not in data:
            continue
        seen.add(digest)
        items = list(tokens(data.decode("latin1")))
        words = [t.text for t in items]
        for fn in functions(items):
            shape = None
            for i, key in _features(words, fn, context):
                name = words[i]
                if placeholder(name):
                    continue
                if shape is None:
                    shape = _shape(words, fn)
                observation = (shape, key, name)
                if observation in groups:
                    continue
                groups.add(observation)
                examples.setdefault((key, name), dict(path=str(path), sha256=digest,
                                                       offset=items[i].start))
                counts[key][name] += 1
                folds[int.from_bytes(shape, "big") % _FOLDS][key, name] += 1

    holdout = dict(folds=_FOLDS, observations=len(groups), predicted=0, correct=0)
    for fold in folds:
        training = {key: votes.copy() for key, votes in counts.items()}
        for (key, name), n in fold.items():
            training[key][name] -= n
        rules = _rules(training)
        for (key, name), n in fold.items():
            if key in rules:
                holdout["predicted"] += n
                if name == rules[key]["name"]:
                    holdout["correct"] += n

    rules = _rules(counts)
    for key, rule in rules.items():
        rule["example"] = examples[key, rule["name"]]
    model = dict(rules=rules, holdout=holdout)
    if context:
        model["context"] = True
    return model


def _scope(words, decl, refs):
    """Restrict all references to one unambiguous local declaration."""
    if refs[0] != decl or len(refs) < 2 or refs[1] < words.index(";", decl):
        return False
    # No struct fields, other declarations (including comma lists), calls,
    # or occurrences beyond the declaring block.
    depth = 0
    parens = []
    for i in range(decl + 1, refs[-1] + 1):
        w = words[i]
        depth += (w == "{") - (w == "}")
        if w == "(":
            parens.append(words[i-1])
        elif w == ")":
            if not parens:
                return False
            parens.pop()
        if depth < 0:
            return False
        if w == words[decl]:
            prev = words[i-1]
            if (prev == "." or _NAME.fullmatch(prev) and prev != "return"
                    or prev == "," and (not parens or parens[-1] == "for")
                    or words[i+1] == "("):
                return False
    return True


def recover(data: bytes, model) -> tuple[bytes, list[dict]]:
    """Propose local renames. Offsets cover the declaration and all uses."""
    if not model["rules"] or not re.search(rb"\b(?:int|object|float|string|effect|event|location|vector|talent)\d+\b", data):
        return data, []
    items = list(tokens(data.decode("latin1")))
    words = [t.text for t in items]
    edits, report = [], []
    funcs = list(functions(items))
    globals_seen = set()
    last = 0
    for fn in funcs:
        globals_seen.update(words[last:fn.start])
        globals_seen.add(fn.name)
        last = fn.end
    globals_seen.update(words[last:])
    for fn in funcs:
        candidates = [(i, key) for i, key in _features(words, fn, model.get("context"))
                      if key in model["rules"] and placeholder(words[i]) == "local"]
        if not candidates:
            continue
        # The innermost closing brace bounds the lifetime of a declaration.
        closing = {}
        stack = [fn.end]
        for i in range(fn.end - 1, fn.start - 1, -1):
            if words[i] == "}":
                stack.append(i)
            closing[i] = stack[-1]
            if words[i] == "{":
                stack.pop()
        index = defaultdict(list)
        for i in range(fn.start, fn.end):
            index[words[i]].append(i)
        proposals = []
        for i, key in candidates:
            rule = model["rules"][key]
            old = words[i]
            if not old.startswith(words[i-1]):
                continue
            new = rule["name"]
            refs = index[old]
            if new in globals_seen or not _scope(words, i, refs):
                continue
            if any(j <= closing[i] and closing[j] >= i for j in index[new]):
                continue
            if not _NAME.fullmatch(new) or placeholder(new):
                raise ValueError("Invalid inferred identifier")
            proposals.append((key, old, new, refs))
        for key, old, new, refs in proposals:
            i = refs[0]
            if any(target == new and other[0] != i and other[0] <= closing[i]
                   and closing[other[0]] >= i for _, _, target, other in proposals):
                continue
            edits.extend((items[i].start, items[i].end, new.encode("ascii")) for i in refs)
            report.append(dict(rule="context_local" if model.get("context") else "inferred_local",
                               function=fn.name, feature=key,
                               before=old, after=new, offsets=[items[i].start for i in refs],
                               evidence=model["rules"][key]))
    for start, end, replacement in sorted(edits, reverse=True):
        data = data[:start] + replacement + data[end:]
    return data, report
