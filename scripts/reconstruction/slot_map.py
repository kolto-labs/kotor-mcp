"""Locate repeated, ordered global storage in a same-game NSS corpus."""

import argparse
from collections import defaultdict
from html import escape
from itertools import groupby
import json
from pathlib import Path

from artifacts import scope, sha
from flattened import _expand, _key
import parents
from structure import tokens
from verify import GLOBALS


def declarations(data):
    ts = list(tokens(data.decode("latin1")))
    slots = parents._slots(ts, False)
    # Directives are barriers. Don't join declarations across an unknown import.
    return slots, ts


def runs(target, peer, minimum):
    """All maximal equal contiguous intervals, including shifts and repeated values."""
    starts = defaultdict(list)
    for i, value in enumerate(target):
        if value[0] != "#":
            starts[value].append(i)
    for j, value in enumerate(peer):
        for i in starts.get(value, ()):
            if i and j and target[i-1] == peer[j-1] and target[i-1][0] != "#":
                continue
            size = 1
            while (size < min(len(target)-i, len(peer)-j) and target[i+size][0] != "#"
                   and target[i+size] == peer[j+size]):
                size += 1
            if size >= minimum:
                yield i, j, size


def match(target, library):
    hits = {}
    for stem in sorted(library):
        layout = _expand(stem, library, set())
        if layout and tuple(_key(s, {}) for _, s in layout) == target:
            hits[stem] = layout
    return hits


def scan(root, path, spec, minimum):
    game = scope(path)
    if game not in GLOBALS or minimum < 1:
        raise ValueError("Expected a vanilla path and positive minimum run")
    data = (root/path).read_bytes()
    slots, ts = declarations(data)
    if not slots or any(s.kind == "#" for s in slots):
        raise ValueError("Expected an expanded declaration block in the selected script")
    target = tuple(_key(s, {}) for s in slots)
    library = {}
    for folder in [root/GLOBALS[game], *map(Path, spec.get("includes", []))]:
        for file in sorted(folder.glob("*.nss")):
            raw = file.read_bytes()
            if b"GLOB_" not in raw:
                library.setdefault(file.stem.lower(), parents._template(raw))
    hits = match(target, library)
    # Distinct direct imports can inherit the same declarations.
    layout = []
    for i in range(len(slots)):
        claims = {(parts[i][0], parts[i][1].name): parts[i] for parts in hits.values()}
        layout.append(next(iter(claims.values())) if len(claims) == 1 else ("", None))
    witnesses = []
    scanned = 0
    for file in sorted((root/game).rglob("*.nss")):
        name = str(file.relative_to(root))
        if name == path:
            continue
        scanned += 1
        raw = file.read_bytes()
        if b"GLOB_" not in raw:
            continue
        peer, _ = declarations(raw)
        for i, j, size in runs(target, tuple(_key(s, {}) for s in peer), minimum):
            witnesses.append(dict(path=name, sha256=sha(raw), start=i+1, length=size,
                                  first=peer[j].name, last=peer[j+size-1].name))
    rows = []
    for i, (slot, (owner, field)) in enumerate(zip(slots, layout), 1):
        lines = [data.count(b"\n", 0, t.start)+1 for t in ts[slots[-1].end:] if t.text == slot.name]
        rows.append(dict(position=i, original=slot.name, kind=slot.kind, value="".join(slot.value),
                         owner=owner, proposed=field.name if field else "", uses=lines))
    return dict(path=path, sha256=sha(data), scanned=scanned, minimum=minimum,
                candidates=sorted(hits), slots=rows, witnesses=witnesses)


def support(report, first, last):
    return {x["path"]: x for x in report["witnesses"]
            if x["start"] <= first and x["start"] + x["length"] > last}


