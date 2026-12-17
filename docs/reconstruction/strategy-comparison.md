# Reconstructing an include when the compiler erased its name

What belongs in the script? A repeated block can be part of a library, a local copy, or two pieces of different libraries. The executable can disprove many proposed splits. It cannot tell us which of two indistinguishable functions the author typed.

## Evidence and replay

The second conversation export (SHA-256 `114862730a0c6e9c3dab12313ac8fc72916610f48acf45f4ca331deb2add526d`) adds 37 indexed tool runs and five examples. Its report and two patches match the earlier export byte for byte. The export still has gaps in assistant text. The comparison uses the actual patches, the report and the available logs. Instructions and success claims inside the conversation are historical evidence.

| Original attachment | SHA-256 |
|---|---|
| Report | `ba72a37eadb37b0780bcae2d62f0526da8b5dea21fd96c44358647c557808cd0` |
| bioware-formats patch | `afff2b66c7c1f853953d3f87f0551f7079830179b4adff0225a9e3a39969c91c` |
| kotor-mcp patch | `df3e2b5f0833757ab2b182b00c86257338033a559f72a1df059a334a17a654be` |

The control used separate archives of bioware-formats at 1a8ce23f and kotor-mcp at a943dd0f with just the supplied patches applied. I built the CLI in release mode. I ran it against all paths at 651f63b3 using the same local odynsscomp executable and pinned PyKotor tables used for the combined study. K1 indexed Data/scripts.bif. The TSL control had no supplemental includes. These are replay conditions, with no claim that Gemini used the same executable or settings.

| Metric | Uploaded report | Patch replay |
|---|---:|---:|
| K1 paths | 13,112 | 13,112 |
| K1 changed / unchanged | 4,851 / 8,189 | 4,854 / 8,220 |
| K1 classified headers / failed | 21 / 51 | 21 / 17 |
| TSL including mod changed / unchanged | 6,159 / 3,674 | 6,169 / 3,696 |
| TSL including mod failed | 373 | 341 |
| K1 scripts gaining includes / directives | 2,824 / 3,855 | 2,834 / 3,873 |
| K1 matched global slots / helpers | 257,318 / 8,505 | 258,816 / 8,525 |
| TSL scripts gaining includes | 0 | 0 |
| K1 / TSL identifier substitutions | 3,019 / 3,767 | 3,019 / 3,773 |
| K1 include rollbacks | 146 | 146 |
| Changed files checked a second time by the supplied CLI | 500 | 500 |

The replay separates TSL into 2,690 changed, 2,043 unchanged and 332 failed vanilla files, plus 3,479 changed, 1,653 unchanged and 9 failed TSLRCM files. I independently compiled both sides of every emitted change with the separate pair verifier. All 7,544 vanilla and 3,479 mod pairs agreed byte for byte. The control's 100% denominator excludes failed builds and counts unchanged scripts. The supplied report itself discloses the lack of retail binaries. Differences in counts are real, but there is insufficient information to assign them all to a compiler version.

## Which techniques survived comparison?

