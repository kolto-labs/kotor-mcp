# Corpus reconstruction without an installation

See [the indexed extension](incremental.md) for the latest measurements and additional verification steps.

The comparison target is the unmodified checkout at
`651f63b3101738e46596d063fba4b621f851e1cc`, compiled with the same
provisional environment as the proposed change. This answers whether the
edit preserves all bytes produced by that compiler. It cannot establish
historical identity, the game build, or the absence of errors in the
decompilation. A source comment warning about bytecode mismatch can remain
accurate even when a local pair checks out.

## Reproduce

Start in kotor-mcp with the companion versions of odynsscomp and
kotor-decompiled-scripts in sibling directories. Use Python 3.10+ and Rust.
Build as in [the guide](README.md), including both Rust examples, and run
its pinned PyKotor download and `provisional.py` commands to generate
`/tmp/recovered`. The public package supplies the engine tables and 25
supplemental TSL headers. The corpus has priority for matching names.
Optimization is off, with restricted includes and game 1 or 2 selected by
scope. No runtime LLM, account, installed game or NCS archive is used.

Train and generate from the original bytes each time. Feeding earlier
predictions back as observations would bias the evidence. Git archive
applies the repository's CRLF attributes. Keep the output outside the
source tree. The second preflight should report zero pending files.

```sh
revision=651f63b3101738e46596d063fba4b621f851e1cc
src=$(mktemp -d)
run=$(mktemp -d)
original=$(mktemp -d)
git -C ../kotor-decompiled-scripts archive "$revision" K1 TSL | tar -x -C "$src"
cp -R "$src/." "$original/"
python3 scripts/reconstruction/batch.py "$src" "$run/report" \
  --revision "$revision" --scanner ../odynsscomp/target/release/examples/scan_syntax \
  --config docs/reconstruction/diagnostic.json --candidates "$run/report/candidates"
python3 scripts/reconstruction/refine.py "$src" "$run/report" docs/reconstruction/diagnostic.json
python3 scripts/reconstruction/restore.py "$src" "$run/report" "$run/first"
python3 scripts/reconstruction/discover.py "$src" "$run/report" "$run/first" "$run/combined" --check-fixed-point
python3 scripts/reconstruction/resolve.py "$src" "$run/report" "$run/combined" "$run/base"
python3 scripts/reconstruction/resolve.py --overlap "$src" "$run/report" "$run/base" "$run/segmented"
cargo build --release --locked -p kq-cli
python3 scripts/reconstruction/resolve.py --overlap --kq target/release/kq "$src" "$run/report" "$run/segmented" "$run/output"
python3 scripts/reconstruction/apply_recovery.py "$src" "$run/report" "$run/output" --apply
python3 scripts/reconstruction/apply_recovery.py "$src" "$run/report" "$run/output"
python3 scripts/reconstruction/verify_checkout.py "$src" --original "$original"
python3 scripts/reconstruction/progress.py "$src" "$run/report" "$run/output" "$run/progress"
python3 scripts/reconstruction/usage.py "$src" "$run/report" "$run/output" "$run/progress"
```

Compare the ledger at `$src/reconstruction/changes.tsv` and three TSVs
in `$run/progress` against the published reports. To upgrade a checkout
where the entire first stage was already applied, add
`--previous "$run/first"` to the application command. The previous
manifest and ledger must match. Discovery itself always starts with the
unaltered source tree, report and first-stage output.

For a quick check of the applied checkout after building the compiler and
generating tables, run the following command.

```sh
python3 scripts/reconstruction/verify_checkout.py ../kotor-decompiled-scripts
```

The paired Rust example checks raw bytes directly, including the header,
length and all instruction bytes. A difference or compiler error prevents
publication in `accepted/`. The second stage also stages the new
module headers under unused names. Only the edited consumers import them. The
application preflight checks the entire input tree, excludes known header
dependencies, checks source digests and rejects a differing ledger. Use
only trusted local reports. This check is followed by a separate CLI build
against the combined working tree and a SHA-256 check against the original
local compile for every edit. With `--original`, the CLI recompiles the
clean source separately and compares the complete binaries directly. The two builds use the same compiler code.
Shared header or compiler changes require a fresh baseline and a full run.

## How decisions are made

* Scope each index to the game. A unique named Data script can supply
  source when the filename and full baseline build digest agree. Existing
  comments protect a recipient against replacement, and the leading donor
  banner is excluded. Donor paths and hashes remain in the evidence.
