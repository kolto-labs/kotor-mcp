# Baseline and first-pass evidence at 651f63b

For the subsequent verified edits see [corpus reconstruction](recovery.md).

No authenticated retail binaries were available for the [audited revision](history.md).
All build figures below use the provisional, game-specific tables in the
[reproduction guide](README.md). Zero scripts have a verified retail match
or verified historical include boundary. The retail match rate and number
of binary discrepancies are unknown because there are no retail pairs to
compare. Source identity remains unestablished for every file.

| Observation | K1 | TSL Vanilla |
|---|---:|---:|
| NSS paths examined | 13,112 | 5,065 |
| Files with lexical entry points | 13,090 | 5,065 |
| Files with placeholder patterns | 5,747 | 1,777 |
| Files containing explicit includes | 1,977 | 327 |
| Files sharing a nontrivial helper with another stem | 2,337 | 827 |
| Inferred name hints | 39 | 143 |
| Files with proposed include changes | 2,830 | 952 |
| Checkout builds with provisional tables | 13,074 | 5,060 |
| First-pass proposals | 2,830 | 953 |
| First-pass byte matches to a successful local build | 2,830 | 952 |

The additional 5,141 TSLRCM paths were inventoried separately. No modded
file was used to infer a vanilla name or supply a vanilla header. Of 18,177
vanilla-labeled paths, 22 K1 files lack a lexical entry point. The remaining
18,155 are compilation targets for this experiment. They may include obsolete
sources for which no NCS shipped.

The first pass generated proposals algorithmically with zero per-script rules
and left the source checkout untouched. These figures measure automation
of proposal generation only. There are 7,524 vanilla files with placeholder
patterns. Multiple source forms can produce identical binary output. No
percentage can yet be assigned to exact historical reconstruction.

## What changed between experiments

Two full runs of the initial configuration, with different Python hash
seeds, yielded identical reports and proposal trees. Their compressed
inventory digest was `19c09c655d3604d85af121e834eb8c961768ceb1d86b80fa929ef4814423dc33`.
The first pass left 71 checkout builds failing. The PyKotor parameter arrays
omit the leading deck index from PlayPazaak (routine 364 in both games) and
both parameters of K1 SetAvailableNPCId (767). The preserved declaration
strings and corpus calls support restoring these parameters. The generator
requires agreement with the surviving suffix and rejects ambiguous declarations.
This changed three prototypes without reordering any routines. Rebuilding
the corpus resolved 50 checkout failures. This says nothing about the exact
table in a particular game release.

The a_czerka proposal combines three include suggestions with an inferred
event type from an engine return value. Its checkout source failed to parse,
so this proposal lacks a local comparison. The extra TSL proposal outside
the include set, k_destroytu, removes ignored punctuation from an identifier
without changing the string literal or local NCS. More generally, the presence of a candidate does not imply
that all expanded code has been separated. A matched global block may still
leave anonymous helper bodies behind.

The corrected full run and an independent replay of the 71 initially failing
builds agreed for every retried path. The proposal tree remained byte-identical.
The corrected compressed inventory digest was
`ea37d9b742e7efe5d03c29487e2466aadff3975b7fbafab0e7c04e4450a8e86f`.
The audit checked 23,318 input hashes, 3,783 proposal hashes, include emission
and lexical repair idempotence. These checks do not prove that feeding a
modified source tree back into every inference rule reaches a fixed point.

## Follow-up of the 21 remaining checkout errors

- Four TSL scripts pass OBJECT_INVALID to an integer parameter of a decompiled
  helper. Propagating the object type through ten linked helper signatures per
  script produces compilable trials. The shared combat-round debug string
  and the community k_inc_generic declaration support the hypothesis. An
  exact original identifier, function body and include version remain unknown.
- Two Star Forge scripts call GN_SetSpawnInCondition. Including k_inc_walkways
  alone leaves SW_FLAG_RESISTANCES_APPLIED undefined. Its parent k_inc_generic
  supplies the missing flag and compiles in both trials. The original include
  order and binary output still require evidence.
- The event proposal accounts for one more TSL error.
- Fourteen K1 inputs lack a supported build in this experiment. Nine call
  RemovePartyMember with an object where the available table takes an integer.
  One passes only an object to AddPartyMember. Resolving these requires
  release-specific routine evidence or binaries. Three reference unavailable
  TRASK_DOOR_JAMMED, StartConversation or VFX_BEAM_LIGHTNING. Substituting
  nearby constants or API names would assume a semantic mapping. The last
  is the M03AE k_ptar_calobar call to UT_SetPlotBooleanFlag with two arguments.
  A comment proposes changing the call. That suggestion cannot establish the
  original action queue or emitted bytes.

Every remaining case is indexed by exact source path in the inventory. For
each new release, establish clean archive provenance, compare the known
source pairs first, and repeat the full run including dependent scripts.
Keep missing targets, ambiguous mappings, compile errors and binary
differences separate.