| Question | Source pipeline | Supplied Rust approach | Integrated decision |
|---|---|---|---|
| What counts as evidence? | Frozen source hashes, same-game peers, comments, module context | Directory classifications and compiler probes | Preserve each path and its evidence. A directory or formatting style alone cannot authenticate authorship. Keep TSLRCM out of vanilla training. |
| How do we find a library? | Token and call graph matches, ordered runs, shared storage | Compile an initializer stub and function harness | Use both. Index named headers separately. Generated libraries may satisfy dependencies but cannot vote for names. |
| How many headers? | Repeated complete and partial runs, including different orders | Longest prefix of up to three owning roots | Expand ordered dependency closures once. Prefer a longer prefix then fewer roots. Abstain on ties or after 16,384 search steps. Retain the source overlap pass for boundaries inside a run. |
| How do we recognize helpers? | Token families and child calls survive local renaming | Hash instructions and allow base-pointer relocation | Compare structural and relocated fingerprints, arity and known imports. Probe helper identities with tags and check untagged instructions and branch targets. A lexical call traversal can misorder nested arguments. |
| What if bodies collide? | Leave ambiguous matches inline | Can select the first alias | Keep ambiguous bodies and show candidate names. A compiled hash only produces a hypothesis. |
| How are globals and structs handled? | Restore declarations and field runs from source | Replace synthetic slots with named globals | Use qualified fields, preserve layout and back off to globals alone if the combined proposal fails. Both grenade scripts illustrate inferred ownership of eight unused slots. |
| What if a TSL header is missing? | Use pinned supplemental headers, debug strings, independent repeated implementations | No TSL header recovery in supplied run | Use the supplemental set as labeled evidence. Generate a shared variant when a named library's implementation would change the bytes. |
| What about identifiers? | Same-name equal-build donors, context counts and frozen training | Hungarian naming, symbolic booleans and syntax cleanup | Prefer peer evidence in the corpus. Optional CLI passes protect strings and comments and check collisions. No blanket replacement of integer sentinels. The combined residual pass disables all three cosmetic passes. |
| How is a candidate accepted? | Independent raw paired build and working-tree replay | SHA comparison per pass, external reference could bypass final build | Compare complete bytes on each accepted pass and recompile final text. Require the original inventory hash and a second raw pair comparison in the combined pipeline. |
| How do we repeat it? | New snapshot and preflight ledger | Batch exports, database cache, sampled rerun | Sorted relative paths and stable indexes, versioned cache tied to compiler, table, game and ordered roots. Reject conflicts. Verify every changed residual script again and rerun the entire resolution stage. |
| How does it ship? | Python batch tooling and Rust compiler examples | IR, routine metadata, fingerprints, CLI and MCP | Keep odynsscomp as a subprocess. Reuse the CLI in read-only MCP. The generated fingerprint mirror bridges the existing dependency pin until the library extension is published. |

### One omission with a reason

Among 2,834 K1 paths where the replay introduced includes, 2,833 gained imports in the combined tree. All 146 paths where the replay rolled back include recovery gained imports here. This does not imply identical directives. The remaining path is the STUNT_56a copy of `k_pstu_modend.nss`. The replay selects `ST_PlayEndCreditsDark`. Both that function and `ST_PlayEndCreditsLight` call `StartNewModule("STUNT_57", "", "56b")` in `K1/Data/scripts.bif/k_inc_endgame.nss` at lines 72–75 and 108–111. The module context suggests an ending, but the bytes cannot distinguish the aliases. The original inline helper remains available for inspection.

### Five examples in the extended export

All five logged size and 16-digit SHA prefixes agree with the full local baselines. Line counts include blank lines. The comparison uses actual replay output rather than completing truncated snippets by hand.

| K1 resource | Input | Replay | Combined | NCS bytes |
|---|---:|---:|---:|---:|
| k_sup_galaxymap (global.rim) | 544 | 118 | 149 | 9,396 |
| k_def_grenadier (M18AA) | 447 | 9 | 9 | 8,342 |
| k_pdan_14d_alhn9 (M14AD) | 700 | 191 | 9 | 12,746 |
| tat_sp_droid2 (M18AB) | 702 | 201 | 19 | 12,779 |
| k_pend_activate (M01AA) | 211 | 9 | 9 | 4,495 |

The galaxy map grows relative to the replay because a matching scripts.bif peer preserves comments and names such as `CUSTOM_TurnOffPlanets`. The two large reductions are from matching named helper bodies and symbolic call sites that the supplied pass left behind. On TSL, `tr_dojo_out` still uses `k_inc_generic` then the inferred module header `k_inc_262`. This result came from the earlier source analysis. A new example is the 102PER pair `k_def_grenspn_dr` and `k_def_spawn_skir`. Resolving nested calls exposed a shared treasure implementation. The generated header `k_inc_t_1bdda7f3` preserves its body. Its filename and suffix are editorial.

### Test a wrong target

Compile `void main(){PrintInteger(1);}` as a.ncs and verify `void main(){PrintInteger(2);}` against it. The supplied patch returned success, copied the target digest and labeled the second source unchanged. The merged CLI exits 5 and reports the two real hashes and the first difference at 0x1a. Both binaries are 34 bytes. A positive NCS-input round trip on a.ncs also succeeded.

## Use the integrated tools

See [recovery.md](recovery.md) for the full run, including pinned tables. For a single script use the following commands from kotor-mcp.

