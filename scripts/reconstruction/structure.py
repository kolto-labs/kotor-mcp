"""Source evidence for NWScript reconstruction. Offsets use latin-1 byte views.

These are lexical observations and name hypotheses. Only compilation against
the target can validate the result of applying any proposed transformation.
"""

import hashlib
import re
from collections import Counter
from functools import lru_cache
from typing import Iterator, NamedTuple


class Token(NamedTuple):
    text: str
    start: int
    end: int


class Function(NamedTuple):
    """Token indices from the return type to just past the closing brace."""

    name: str
    start: int
    body: int
    end: int


# Match odynsscomp's lexer.rs. Quotes always end strings (even after a
# backslash), nonprinting/non-ASCII bytes outside strings are whitespace.
# Keep the original spellings, including punctuation in directives.
_LEX = re.compile(
    r'(?P<space>[^!-~]+)|(?P<comment>//[^\r\n]*|/\*.*?(?:\*/|\Z))'
    r'|"[^"\r\n]*"?|[A-Za-z_]\w*|0[xX][0-9a-fA-F]+|\d+(?:\.\d*)?[fF]?'
    r'|>>>?=?|<<=?|\+\+|--|&&|\|\||[=<>!*/+%&|^-]=|.',
    re.ASCII | re.DOTALL,
)
_WORD = re.compile(r'[A-Za-z_]\w*', re.ASCII)
_PLACEHOLDER = re.compile(
    r'(?:(?P<function>sub)|(?P<struct_type>structtype)|'
    r'(?:int|string|object|float|effect|event|location|talent|vector|struct)'
    r'(?:(?P<global>GLOB_)|(?P<parameter>Param))?)[0-9]+'
)


@lru_cache(maxsize=8192)
def placeholder(name: str) -> str | None:
    """Classify name patterns, not bindings. 'local' includes struct fields."""
    match = _PLACEHOLDER.fullmatch(name)
    return (match.lastgroup or 'local') if match else None


def tokens(source: str) -> Iterator[Token]:
    for match in _LEX.finditer(source):
        if match.lastgroup is None:
            yield Token(match[0], match.start(), match.end())


def functions(tokens: list[Token]) -> Iterator[Function]:
    """Find complete top-level definitions, skipping structs and prototypes."""
    depth = 0
    for i, token in enumerate(tokens):
        if token.text == '{':
            if depth == 0:
                body = i
            depth += 1
        elif token.text == '}':
            if depth == 0:
                return
            depth -= 1
            if depth or body < 4 or tokens[body - 1].text != ')':
                continue
            parens = 1
            j = body - 2
            while j >= 2 and parens:
                text = tokens[j].text
                if text in (';', '{', '}'):
                    break
                parens += (text == ')') - (text == '(')
                j -= 1
            if parens or not _WORD.fullmatch(tokens[j].text):
                continue
            if not _WORD.fullmatch(tokens[j - 1].text):
                continue
            start = j - 2 if j >= 2 and tokens[j - 2].text == 'struct' else j - 1
            yield Function(tokens[j].text, start, body, i + 1)


_TYPES = {'object', 'float', 'int', 'string', 'event', 'effect', 'location',
          'talent', 'vector', 'OBJECT_ID', 'INT'}
_OPEN = {'(': ')', '[': ']', '{': '}'}
_CLOSE = set(_OPEN.values())
_HEADERS = {'// Globals': 'globals_banner', '// Prototypes': 'prototypes_banner'}


def _calls(words: list[str], fn: Function, *, unknown=False):
    """Local declarations initialized solely by a direct function call."""
    for i in range(fn.body + 1, fn.end - 6):
        if (words[i] != 'unknown' if unknown else words[i] not in _TYPES):
            continue
        if words[i + 2] != '=' or words[i + 4] != '(':
            continue
        name = words[i + 1]
        if not _WORD.fullmatch(name) or not _WORD.fullmatch(words[i + 3]):
            continue
        depth = 1
        for j in range(i + 5, fn.end):
            word = words[j]
            if word in (';', '{', '}'):
                break
            depth += (word == '(') - (word == ')')
            if depth == 0:
                if words[j + 1] == ';':
                    key = (words[i], *words[i + 3:j + 1])
                    if unknown or not any(map(placeholder, key)):
                        yield i + 1, key
                break


def _hash(source: str) -> str:
    return hashlib.sha256(source.encode('latin-1')).hexdigest()


def learn(sources):
    """Index observed names in a single release, deduplicating identical files.

    Names can come from earlier reconstruction work. This corpus is not a
    ground truth training set. Keep conflicting spellings to allow abstention.
    """
    evidence = {}
    seen = set()
    for source in sources:
        digest = _hash(source)
        if digest in seen:
            continue
        seen.add(digest)
        items = list(tokens(source))
        words = [t.text for t in items]
        for fn in functions(items):
            for i, key in _calls(words, fn):
                if not placeholder(words[i]):
                    evidence.setdefault(key, {}).setdefault(words[i], set()).add(digest)
    return evidence


def _suggestions(items, words, funcs, evidence, digest):
    """Return hypotheses at declaration offsets only, never rename references."""
    for fn in funcs:
        proposals = []
        names = set(words[fn.start:fn.end])
        for i, key in _calls(words, fn):
            if placeholder(words[i]) != 'local':
                continue
            spellings = evidence.get(key, {})
            if len(spellings) != 1:
                continue
            name, hashes = next(iter(spellings.items()))
            supporting = hashes - {digest}
            if len(supporting) >= 2 and name not in names:
                proposals.append(dict(name=words[i], start=items[i].start,
                                      end=items[i].end, suggested=name,
                                      support=len(supporting),
                                      example_sha256=min(supporting)))
        counts = Counter(row['suggested'] for row in proposals)
        for row in proposals:
            if counts[row['suggested']] == 1:
                yield row