* Match complete typed global sequences and tokenized function bodies.
  For interrupted declaration lists also require at least 32 bits of
  order information, computed as log2 of n! divided by the product of
  repeated-value factorials, with the logarithm applied to the whole ratio.
  This measures distinct orders under a shuffled multiset model. Source
  values are correlated, so it is no estimate of historical probability.
* Compare child include order and parent declarations, including flattened
  struct slots. Count one observation per distinct source digest and score
  direct use as (direct + 1) / (reachable + 2). Suppress newly promoted
  dependencies below 0.05. A storage-only indirect match needs one enclosing
  header with at least ten direct observations, score at least 0.90 and the
  exact remaining declarations. A storage-free wrapper must explain its own
  helper code. See [the historical replay](inference-validation.md).
* Require unique body matches after consistent parameter and local
  substitution, known constants, default arguments and restricted grouping
  and loop normalization. Resolve callees before dependent callers.
  Preserve changed initializer values in repeated header variants. Reuse
  names only when a unique layout has an unchanged string anchor and a
  contiguous minority of differing integer slots in at least five distinct
  inputs. This retained 119 sets of racing values inline.
* For empty single-argument helpers require unanimous named call examples
  for each symbolic argument across at least eight distinct source hashes.
  Require one matching reachable empty definition with the same type.
  For `AMBIENT_PRESENCE_ALWAYS_PRESENT`, 92 K1 and 18 TSL hashes support
  `GN_SetDayNightPresence`. The surviving generic headers document the
  compatibility stub. This resolves 398 K1 and 290 TSL call sites.
* For identical bodies of string helpers, require two distinct shared
  first-argument literals of at least twelve characters. Every recognized
  literal must point to the same reachable implementation. This separated
  187 generic and 136 waypoint debug helpers across 187 files. Resolving
  their names allowed 1,453 additional matches in calling functions.
* For locals, learn (type, initializer callee) to spelling associations.
  Count a distinct masked function shape once per association. Require a
  Laplace-smoothed score of at least 0.90 and reject collisions, shadowing
  and ambiguous use sites. Five-fold holdout by function shape gave
  1,166/1,198 correct predictions in K1 and 526/549 in TSL. Combined
  accuracy was 96.85% **where a prediction was made**, covering only
  1,747 of 12,941 observations. The labels include community reconstructions.
  Agreement with them cannot prove any particular author's choice.
* On remaining bindings, condition on the first literal argument or
  immediate use of a zero-argument result in an `if` or `switch` condition.
  Apply the same threshold and scope checks. For example, 90 of 91
  distinct K1 observations support `nUser` when a branch begins with that
  event number. The switch cases did not reach threshold. Separate grouped
  holdout gave 423/442 correct predictions for K1 and 500/511 for TSL,
  covering 953 of 9,550 observations. Do not pool the two experiments.
  They can sample the same binding and neither measures accuracy on unknowns.

## Identifying shared implementations

The first pass restores 4,058 entry points. `discover.py` then examines
anonymous helpers in the compilable sources, keeping the original votes,
source hashes and library fixed. It changes 221 K1 and 362 TSL consumers,
including eleven previously untouched entry points.

1. Hash the typed body and its reachable anonymous calls in order of first
   use. Mask local names and helper numbers consistently. Require at least
   two source digests and two script resource names per game. A hash groups
   observations. It omits external state such as global initializers.
2. Look for a unique function in the reachable headers with matching types
   and an ordered sequence of at least five engine calls or string literals
   with at least three distinct events. Match children by call position
   and signature. Require a closed set of callees and reject collisions.
   An empty function can be identified through a unique caller. Of 6,092
   accepted bindings, 386 have no events of their own.
3. Compile each proposed graph in one representative script first.
   Of 292 repeated graphs, 65 matched, seven changed bytes, twelve lacked
   a complete substitution and 208 had no unique usable candidate.
   Trials involving `GetTreasureSpecific`, `PlaceCritterTreasure` and
   `GN_GetComboMove` changed bytes. `RemoveSandpeopleDisguise` fails the
   child-call check despite matching engine events. Keep rejected bodies.
   Record the hypotheses and comparison results in `families.json`.
   Compile every final consumer independently, even after a successful probe.
4. For conflicting parent layouts, recover only intact leaf declarations.
   Require a unique typed sequence corroborated by a long surrounding
   run or a wrapper with matches in both function sets. Thirteen consumers
   passed. Keep different initializer values, even in an otherwise similar
   block. The original parent may remain unknown.
5. Within a module, use repeated first-statement debug labels as evidence
   for missing headers. Hash the full helper and its callees to separate
   implementations. Allow an unlabeled sibling only for a closed connected
   subset matching one group. Keep generated resource names within 16
   characters. Validate each new header's path and hash before applying it.

