# Reconstruct and verify NWScript

[Source history](history.md) · [Compiler calibration](compiler.md) · [Baseline findings](results.md) · [Corpus reconstruction](recovery.md) · [Historical validation](inference-validation.md)

Use Python 3.10+ and stable Rust. Commands below start in kotor-mcp with sibling
odynsscomp and kotor-decompiled-scripts checkouts. Use the companion changes
to odynsscomp for the syntax scanner and corrected include resolution.

```sh
cargo build --workspace --locked
(cd ../odynsscomp && cargo build --release --workspace --locked &&
 cargo build --release --locked -p odynsscomp --examples)
python3 -m unittest discover -s scripts/reconstruction
src=../kotor-decompiled-scripts
revision=$(git -C "$src" rev-parse HEAD)
scanner=../odynsscomp/target/release/examples/scan_syntax
python3 scripts/reconstruction/batch.py "$src" /tmp/census \
  --revision "$revision" --scanner "$scanner"
```

## Diagnostic run without game data

The following uses provisional declarations from PyKotor. The generator
verifies a pinned package digest and reads literal metadata without executing
upstream code. The supplied TSL table has 876 entries, whereas the compiler's
external corpus test expects 877. Differences in table order, defaults and
constants can affect output. These builds establish no retail matches.

```sh
curl -fsSL https://files.pythonhosted.org/packages/fb/c3/d1bf25775dbfea41e10f500b2462076d154bb9ec18aca7209f8dddccc728/pykotor-2.3.12.tar.gz -o /tmp/pykotor.tar.gz
python3 scripts/reconstruction/provisional.py /tmp/pykotor.tar.gz /tmp/recovered
python3 scripts/reconstruction/batch.py "$src" /tmp/probe \
  --revision "$revision" --scanner "$scanner" \
  --config docs/reconstruction/diagnostic.json --candidates /tmp/probe/candidates
python3 scripts/reconstruction/audit.py "$src" /tmp/probe /tmp/probe/candidates \
  --config docs/reconstruction/diagnostic.json
python3 scripts/reconstruction/refine.py "$src" /tmp/probe docs/reconstruction/diagnostic.json
```

The audit checks path coverage, source and candidate digests, comparison
consistency, emitted directives and repeated lexical repairs. Pass explicit
table paths for this audit. To check determinism run the batch twice to
different output trees with identical binaries, then compare reports with
`cmp` and candidates with `diff -qr`.

The refinement step reopens every baseline compiler error after checking that
the source hashes and build context still match. It tests missing definitions
against checkout headers and direct parent includes. It also propagates an
explicit object constant through unary placeholder parameters passed directly
between helpers. Unknown or conflicting arguments block that propagation.
This is a restricted syntactic hypothesis, not a general type solver. Inspect
`trials.jsonl` and the SHA-256 named NSS files in `trials/`. An empty list
means no additional rule applied. Check the primary proposal as well.

## Compare against a specific release

Use one clean installation per game and run. Verify its distribution, platform,
patch, language and mod state independently. Record these details in a private
JSON config. Replace example values with observed evidence.

```json
{
  "K1": {
    "install": "/path/to/swkotor",
    "release": "Steam build ID and language",
    "platform": "Windows",
    "provenance": "Clean installation and archive hash record"
  }
}
```

Use `TSL/Vanilla` as the key for game two. The loader requires a unique chitin
`nwscript.nss` or an explicit `"table": "/path/to/stock/nwscript.nss"`. Use only
a trusted self-contained table. An optional `includes` array names ordered,
flat NSS directories from the same release. The compiler searches beside the
including file, then the script directory, the corpus game's global directory
and the supplied roots. Supplemental sources do not overwrite corpus files.
A shipped NSS is also recompiled if it differs from the checkout, using this
same include context. A reference build discrepancy can therefore reflect
include or compiler drift.

Run the preceding batch command with your config replacing diagnostic.json and
a separate output directory for each release. For detached data replace
`install` with exactly one of these keys.

- `mirror` points to an extracted tree preserving the full case-sensitive
  corpus paths with .ncs and optional .nss extensions. Supply the table separately.
- `bundle` points to a private ZIP created on the machine with the game.
  Use a recent `kq` on PATH and Python. Only stock archive script entries are
  included, along with metadata, byte offsets, archive and payload hashes.
  The exporter performs no upload. Preserve the archive privately and never
  commit it. Use the identical game, platform and release labels in the config.