def analyze(source: str, evidence=None) -> dict:
    """Report syntactic evidence. Flags are review cues, not verdicts."""
    flags = set()
    items = []
    for match in _LEX.finditer(source):
        if match.lastgroup is None:
            items.append(Token(match[0], match.start(), match.end()))
        elif match.lastgroup == 'comment':
            if match[0].startswith('/*') and not match[0][2:].endswith('*/'):
                flags.add('unterminated_comment')
            if match[0].rstrip() in _HEADERS:
                flags.add(_HEADERS[match[0].rstrip()])
    words = [t.text for t in items]
    funcs = list(functions(items))
    entries = [f.name for f in funcs if f.name in ('main', 'StartingConditional')]
    includes = []
    placeholders = Counter()
    stack = []
    depth = 0
    for i, word in enumerate(words):
        kind = placeholder(word)
        if kind:
            placeholders[kind] += 1
        if word in _OPEN:
            stack.append(_OPEN[word])
            depth += word == '{'
            if depth > 10:
                flags.add('deep_nesting')
        elif word in _CLOSE:
            if not stack or stack.pop() != word:
                flags.add('unbalanced_delimiters')
            depth -= word == '}'
        elif word.startswith('"') and not word[1:].endswith('"'):
            flags.add('unterminated_string')
        elif word == '#' and words[i + 1:i + 2] == ['include']:
            if i + 2 < len(words) and re.fullmatch(r'"[^"]+"', words[i + 2]):
                includes.append(words[i + 2][1:-1])
            else:
                flags.add('malformed_include')
        elif word in ('if', 'while') and i + 3 < len(words):
            if words[i + 1] == '(' and words[i + 2] in ('0', '1', 'TRUE', 'FALSE') and words[i + 3] == ')':
                flags.add('literal_condition')
    if stack:
        flags.add('unbalanced_delimiters')
    if not entries:
        flags.add('no_entrypoint')
    if len(entries) > 1:
        flags.add('multiple_entrypoints')
    if not items:
        flags.add('empty_translation_unit')
    suggestions = []
    if evidence and placeholders['local'] and not flags.intersection(
            {'unterminated_string', 'unterminated_comment', 'unbalanced_delimiters'}):
        suggestions = list(_suggestions(items, words, funcs, evidence, _hash(source)))
    return dict(entrypoints=entries, includes=includes, function_count=len(funcs),
                placeholders=dict(placeholders), flags=sorted(flags), suggestions=suggestions)


@lru_cache(maxsize=4)
def _returns(table: bytes):
    """Unique engine routine return types observed in nwscript.nss."""
    words = [t.text for t in tokens(table.decode('latin-1'))]
    types = {}
    for i, word in enumerate(words[:-2]):
        if words[i+2] == '(' and _WORD.fullmatch(words[i+1]) and _WORD.fullmatch(word):
            types.setdefault(words[i+1], set()).add(word)
    return {name: next(iter(kinds)) for name, kinds in types.items()
            if len(kinds) == 1 and kinds <= _TYPES}


def _tag_suffixes(items, words, fn):
    """Find tag-derived suffix punctuation ignored by odynsscomp scan_punct.

    Only remove the exact tag suffix from identifier tokens already lexed as
    the prefix. Exclude mixed spellings and avoid merging adjacent tokens.
    """
    for i in range(fn.body + 1, fn.end - 6):
        if words[i] != 'object' or not _WORD.fullmatch(words[i+1]):
            continue
        prefix = words[i+1]
        j = i + 2
        while words[j] in ('@', '$'):
            j += 1
        suffix = ''.join(words[i+2:j])
        if not suffix or words[j:j+4] != ['=', 'GetObjectByTag', '(', '"' + suffix + '"']:
            continue
        if words[fn.start:fn.end].count(prefix) < 2 or prefix in words[:i]:
            continue
        edits = []
        for k in range(i + 1, fn.end):
            if words[k] != prefix:
                continue
            end = k + len(suffix)
            if (words[k+1:end+1] != list(suffix) or words[k-1] in ('.', 'struct')
                    or items[end].end - items[k].end != len(suffix)
                    or words[end+1] not in (',', ')', ';', '==', '!=', '=')
                    or (k != i + 1 and words[k-1] in _TYPES)):
                break
            edits.append(dict(rule='ignored_tag_suffix', start=items[k].end,
                              end=items[end].end, before=suffix, after='', prefix=prefix))
        else:
            yield from edits


def repair(data: bytes, table: bytes) -> tuple[bytes, list[dict]]:
    """Propose byte-local edits. All offsets refer to the incoming source."""
    if b'unknown' not in data and not re.search(rb'[@$]', data):
        return data, []
    items = list(tokens(data.decode('latin-1')))
    words = [t.text for t in items]
    edits = []
    for fn in functions(items):
        if 'unknown' in words[fn.body:fn.end]:
            for i, key in _calls(words, fn, unknown=True):
                if not re.fullmatch(r'unknown[0-9]+', words[i]):
                    continue
                result = _returns(table).get(key[1])
                if result:
                    edits.append(dict(rule='routine_return_type', start=items[i-1].start,
                                      end=items[i-1].end, before='unknown', after=result,
                                      routine=key[1], table_sha256=hashlib.sha256(table).hexdigest()))
        edits.extend(_tag_suffixes(items, words, fn))
    edits.sort(key=lambda e: e['start'])
    for edit in reversed(edits):
        data = data[:edit['start']] + edit['after'].encode('ascii') + data[edit['end']:]
    return data, edits