Imports often occur together because a parent pulls in other headers.
For example, 321 TSL copies of `GN_WalkWayPoints` matched
`k_inc_walkways` through `k_inc_generic`. Co-occurrence alone would
obscure that ownership. In the Telos academy, two `Circle_Lose` labels
identify `k_inc_262` and a third consumer matches a subset. In the Korriban
tomb, six pairs of `QuestSuccess` and `QuestFail` labels identify
`k_inc_korriban`. Five share one version and one retains extra journal
updates. The checkout already contains a same-named entry point, so two
hashed aliases protect it. Consumers provide the prior generic or utility
imports. These are partial reconstructions, with no proof of all original
declarations or their textual ordering.

## Trace a declaration block

To reproduce the dojo alignment from the untouched archive, run this from kotor-mcp.

```sh
python3 scripts/reconstruction/slot_map.py "$original" \
  TSL/Vanilla/Modules/262TEL_Telos_Secret_Academy/tr_dojo_out.nss "$run/dojo"
```

Open `dojo.html` for the alignment. The companion `dojo.json` contains all
maximal equal runs of at least four slots, including partial matches at any
offset. The report uses the initial decompiler declaration block, skips
comments, flattens recognized structs and treats directives as barriers.
Repeated values can yield several alignments. Count paths once per interval.
The matching header index uses the selected game's global directory and
supplemental search path. It compares ordered types and initializer tokens.
It assigns a spelling only where all matching complete layouts agree.
This scan is read-only. A repeated interval can occur by coincidence.

The first 70 integers end halfway through a drop table. The entire 129-slot
sequence recurs in 543 other files (413 different source hashes). It begins
at integer 1 in 529 files, 28 in eight, 31 in four and 44 in two. The ordered
blocks belong to gensupport (48), walkways (20), drop (4) and generic (57).
The latter contains a ten-field record. Integer 114 is at storage position
115 because position 76 holds an object. This accounts for the sole reference
in the rest of the script. Substituting just the parent and that reference
preserves the 7,396 bytes. Two wrappers also preserve them. The exact direct
import is underdetermined.

## Iterate from the second stage

`resolve.py` validates the previous decision set against the original archive,
loads the pinned headers, and compares proposed pairs in their actual search
directories. It records 3,800 original occurrences keyed by game, fingerprint,
path and symbol in `resolution.tsv`. Keep the original hash when rewriting a
callee changes the parent fingerprint. The final inline inventory is a fresh
scan, so losing repetition does not by itself count as a resolved occurrence.

1. For missing storage, require a contiguous scalar block with simple numeric
   initializers, at least eight positions, six distinct typed values and
   either mixed types or a jump larger than the block length. Require three
   original hashes and three script names, plus a shared referenced position
   in at least two independent sources. Skip an exact known layout. Preserve
   the declarations in order and reject a block if any proposed build fails.
   This extracted 103 K1 blocks across two inferred headers. The short
   21-slot block matches a prefix of k_inc_utility. The last six alignment
   fields in that header are missing. Keep the shorter layout intact.
2. Index whole canonical bodies and typed engine-call sequences. Ignoring
   empty strings is only a way to generate candidates. Prefer reachable
   functions and avoid importing a transitive dependency a second time.
   For equivalent bodies in K1, a single matching area ID may distinguish
   aliases when all competing definitions explicitly document their area.
   The original named-call control can be repeated with
   `python3 scripts/reconstruction/test_context_alias.py "$original" /tmp/recovered/K1/nwscript.nss`.
   It agreed on 29 calls and abstained on 22. These calls are correlated.
3. Probe closed call graphs, verify the combined candidates per consumer,
   then re-index. When no substitution passes, look for repeated bodies
   with identical consumer sets. Preserve self-calls, literals and operators.
   Reject captured private storage, incomplete graphs and unsupported small
   wrappers. A single substantial function requires a name hint. Multiple
   substantial functions may share an inferred header without one. These
   groupings provide reusable code, with no historical claim about physical
   filename, function names, or how many headers the developer used.
4. Repeat until no more accepted removals. Each successful round eliminates
   at least one anonymous definition. The inference stage never trains on
   a synthetic header. Compare each changed consumer with the original
   source again. The 301 initial families split into 85 entirely extracted,
   20 partially extracted and 196 with no accepted extraction. Of the 853
   previously newly importing consumers, 388 lost all tracked occurrences,
   233 lost some and 232 lost none. This metric excludes isolated helpers.
   The 585 named replacements and 1,727 variant extractions are counts of
   occurrences, across all 1,091 consumers.