```sh
python3 scripts/reconstruction/export_scripts.py "$GAME_DIR" k1-scripts.zip \
  --game K1 --release "$STEAM_BUILD_AND_LANGUAGE" --platform Windows
```

Both installation and bundle use `kq --no-cache ls` resource locations.
Data uses scripts.bif. Rims use the named archive. Modules use the directory's
encoded module root and RIM sources. Neither Override nor MOD substitutions
count. Multiple matches remain ambiguous. A clean archive can still have a
different release than the source checkout. Unrepresented install resources
are outside this source-driven census.

To find archive entries outside that census, compare the decompiled scripts
repository's bytecode reference TSV with the installation or its private
export. Run once per game.

```sh
python3 scripts/reconstruction/archive_coverage.py \
  ../kotor-decompiled-scripts/tools/bytecode/references.tsv \
  --game K1 --bundle k1-scripts.zip > k1-archive-coverage.json
```

Use `--install "$GAME_DIR"` in place of `--bundle` to check the installation
directly. The report keeps each physical archive and resource name even if
another resource has identical bytes. `unpaired` means the archive resource
has no claim in the TSV. `same_bytes_as` lists covered source paths with the
same NCS digest. `stale_hash` means the resource was located but its bytes
differ from the TSV. `missing_archive_resource` means nothing in the chosen
release matches the claim's archive and resource identity. Conflicting
claims or locations are reported as ambiguous.

`covered` verifies the TSV against archive bytes. To verify a reconstructed
source against those bytes, use `kq reconstruct TARGET.ncs --candidate
CANDIDATE.nss` with the matching engine table and include directories.

## Evidence and acceptance

`run.json` records the caller's revision label, build context, SHA-256 digests,
supplemental paths and counts by scope. `inventory.jsonl.gz` has a sorted row
per source path. Input hashes cover checkout bytes including line endings.
Read a row with `gzip -dc /tmp/probe/inventory.jsonl.gz | grep 'a_czerka.nss'`.
Store the report with the tool revision. Rerun the whole batch after changing a
compiler, table or include, including all potential consumers. A successful
batch exit indicates report production. Inspect every status before acceptance.

- `syntax` is the compiler front end on checkout files alone. `structure`
  records token patterns, flags and lexical hypotheses. Offsets are byte
  positions with exclusive ends. Name suggestions require one spelling from
  at least two distinct file hashes within the same scope for the same typed
  initializer. They do not change bindings.
- `include_analysis` records ordered directives, dependencies, ambiguity,
  repeated helpers and possible replacements. A conservative same-game index
  includes supplemental files. A source name with several definitions is
  ambiguous even if a search path could pick one. Repetition alone cannot
  establish a historical include. Candidates require a distinctive complete
  ordered global block or a unique helper signature with consistent local
  renaming. Matching iterates from callees to callers. The implementation
  abstains on unsupported constructs, name collisions and conflicting matches.
  It can still miss shared code or suggest an incorrect include. It does not
  recover arbitrary macros, lost comments or unused declarations.
- `repairs` holds proposed type or punctuation edits with evidence. Offsets
  are relative to the post-include candidate. Proposals are isolated per root
  against unchanged dependencies. Use a dedicated candidate directory.
  Repeating an identical output is safe. A stale or differing tree is rejected.
  The batch command writes proposals only. See [the application step](recovery.md). Recheck any combined edits in a fresh
  snapshot, and assess every consumer before accepting a shared edit.
- `original` identifies the target. `baseline`, `proposal` and `reference_build`
  distinguish the three source inputs. Only `exact` means full file equality
  with a supplied target, checked by both Python and `kq diff` (the `delta` command). The caller
  establishes the target's provenance. `uncompared` means a build with no
  target. `same_as_local_build` compares two local builds, including every
  byte. This can falsify a preservation hypothesis even without retail data.
  A successful match leaves source identity unestablished. The same ACTION
  index can name different functions in different engines.
- For `different`, inspect the size field and first post-header difference,
  then compare instruction boundaries, stack operands, branch targets and
  resolved routine IDs. Check source and compiler variants separately. A
  decode failure does not change the raw comparison. Treat `compile_error`,
  `timeout`, missing references and unsupported input as unresolved.
