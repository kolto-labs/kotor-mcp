# NWScript source evidence

## Scope and revision

The audited [source tree](https://github.com/kotor-vendor/kotor-decompiled-scripts/tree/651f63b3101738e46596d063fba4b621f851e1cc) has 135 reachable commits. At inspection, both the selected origin and [KOTORCommunityPatches upstream](https://github.com/KOTORCommunityPatches/Vanilla_KOTOR_Script_Source) advertised only `master`, at the same commit, and no tags. The two copies therefore count as one witness. The README supplies no release manifest, platform, compiler version or instructions for contributions. The root has no contributor guide. Follow `.editorconfig` (tabs, width four, trim trailing whitespace) and `.gitattributes` (NSS checked out as CRLF). All 23,318 NSS files have LF Git blobs and CRLF working copies here. Specify which bytes are hashed.

| Scope | Data | Modules | Rims | Override | Total |
|---|---:|---:|---:|---:|---:|
| K1 | 1,801 | 10,851 | 460 | 0 | 13,112 |
| TSL/Vanilla | 612 | 4,453 | 0 | 0 | 5,065 |
| TSL/TSLRCM | 0 | 5,048 | 0 | 93 | 5,141 |

The first two rows give **18,177 candidate vanilla source paths**, including headers and repeated resources. They do not establish the number of shipped executables. TSLRCM is a separate mod cohort. In particular, the 93 Override scripts fall outside its Modules subtree.

Run in the source checkout at the audited commit.

```sh
git rev-parse HEAD --is-shallow-repository
git rev-list --count HEAD
git ls-remote --heads --tags origin
git ls-remote --heads --tags https://github.com/KOTORCommunityPatches/Vanilla_KOTOR_Script_Source.git
git ls-files '*.nss' | awk -F/ '{print ($1=="K1" ? $1"/"$2 : $2"/"$3)}' | sort | uniq -c
git ls-files --eol '*.nss' | cut -f1 | sort | uniq -c
git rev-list --objects --all | grep -Ei '(/nwscript\.nss|\.(ncs|ndb|bif|rim|mod|erf|zip))$' |
  git cat-file --batch-check='%(objecttype) %(objectsize) %(rest)'
```

The last command found only trees. Names like `scripts.bif` and `global.rim` refer to directories. No accessible game installation, authentic engine table or release-linked NCS pair was established here.

## History and attribution

Use `git show --stat REV` and `git log --follow -- PATH` in the same checkout. Several revisions are important when interpreting provenance.

- `bfc721de` introduced K1 scripts **with edits**. `d44f5678` restored some warnings. `7d6f87aa` corrected hex-edited GetStringByStrRef scripts. `a9d92aff` removed extra newlines from DeNCS output. An early revision can already contain altered source.
- `26aec877` added 5,065 KOTOR II files described as raw NSS. The tree contains both source-like scripts and decompiler output. `00ae506c` added global K1 scripts, and `6b79a861` added another 17 global includes. `ac97a816` describes the 2022 release of TSLRCM. `ef35431c` later added a reconstructed mod script.
- `31ef80d1`, `a8b01483` and `8b05e9b8` record placement corrections and duplicate removal. Retain the container, game and resref when comparing historical versions.
- `651f63b3` replaces an expanded prefix in `M20AA…/k_ptat_cheifguar.nss` with `k_inc_utility` and introduces names such as `oTusken`. This is a useful before/after test for inference. The commit calls it manual cleanup.

The comments furnish hypotheses. `git grep -il '100% binary match' -- K1 TSL/Vanilla` finds 71 files, including `153HAR…/a_sion_cut.nss`. There are no paired binaries there to confirm those statements. In K1, 82 files contain “earlier version of ActionStartConversation” and 17 contain “mismatch in include functions due to changes in k_inc_generic” (case-insensitive path counts). See `041d94b7` and `1711ef39`. When originals become available, compare the ACTION ID and argument count, earlier stack operations, and the reachable helper bodies before attributing a mismatch to an API revision. A matching main function cannot certify a script.

## What surviving text can support

K1 `Data/scripts.bif/k_inc_generic.nss` identifies itself as v1.5, dated March 2003, with a BioWare credit. It declares `struct tLastRound`, fields such as `nLastAction` and `oLastTarget`, and ordered includes for gensupport, walkways and drop. `k_inc_dan.nss` shows uppercase **mutable** integer globals and names like `sBastilaTag`. Converting those integers to constants changes stack allocation. `k_inc_unk.nss` shows both `UNK_` helper prefixes and an unprefixed `object obj`.

TSL `Vanilla/Data/Scripts/a_give_form.nss` bears a 2004 Obsidian credit and uses `nPrestigeClass`, `oPC`, an opening brace on its own line and unindented top-level statements inside main. `a_addatton.nss` instead uses a dated banner and two-space indentation. Treat conventions as weak hints. Preserve surviving spelling and comments. Never generate author credits or dates from style. The two SHA-256 examples below refer to Git blobs, obtained with `git show HEAD:PATH | sha256sum`.

| Git path | SHA-256 |
|---|---|
| K1/Data/scripts.bif/k_inc_generic.nss | `ec6126bdbc342a5e5943b7e2d8727683bd617a36a97176089c75ec48c9b4b50c` |
| TSL/Vanilla/Data/Scripts/a_camera_view.nss | `3d3225638f4049a5cf946413de418050a242624a933798b3f59d3951daed4e75` |

## External checks and competing evidence

- [PyKotor](https://github.com/OldRepublicDevs/PyKotor/tree/ca61ce8d53f5442f73c109e8518cd9a838b2f37c/Libraries/PyKotor) contains community tables and libraries. Its `src/pykotor/common/scriptdefs.py` and `scriptlib.py` have the same Git blob IDs as the corresponding files from the PyPI 2.3.12 source package (`c7590d1d99b8091309000093eed060386d1f66a2` and `92073631c8cd1fe90db6c45ef40b50ec7ba20b31`). Run `python3 scripts/reconstruction/provisional.py pykotor-2.3.12.tar.gz /tmp/recovered` in kotor-mcp with a fresh output location. Independent AST literal extraction from the Git copy matched the 47 emitted library files byte for byte. Comparing to same-named Data sources after removing blank lines and replacing tabs with four spaces yielded agreement in 22 K1 and four TSL files. This is a textual cross-check only. Common ancestry is possible.
- All four overlapping TSL files (`a_global_inc`, `a_influence_inc`, `a_localn_inc`, `k_inc_npckill`) contain `void main()`. The TSL community `k_inc_quest_hk` instead defines `GiveHKPart` with an OBJECT_SELF fallback. The similarly named 208TEL module script has a main function with GetPartyLeader as the fallback. A name-based replacement could change the recipient.
- PyKotor's `tests/test_files/K1_NCS_Un-decompilable` contains NCS fixtures for M12AB `k_heartbeat` and M44AA `k_punk_patrol_hb`. Neither basename has an NSS counterpart in this source checkout, their accompanying NSS files report no decompiled subroutines, and the paths lack edition evidence. Do not pair by approximate script role.
- [K1 Community Patch](https://github.com/KOTORCommunityPatches/K1_Community_Patch/blob/657e71df48dad5189ed0daa53d8926fbe083df66/Source/k_inc_generic.nss) explicitly documents a modified GN_RespondToShout. Patching and recompiling can change the output of a script whose own text never changed.
- The [kq repository](https://github.com/kolto-labs/kq/tree/a43953275fac441c64e49a7feaf8947906eaf8d5) describes the same CLI family. Its tree differs from the selected kotor-mcp base `a943dd0f1a385c7d3090a7a73ebe61223b781c0b`. Record the actual compiler and tool builds used.

## Missing release evidence

Collect each release independently from an unmodified installation or a documented source mirror. Record title, platform, distribution, build or patch, language, archive path and digest, resource identifier and offset, original NCS digest, and the byte hashes of any shipped NSS, NDB and engine table. Keep original console releases, PC retail, Steam, GOG, mobile and later ports distinct until bytes establish relationships. The inspected evidence assigns no exact release to the corpus. A file's presence under Vanilla, a contemporary community header or a match across two derived repositories cannot fill in that metadata. Retain conflicting candidates separately and avoid collapsing a module resource into an installation-wide winner.
