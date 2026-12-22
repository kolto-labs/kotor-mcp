"""Measure concentration of decompiled helpers by module without inferring provenance."""

from collections import defaultdict, Counter
from pathlib import Path
from math import comb
import re, hashlib, json, sys


if "LEX" not in globals():
    from nss_tokens import LEX, mask, functions


def tail(n, k, m, x):
    return sum(
        comb(k, i) * comb(n - k, m - i)
        for i in range(x, min(k, m) + 1)
        if 0 <= m - i <= n - k
    ) / comb(n, m)


def fingerprints(text):
    code = mask(text)
    # Keep literals, operators and global slot numbers. Canonicalize only subroutine labels.
    for name, sig, body, start in functions(code):
        if not re.fullmatch(r"sub\d+", name):
            continue
        begin = code.index("{", start) + 1
        raw = text[begin : begin + len(body)]
        labels = {}

        def normalize(m):
            token = m[0]
            if token.startswith("/"):
                return " "
            if re.fullmatch("sub[0-9]+", token):
                return labels.setdefault(token, "helper" + str(len(labels)))
            return token

        canonical = re.findall(r'"(?:\\.|[^"\\])*"|\w+|\S', LEX.sub(normalize, raw))
        key = hashlib.sha256(repr((sig, canonical)).encode()).hexdigest()
        yield (
            key,
            name,
            len(canonical),
            sorted(set(re.findall(r"\b(?!sub\d+\b)(\w+)\s*\(", body))),
        )


def analyze(root):
    # Restrict inference to remaining decompiler output. Count identical source
    # files once within each module so copied scripts cannot inflate support.
    seen = set()
    scanned = duplicates = unparsed = 0
    hosts = defaultdict(dict)
    sizes = Counter()
    info = {}
    for path in sorted(root.glob("*/*.nss")):
        if path.is_symlink() or path.parent.is_symlink():
            continue
        text = path.read_text("latin1")
        scanned += 1
        if not re.search(r"\bsub\d+\s*\(", text):
            continue
        helpers = list(fingerprints(text))
        if not helpers:
            unparsed += 1
            continue
        identity = (path.parent.name, hashlib.sha256(text.encode("latin1")).digest())
        if identity in seen:
            duplicates += 1
            continue
        seen.add(identity)
        module = path.parent.name
        sizes[module] += 1
        for key, name, length, calls in helpers:
            hosts[key][path.relative_to(root).as_posix()] = name
            info[key] = length, calls
    n = sum(sizes.values())
    tests = len(hosts) * len(sizes)
    rows = []
    for key, files in hosts.items():
        if len(files) < 3:
            continue
        for module, x in Counter(p.split("/")[0] for p in files).items():
            if x < 3:
                continue
            m = sizes[module]
            p = tail(n, len(files), m, x)
            if p * tests > 0.05:
                continue
            rows.append(
                dict(
                    module=module,
                    helper=key,
                    hosts=x,
                    module_size=m,
                    total_hosts=len(files),
                    population=n,
                    tests=tests,
                    adjusted_p=p * tests,
                    tokens=info[key][0],
                    calls=info[key][1],
                    lift=x * n / (m * len(files)),
                    examples=[
                        (f, h) for f, h in files.items() if f.split("/")[0] == module
                    ][:3],
                )
            )
    return dict(
        scanned=scanned,
        duplicates=duplicates,
        unparsed=unparsed,
        population=n,
        modules=len(sizes),
        tests=tests,
        candidates=sorted(
            rows, key=lambda r: (r["adjusted_p"], r["helper"], r["module"])
        ),
    )


if __name__ == "__main__":
    root = Path(sys.argv[1])
    if not root.is_dir():
        raise SystemExit("expected a Modules directory")
    print(json.dumps(analyze(root), sort_keys=True))
