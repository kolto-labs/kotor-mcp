import re

LEX = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*[\s\S]*?\*/|\b\w+\b')
HEADER = re.compile(r"(?m)^\s*(\w+)\s+(\w+)\s*\(([^;{}()]*)\)\s*\{")
CALL = re.compile(r"\b(\w+)\s*\(")
GLOBAL = re.compile(r"(?m)^[ \t]*int\s+(\w+)\s*=\s*\(?(-?\d+)\)?\s*;")


def mask(s):
    return LEX.sub(lambda m: " " * len(m[0]) if m[0][0] in '/"' else m[0], s)


def functions(s):
    for m in HEADER.finditer(s):
        depth = 1
        for b in re.finditer("[{}]", s[m.end() :]):
            depth += 1 if b[0] == "{" else -1
            if not depth:
                yield (
                    m[2],
                    (
                        m[1],
                        tuple(
                            a.strip().split()[0] for a in m[3].split(",") if a.strip()
                        ),
                    ),
                    s[m.end() : m.end() + b.start()],
                    m.start(),
                )
                break
