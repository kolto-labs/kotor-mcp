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
