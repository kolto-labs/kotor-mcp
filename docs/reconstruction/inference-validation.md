# Independent checks on first-pass include inference

At corpus revision `651f63b3101738e46596d063fba4b621f851e1cc`, the first
pass often identifies a dependency several levels below the include written
by a maintainer. **Treat matched headers as evidence for shared code.**
Even a full local byte match cannot identify the original include sequence.
The tables measure the leaf matcher in `includes.py`. The parent pass is measured separately below.

## Replay of historical edits

Search non-merge history for same-path modifications of vanilla NSS files
that change a line starting with an include directive. Exclude additions,
deletions and renames. Retain parent versions without directives whose child
has at least one. Group identical parent blobs within each game. Hold out
the affected paths from library selection, using only headers referenced by
other paths in the checkout. Replay the matcher on the parent bytes before
scoring against case-folded child directives. Resolve transitive imports
with checkout headers, which may have changed since the historical edit.

All 680 distinct parent blobs in this sample were K1. Two had inconsistent
community labels. The matcher abstained on 85 of the remaining 678. Of
593 proposals, 160 (27.0%) reproduced the recorded ordered directive list.

| Relationship to community edit | Parent blobs |
|---|---:|
| Same directives in the same order | 160 |
| Subset of direct names or changed order | 3 |
| All proposed names present, some only transitively | 371 |
| At least one name outside the dependency graph | 59 |

| Proposed header | Direct | Only transitive | Outside graph |
|---|---:|---:|---:|
| k_inc_debug | 54 | 20 | 6 |
| k_inc_gensupport | 0 | 336 | 43 |
| k_inc_utility | 267 | 226 | 14 |
| k_inc_walkways | 0 | 338 | 43 |

For example, the proposal for parent blob `006b8ac4` names utility,
gensupport and walkways. The edit uses `k_inc_kas`, which includes utility
and generic. Generic includes gensupport and walkways. A search for a parent
header must also account for any other declarations the parent introduces.

### Recovering parent headers

On the same 593 K1 parent blobs, requiring an ordered match of parent
storage, struct fields and imported children raised agreement with the
recorded ordered list from 160 (27.0%) to 393 (66.3%). Another 18 matched
a direct subset or differed in order, 123 required transitive dependencies
and 59 still fell outside the graph. The two conflicting labels and 85
abstentions are excluded from both rates. This evaluates the parent pass
against community edits. The later filters, wrapper and caller passes are
outside this comparison.

### Challenging the reference labels

For the 59 proposals outside the recorded dependency graph, compile the
parent, the proposed replacement and the community edit separately using
the same provisional K1 routine table, compiler without optimization and
checkout scripts.bif headers. Compare the complete NCS outputs in memory.

| Comparison to parent build | Identical | Different | Could not compare |
|---|---:|---:|---:|
| First-pass proposal | 57 | 0 | 2 |
| Historical edit | 0 | 48 | 11 |

For `k_plev_carthatk.nss`, parent blob `03a0a9f6` produces 3,687 bytes and
edited blob `b8d1f279` produces 1,291. The edit keeps utility and drops a
large global block. Other source changes accompany the edits, so this
experiment does not isolate an individual directive as the cause. The
59 disagreements cannot be counted as known false positives. A parent may
itself contain decompiler errors. Neither build is a retail target.

## Independent check against the current diagnostic inventory

Group by game and SHA-256 of the local baseline NCS. Look for a source
with a proposed include and a separate source with observed directives
in the same group. Keep one vote per digest. The grouping uses the hashes
in the inventory, without performing an additional binary verification.

| Observation | K1 | TSL Vanilla |
|---|---:|---:|
| Candidate groups with local baseline | 2,239 | 680 |
| Also contain a source with directives | 116 | 30 |
| Multiple competing sequences, excluded | 6 | 1 |
| Same ordered directives | 12 | 0 |
| Direct subset or changed order | 31 | 24 |
| Requires transitive imports | 67 | 5 |
| Outside dependency graph | 0 | 0 |

All 139 unambiguous comparisons fit the peer's transitive dependencies.
Only 12 reproduce the peer's ordered directives. Equal local output can arise
from unrelated scripts, and highly repeated source families can skew this
sample. Neither experiment estimates historical precision or proves
authenticity. Missing labels and unsupported headers remain unresolved.

## Reproduce

Use a clean checkout with full Git history. Run the [diagnostic build](README.md)
first. This check used the corrected inventory SHA-256
`ea37d9b742e7efe5d03c29487e2466aadff3975b7fbafab0e7c04e4450a8e86f`.
From kotor-mcp run

```sh
python3 scripts/reconstruction/validate_inference.py \
  ../kotor-decompiled-scripts /tmp/probe \
  --compiler ../odynsscomp/target/release/odynsscomp \
  --k1-table /tmp/recovered/K1/nwscript.nss
```

Omit both options to skip the disputed builds. The program prints sorted
JSON, including one parent blob ID per observed outcome. Inspect parent
bytes with `git -C ../kotor-decompiled-scripts cat-file blob 03a0a9f6`.
