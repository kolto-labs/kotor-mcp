# Incremental NWScript reconstruction

Start with [the frozen input workflow](recovery.md). The reference is the unmodified physical NSS path compiled under the same game, table, compiler and include search rules. A match says nothing about a different retail NCS. Do not merge TSLRCM and vanilla evidence.

## Fast recognition

* The pinned kotor-ncs library fingerprints ordered calls over strongly connected components, preserving recursive topology, deferred regions and global alias relationships. The in-memory reverse maps return candidate lists. Equal digests can collide. Even an exact structural hit must survive a complete byte comparison.
* Each kq batch shares the prepared include graph. The prefix solver memoizes declaration offset and dependency bitsets, expands a header once and rejects ambiguous optima. The search budget bounds pathological inputs. A budget rejection or an incomplete library can leave code inline.
* The directory JSON report includes `global_sequences`. A generalized suffix array and LCP scan discover maximal repeats across distinct layouts, with a minimum of four slots and two layouts. Identical layouts vote once. An Aho–Corasick automaton finds occurrences and weighted interval scheduling selects nonoverlapping runs. The score is covered slots minus the number of runs. A tie is explicit. Offsets are zero-based, end exclusive, with pattern IDs indexing the patterns array. These are leads only. Complex initializers and folded literals can lose information.
* The source pass groups complete call closures by their sets of consumers. A leaf shared by more callers than its parent can live in another header. Generated headers are ordered after prerequisites. Only observed literal-bound storage or referenced existing imports can supply external state. A compiler comparison is mandatory for every consumer.
* Small definitions require context. Identical module-local routines with multiple resource-shaped literals or a substantial co-occurring routine provide additional support. For isolated bodies the literal description-length test charges for the header, name, length prefix and consumer edits. Duplicate source hashes and repeated ResRefs cannot independently pay this cost. A saving does not establish authorship.
* A named storage variant must agree with the previous evidence, ordered imports, types and initializer tokens. A different consumer may reuse it only with the whole layout, already supplied dependencies and a unique matching helper body. Never change an observed initializer to make the newer header compile.
* A lexical alias requires matching area documentation, a unique name-fragment winner and a rare match among distinct module names. The frequency bound is an empirical negative control. It does not imply a 99% posterior probability. Unresolved synonyms keep neutral names or stay inline.

Index lookup is expected constant time only for an already computed key, excluding candidate enumeration. Hashing inputs, reading dependencies and comparing outputs are linear in the relevant bytes. Prefix doubling costs O(n log² n) time and O(n) storage. Automaton matching is linear in input plus matches under expected hash costs. The dependency-state search can still be exponential. No general semantic equivalence solver is assumed.

## Run the extension

From kotor-mcp after the combined step, while `$original` still holds a clean archive, build the current odynsscomp CLI and verifier examples. Use the same verifier and compile context as the input run. Leave the compiler artifact cache disabled for independent verification.

```sh
unset KQ_RECONSTRUCT_CACHE
export KQ_COMPILER_SESSION=1
python3 scripts/reconstruction/resolve.py --overlap --expand --kq target/release/kq \
  "$original" "$run/report" "$run/output" "$run/expanded"
PYTHONHASHSEED=399 python3 scripts/reconstruction/resolve.py --overlap --expand --kq target/release/kq \
  "$original" "$run/report" "$run/expanded" "$run/fixed-expanded"
diff -qr "$run/expanded" "$run/fixed-expanded"
unset KQ_COMPILER_SESSION
python3 scripts/reconstruction/apply_recovery.py "$src" "$run/report" "$run/expanded" \
  --previous "$run/output" --apply
python3 scripts/reconstruction/verify_checkout.py "$src" --original "$original" \
  --inventory "$run/report/inventory.jsonl.gz"
python3 scripts/reconstruction/progress.py "$src" "$run/report" "$run/expanded" "$run/updated"
python3 scripts/reconstruction/usage.py "$src" "$run/report" "$run/expanded" "$run/updated" \
  --database "$run/catalog.sqlite"
python3 scripts/reconstruction/outcomes.py "$run/progress/inline-families.tsv" \
  "$run/expanded/resolution.tsv" "$run/updated/outcomes.tsv"
python3 scripts/reconstruction/quarantine.py "$original" "$run/report" "$run/output" "$run/probes"
```

If the compiler, verifier, dependency pin or earlier stages change, regenerate the input reports. The historical combined snapshot is a measurement baseline. Starting again with a newer matcher can move some discoveries to an earlier stage. Never promote a successful type-repair control from the probes tree into the verified tree. There is no byte target for an unbuildable source in this study.

## Caches and reproducibility

`KQ_COMPILER_SESSION=1` requires odynsscomp with the versioned session protocol. Session workers keep the game table loaded. Each request rereads source and includes. `KQ_RECONSTRUCT_CACHE=/private/directory` enables persistent successful artifacts only. Use a trusted directory outside the corpus. The key binds source bytes and filename, compiler, game, session mode, engine table, ordered roots and transitive header contents. Unusual names fall back to complete include trees. Keep inputs immutable during a run. Cache integrity checks do not authenticate an untrusted writer. A cache hit reuses a previous result and cannot serve as a fresh independent build. Neither environment option is required. CLI/MCP analysis still works with ordinary single-shot compilation.