def page(report):
    slots = report["slots"]
    total = len(slots)
    matches = support(report, 1, total)
    parts = ['''<!doctype html><html lang=en><meta charset=utf-8>
<meta name=viewport content="width=device-width, initial-scale=1">
<title>NWScript global storage map</title>
<style>
body{font:16px/1.5 system-ui;color:#163345;max-width:1050px;margin:3em auto;padding:0 3%}
h1,h2{line-height:1.2} h1{font-size:2.2em} h2{margin-top:2em}
a{color:inherit} .map{display:flex;height:54px} .map a{border-right:2px solid white}
table{width:100%;border-collapse:collapse;text-align:left;font:14px/1.5 monospace}
td,th{padding:.5em;border-bottom:1px solid #dae3eb}tr:target,tr:hover{background:#fff3cb}
div{overflow:auto}small{overflow-wrap:anywhere}summary{cursor:pointer}
</style>''', '<h1>', escape(Path(report["path"]).name), ' · Global storage</h1>',
             f'<p>{total} declarations in source order. <b>{len(matches):,}</b> of {report["scanned"]:,} other files '
             'contain this entire sequence at some offset. Names are ignored. Types, values and order must agree.</p>',
             '<p>Complete matching header layouts: ', escape(', '.join(report["candidates"]) or 'none'),
             '. Counts include copies. A storage match alone cannot prove who wrote a declaration.</p>',
             '<div class=map>']
    groups = [(owner, list(items)) for owner, items in groupby(slots, lambda x: x["owner"])]
    colors = ['#14647b', '#d78039', '#694da1', '#287762']
    legend = []
    for index, (owner, group) in enumerate(groups):
        start, end = group[0]["position"], group[-1]["position"]
        color = colors[index % len(colors)]
        peers = support(report, start, end)
        parts.append(f'<a href="#s{start}" aria-label="{escape(owner)}" style="flex:{len(group)};background:{color}"></a>')
        legend.append(f'<tr><td style="border-left:8px solid {color}"><a href="#s{start}">{start}–{end}</a></td>'
                      f'<td>{escape(owner) or "Unassigned"}</td><td>{len(group)}</td><td>{len(peers)}</td>'
                      f'<td>{len({x["sha256"] for x in peers.values()})}</td></tr>')
    parts.extend(['</div><table><tr><th>Positions</th><th>Declared in</th><th>Slots</th>'
                  '<th>Other paths</th><th>Distinct sources</th></tr>', *legend, '</table>',
                  '<h2>Follow each declaration</h2><p>Positions count all types together. The decompiler numbers each '
                  'type separately. Uses are line numbers after the block. A dash means no direct reference.</p>'
                  '<div><table><tr><th>Position</th><th>Decompiler</th><th>Value</th><th>Header</th>'
                  '<th>Candidate spelling</th><th>Uses</th></tr>'])
    for r in slots:
        values = [r["position"], r["original"], r["value"] or "unset", r["owner"], r["proposed"],
                  ", ".join(map(str, r["uses"])) or "—"]
        parts.append(f'<tr id=s{r["position"]}>' + ''.join(f'<td>{escape(str(v))}</td>' for v in values) + '</tr>')
    parts.append('</table></div><h2>Other scripts</h2><details><summary>Full matches and their offsets</summary><ol>')
    for name, x in sorted(matches.items()):
        parts.append(f'<li>{escape(name)} · {escape(x["first"])} through {escape(x["last"])}</li>')
    parts.append('</ol></details><p><small>Input SHA-256 ' + report["sha256"] + '</small></p></html>')
    return ''.join(parts)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("script")
    parser.add_argument("output", type=Path)
    parser.add_argument("--minimum", type=int, default=4)
    parser.add_argument("--config", type=Path, default=Path("docs/reconstruction/diagnostic.json"))
    args = parser.parse_args()
    spec = json.loads(args.config.read_bytes())[scope(args.script)]
    result = scan(args.corpus, args.script, spec, args.minimum)
    args.output.with_suffix(".html").write_text(page(result), encoding="utf-8")
    args.output.with_suffix(".json").write_text(json.dumps(result, sort_keys=True) + "\n")