## Partial global blocks

Run the optional `--overlap` pass after the first resolver pass. It indexes
contiguous numeric or uninitialized storage separated by directives, compares
distinct layouts at every offset, and collects maximal runs and whole spans.
Distinctive patterns need eight positions, six different typed values and
either mixed types, two non-unit steps or a sufficiently large jump. Never
cut a record or select a shorter block inside a complete known layout.

Reused inferred storage headers take precedence. For a new block, at least
three different script names and original source hashes must support it.
Both boundaries must each coincide with observed boundaries in at least
two independent sources. Ambiguous offsets are excluded. Longer intervals
go first, with typed tuples breaking equal-length ties. Explicit struct
layouts must agree and are retained when other consumers use flattened
declarations. Every candidate consumer must reproduce its prior build.
After acceptance, scan again in the new include context. Each iteration
removes global declarations, so the process terminates.

The pass moved 29 runs containing 1,426 slots in 16 K1 scripts. It also
enabled six more repeated helper extractions. The segmented ledger covers
4,226 scripts, all independently rebuilt, and 33,628,260 bytes per side.
The segmented scan found 205 repeated groups. The previous counts above describe
the input to this pass. The decisions file records each intermediate
zero-based slot index, width, symbol substitutions, and header hash.

## Combined source and compiled recovery

The optional `--kq` stage scans remaining anonymous references in buildable scripts
against the frozen same-game evidence. It stages inferred headers only for lookup.
It suppresses style and name passes, checks the original NCS hash, retains
source caveats and requires fewer distinct anonymous names. It removes empty
decompiler headings, compares raw pairs, then runs the graph resolver again.
The final comparison uses original inputs for all changed paths. The supplied
CLI binary and compiler hashes are recorded in each accepted rule. Compare
source trees first when using a different toolchain.

74 edited paths (45 K1 and 29 TSL) yielded 89 named helper matches and 16
storage positions. A further shared variant affected two paths, one already
changed. The combined tree has 4,236 changed scripts, 40 generated headers
and 203 remaining repeated families. All claimed equivalence is local.
See [the comparison](strategy-comparison.md) for the evidence and limitations.

Repeat with a different hash seed and feed the resulting manifest back
through the resolver. Both comparisons should be empty.

```sh
PYTHONHASHSEED=713 python3 scripts/reconstruction/resolve.py --overlap --kq target/release/kq "$original" "$run/report" "$run/segmented" "$run/repeat"
python3 scripts/reconstruction/resolve.py --overlap --kq target/release/kq "$original" "$run/report" "$run/output" "$run/fixed"
diff -qr "$run/output" "$run/repeat"
diff -qr "$run/output" "$run/fixed"
```

## Interpreting the second-stage files (before resolve.py)

* `include-usage.tsv` lists 43 physical headers with origin and digest.
  The 22 checkout and 18 supplemental headers are joined by three inferred
  ones. Dependencies reflect explicit imports only.
* `include-map.tsv` lists direct and inherited-only dependencies of 6,336
  entry points. Direct order is preserved. Inherited names follow the first
  encounter during depth-first traversal. 2,293 already had imports and
  4,043 acquired them. The remaining entry points have no explicit imports.
* `inline-families.tsv` records 301 repeated inline graphs including
  unbuildable sources. Only 206 repeat among compilable inputs. Distinctive
  strings suggest 64 possible owners. Seven conflict on declared types.
  A matching type sequence alone cannot authorize a change. The
  `prior_*` columns link 19 groups to earlier failed or incomplete
  substitution attempts in `families.json`. A rewritten callee changes
  the graph hash, so these links use surviving path and symbol pairs.
  `prior_hits` counts matching pairs, including duplicate script names
  in separate modules. The final field contains every such path and
  helper pair for the current graph, including those with no earlier trial.


The [baseline census](results.md) and `trials.jsonl` retain failures.
`training.json` stores the models and header priors. `decisions.jsonl`
records the ordered rules, supporting symbols and pair result for each
candidate. Token offsets in rules refer to that stage's input. Leaf
matches may later be absorbed into a parent. Read final directives from
`progress.jsonl.gz`, which indexes every vanilla path, local build status,
hashes, residual flags and placeholder classes. `totals.json` summarizes
these rows. Rule counts can overlap and need not equal the number of files.
An empty outstanding task list only means the listed checks found no issue.
Historical identity is unresolved for all paths.

## Historical second-stage results on the pinned tree