The optional SQLite catalog stores syntax facts by source SHA-256, ordered and inherited bindings, reverse consumer bitsets, local NCS hashes for edited scripts and rule evidence. A refresh rescans paths to catch added shadows, reuses unchanged syntax facts and reports affected entry points. It does not skip final verification. A SQL lookup for a function fingerprint is as follows.

```sql
SELECT s.path, f.name FROM sources s JOIN functions f USING(digest)
WHERE f.graph = ? ORDER BY s.path, f.ordinal;
```

Use the supplied `benchmark.py` on Linux to measure each release CLI. Give each run a new output directory and use the same clean archive, tables and worker count. Run cold and warm measurements with the same cache path. The cache directory must be new for the cold run.

```sh
python3 scripts/reconstruction/benchmark.py "$original" /tmp/recovered "$previous_kq" "$previous_compiler" "$run/before"
for mode in cold warm; do
  python3 scripts/reconstruction/benchmark.py "$original" /tmp/recovered target/release/kq \
    ../odynsscomp/target/release/odynsscomp "$run/$mode" --session --cache "$run/artifacts"
done
```

The harness measures CLI analysis, including index construction, source loading, compilation and report writing. It records failures separately. The frozen source pass, independent verifier, and quarantine probes are separate workloads. Wall and child CPU time, binary hashes, report hashes and coverage are in `measurement.jsonl`.

## Measured results

The [raw measurements](measurements) use archive `651f63b3101738e46596d063fba4b621f851e1cc` on Linux with four Rayon workers. This comparison supplies both TSL runs with the same supplemental headers, unlike the [earlier replay](strategy-comparison.md). Each row covers 13,112 K1, 5,065 TSL vanilla and 5,141 TSLRCM paths. The mod runs independently. All values are seconds.

| Release CLI | K1 | TSL | Mod | Total wall | Child CPU | Changed proposals | Failed baselines |
|---|---:|---:|---:|---:|---:|---:|---:|
| Supplied patches | 63.07 | 36.51 | 51.76 | 151.34 | 455.66 | 11,134 | 31 |
| Previous combined | 219.72 | 84.88 | 115.03 | 419.63 | 761.00 | 7,692 | 30 |
| Indexed, cold | 78.12 | 31.24 | 31.82 | 141.17 | 185.50 | 7,692 | 30 |
| Indexed, warm | 30.64 | 11.00 | 11.33 | 52.96 | 151.89 | 7,692 | 30 |

One run per configuration on a shared host. Concurrent builds and verification changed CPU availability. These timings compare whole CLI configurations, including the session compiler in the last two rows. They cannot isolate any single algorithm. Policies differ, especially for identifier changes and include lookup. The earlier combined and indexed runs agreed on all 23,266 baseline hashes. All three cold reports matched their warm reports byte for byte. A CLI proposal count does not measure historical accuracy or changes accepted by the separate source pipeline.

### Frozen source pipeline

The vanilla input contains 18,177 paths, including 22 headers and 21 entry points that fail before editing. Rebuilding both trees independently produced **18,134 equal NCS pairs**, including all 4,317 changed entry points. 4,296 gained imports. The checkout uses 112 generated headers. A repeated expansion with a different Python hash seed produced identical output trees. Applying twice wrote zero files on the second pass. An unchanged catalog refresh invalidated zero entry points.

```text
203 original groups, 1,462 helper occurrences
├── 103 fully moved
├──   3 partially moved
├──  96 entirely in unbuildable inputs
└──   1 mixed group kept inline
        1,076 moved + 379 blocked + 7 ambiguous = 1,462
```

A fresh census reports 98 groups across eight scripts. Its grouping changes as callers move. Use the frozen ledger for longitudinal counts. The four failing TSL consumers pass 12 paired probes after hypothesizing object parameters. That change has no buildable baseline, so those inputs remain untouched.

Run the following against the same frozen input and previous group ledger to test one substitution at a time.

```sh
python3 scripts/reconstruction/counterfactuals.py "$original" "$run/report" \
  "$run/progress/inline-families.tsv" "$run/expanded" "$run/updated/counterfactuals.tsv"
```

Of 49 substitutions for the seven retained buildable occurrences, 35 gave the same bytes and 14 diverged. Every occurrence allowed at least two visible alternatives. For example, both GetBanthaLuredLocal and GetFailedFixLocal compile identically for the same call site. A related script makes the first plausible, but the area annotation refers to another module. The probes do not establish that substitutions can be combined. In particular, merging two identical functions into one can change the call graph.

The helper-alternatives.tsv file lists game-wide typed body candidates, including definitions outside a caller's visible imports. Among 176 generated functions, 18 have multiple candidates, 30 have one, 127 have none and one signature was unsupported. One body has 42 possible names. Synthetic headers factor shared code even when original symbols may have been distinct. Names inferred from module fragments compete among reachable definitions first. Never treat a generated filename, a body match or an inferred name as a recovered historical identity.