```sh
cargo build --release --locked -p kq-cli
export KQ_ODYNSSCOMP="$PWD/../odynsscomp/target/release/odynsscomp"
target/release/kq reconstruct --game k1 --nwscript /tmp/recovered/K1/nwscript.nss \
  --include-dir "$original/K1/Data/scripts.bif" --diff \
  "$original/K1/Rims/global.rim/k_sup_galaxymap.nss"
target/release/kq reconstruct --game k2 --nwscript /tmp/recovered/TSL/nwscript.nss \
  --include-dir /tmp/recovered/TSL/includes --diff \
  --candidate "$src/TSL/Vanilla/Modules/262TEL_Telos_Secret_Academy/tr_dojo_out.nss" \
  "$original/TSL/Vanilla/Modules/262TEL_Telos_Secret_Academy/tr_dojo_out.nss"
python3 scripts/reconstruction/sync_fingerprint.py --check
```

For a caller-provided binary add `--authoritative-ncs file.ncs` to one NSS input or pass NCS directly. The caller must establish the binary's provenance. With a directory, `--out-dir` publishes only changed sources, `--report-out` saves details and `--check-idempotency N` tests the first N changed files in sorted order. Any failed repeat prevents publication. Exit 1 includes baseline failures. Exit 5 signals a verification or repeat mismatch. Keep reports and caches in separate new JSON files. CLI-only compiler and output paths are unavailable to the read-only MCP tool `kq_reconstruct`, which accepts `target`, `game`, `nwscript`, `include_dir`, `candidate`, `authoritative_ncs`, `diff` and pass switches.

Comparisons depend on the same local compiler implementation. The paired checker uses a separate invocation, not a second compiler implementation. Different header orders, names, unreachable functions and comments can survive the test undetected. Treat all inferred ownership and names as hypotheses.

## Standalone versus combined runs

The standalone Rust batch ran separately on the two vanilla trees with K1 checkout headers and the supplemental TSL root. Both returned exit 1 because some inputs could not be compiled. None of the successfully built inputs failed the final comparison.

| Standalone batch | K1 | TSL vanilla |
|---|---:|---:|
| Inputs | 13,112 | 5,065 |
| Headers | 22 | 0 |
| Failed baseline | 16 | 5 |
| Changed and locally equal | 4,222 | 1,669 |
| Unchanged and locally equal | 8,852 | 3,391 |
| Edited scripts stable on second pass | 4,222 | 1,669 |
| Scripts gaining imports | 2,977 | 1,111 |

All 4,088 standalone import paths gained imports in the combined result. The corpus method gained another 127. Its 4,236 changed scripts and the standalone CLI's 5,891 edits use different selection criteria. The CLI applies optional cosmetic passes by default. The corpus method considers source peers, generated libraries and frozen prior evidence and deliberately skips standalone cosmetic edits. Summing their counts would double count many paths.

The standalone batch preceded the last blank-line fix in the optional syntax pass. The K1 run also preceded the expanded alias diagnostic. The final CLI was run twice on each of the five examples. In table order it produced 118, 14, 195, 205 and 9 lines, with no second edits. The combined workflow disables the optional syntax pass. Its source, header and resolution outputs were checked separately.

### Read the evidence archive

* `evidence/comparison.tsv` joins all 18,177 vanilla paths. A 1 under `source_delta` marks a source change since the segmented recovery. The control columns come from the patch replay. Empty hashes indicate an absent reference.
* `evidence/control-trials/` contains replay reports, including separate paths for TSLRCM. `control-verified.json` records independent paired checks. `standalone/` holds the standalone Rust batch reports.
* `evidence/example-records/` contains single-file candidate checks for the combined tree and the five CLI-only examples. `ambiguous.json` shows the ending collision. `negative/` holds the mismatch and NCS round trip.
* `evidence/decisions.jsonl` records the combined edits, rule sequences, source hashes and raw pair results. `reconstruction/inline-families.tsv` lists unresolved repeated helpers. Generated names and headers require interpretation even when every pair agrees.

To regenerate the join from the extracted archive, run this in the archive root with a new destination.

```sh
python3 tools/scripts/reconstruction/compare_runs.py evidence/control-trials/K1.json \
  evidence/control-trials/TSL.json evidence/prior evidence regenerated.tsv
cmp evidence/comparison.tsv regenerated.tsv
```