| Metric | K1 | TSL Vanilla | Combined |
|---|---:|---:|---:|
| Source paths examined | 13,112 | 5,065 | 18,177 |
| Successful local baseline builds | 13,074 | 5,060 | 18,134 |
| Baseline compile errors | 16 | 5 | 21 |
| Applied edits with full local byte equality | 3,046 | 1,023 | 4,069 |
| NCS bytes compared per side | 21,742,740 | 11,601,287 | 33,344,027 |
| Paths gaining explicit imports | 3,038 | 1,005 | 4,043 |
| Files with placeholders before | 5,747 | 1,777 | 7,524 |
| Files with placeholders after | 4,140 | 1,235 | 5,375 |
| Files retaining anonymous functions | 1,159 | 529 | 1,688 |
| Files retaining anonymous globals | 232 | 16 | 248 |
| Placeholder tokens before | 787,106 | 419,555 | 1,206,661 |
| Placeholder tokens after | 63,618 | 95,099 | 158,717 |

Of 18,155 entry points, 99.88% have a local baseline build. All 4,069
edits were algorithmic with zero path-specific exceptions, 100% local
byte equality and zero local mismatches. They affected 22.39% of vanilla
paths. The 4,043 files gaining includes are 22.24% of all vanilla paths.
The other 26 edits changed no directives. No historical include sequence
or retail byte comparison is certified by this test. Their true match
rates and total discrepancy counts are unknown.

The 86.85% reduction in placeholder tokens includes deleted duplicate
bodies and their references. The two name models supplied 470 individual
bindings across 334 files. 3,652 remaining files have local placeholders
only. Unnamed functions and globals can co-occur. Some are script-specific,
others can be variants of unavailable header bodies. Current rules abstain
when evidence conflicts, when grouping, types or defaults cannot be matched
or when an edit would disturb an existing comment. The lexical checks
cannot detect every error in a control-flow reconstruction or establish
which redundant statements and unused definitions originally existed.
The 21 failures are discussed separately in [baseline findings](results.md).
Seven have compilable trial candidates but no successful comparison baseline.
The 5,141 TSLRCM paths were excluded from learning and application.

The compiler and CLI work was based on odynsscomp `d265fd68` and kotor-mcp
`a943dd0f` with the companion changes in these workspaces. The decision file
SHA-256 is `a198da39fca11929f146f9a04559ccfc4c3fe027477e4cc1f80812843b770f48`.
For an independent replay use a different `PYTHONHASHSEED`, compare
`decisions.jsonl` and the accepted trees, then repeat the application
against the same manifest. Changing compiler builds can also change the
binary digests in run metadata.

## Second-stage verification record

A replay trained directly from the pinned corpus and an incremental run
produced identical trees, training records and decisions. An earlier
attempt had differed in blank lines in 15 files. Applying indentation
before resolving literal callers fixed that dependency on stage order.
After both runs, the same final indentation pass adjusted one newly named
source and rechecked its raw pair. Both trees and decision logs agreed
again. The shared-code pass yielded identical decisions, headers and
sources under different Python hash seeds. Rerunning discovery on the
accepted tree with `--check-fixed-point` found zero proposals in either
game. A separate compiler CLI invocation for each of the 4,069 changes
matched clean-archive builds byte for byte. Reapplication wrote zero
NSS files. This establishes repeatability for these frozen inputs.

Fresh training on first-stage predictions is **not idempotent**.
Relearning the general local-name model from the edited tree creates two
new rules. On the 18,134 compilable inputs, that pass alone proposes
another 67 K1 bindings in 67 files (`GetUserDefinedEventNumber`) and
100 TSL bindings in 50 files (`GetCreatureTalentBest`). These proposals
were excluded. The previous inferences cannot count as independent votes.

A synthetic counterexample used 21 distinct compilable K1 files. Eight
used `nUser` for an event number followed by a branch, eleven used
placeholders in similar branches, one used another named binding and the
last used a placeholder without a branch. On the first run, the context
rule renamed eleven. Rebuilding the inventory and retraining raised the
general rule's smoothed score to 20/22, enough to rename the last binding
in a second run. All twelve edits preserved local bytecode. Freeze the
training evidence when repeating or extending the original run.

The script ledger SHA-256 was
`95a312a64fdc90ccf6810158ead3fd5169314cafc457777d8ac0abcc626388b8`.
Its paths cover edits to existing entry points. The three additional
headers are hashed separately in the usage report and decisions. The final progress audit
rechecked all 18,177 working source hashes. All 71 Python tests passed.
The Rust workspace tests passed for odynsscomp (190 passed, one ignored)
and kotor-mcp (235 passed, three ignored), plus four compiler example tests.
