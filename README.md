# kq

**Query a Knights of the Old Republic installation like it was plain text.**

`kq` is a command-line tool that treats a KotOR (or KotOR II) game folder as
structured, searchable data. It reads the game's archives in place — you do
not extract anything first — and answers questions the way `rg` answers
questions about a source tree and `jq` answers questions about JSON.

```
$ kq -i ~/kotor which appearance.2da
* Override/appearance.2da              103273 bytes
  rims/global.rim/appearance.2da        98610 bytes
  data/2da.bif/appearance.2da           98610 bytes
```

The starred line is the copy the game actually loads. Everything below it is
shadowed. That question is what KotOR modding gets wrong most often; `kq which`
answers it directly.

Full walkthrough, recipes, and format notes: **[User guide](docs/user-guide.md)**.

---

## What this is

A KotOR install is not a folder of files you can grep. Creature templates live
inside `.mod` archives, dialogue lives in GFF trees, strings live in
`dialog.tlk`, scripts are compiled bytecode, and the same name can exist in
five places with only one of them loading.

`kq` walks that layout, builds an index of every resource, and decodes the
formats it understands into text:

- **list** what the install contains (`kq ls`)
- **resolve** which copy of a name the game would load (`kq which`)
- **print** a resource as a readable tree, as `path = value` lines, or as JSON
  (`kq cat`)
- **search** decoded contents with a regex (`kq grep`)
- **inventory** used, unused, and overshadowed copies (`kq graph`)

It is not a save editor, a compiler, a GUI, or a replacement for the Holocron
Toolset. It is the `rg`/`jq` of a KotOR install.

---

## Install

### Standalone installer

macOS and Linux:

```bash
curl -LsSf https://github.com/holowan-biolabs/kq/releases/latest/download/install.sh | sh
```

If you do not have `curl`:

```bash
wget -qO- https://github.com/holowan-biolabs/kq/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/holowan-biolabs/kq/releases/latest/download/install.ps1 | iex"
```

Pin a release with `KQ_VERSION=v0.3.1` (or put the tag in the download URL).
Inspect the script first with `| less` / `| more` if you want.

Linux x86_64 gets a prebuilt binary in `~/.local/bin`. Other platforms build
from source when `cargo` is on `PATH` ([Rust 1.82+](https://rustup.rs/)).

### Cargo

```bash
cargo install --git https://github.com/holowan-biolabs/kq --locked
```

From a checkout: `cargo build --release` → `target/release/kq`.

KotOR / KotOR II themselves are **not** bundled. Point `kq` at an install you
already have.

### AI agents (Cursor, Claude, Copilot, Gemini, OpenCode)

This repo includes an agent contract and a plugin so assistants use `kq`
instead of extracting archives. See **[Using kq with AI agents](docs/ai-agents.md)**.

```bash
./scripts/install-agent-plugin.sh   # Cursor local plugin symlink
```

---

## Point it at a game

Every command needs a target. In order:

1. `-i` / `--install <path>`
2. the `KQ_INSTALL` environment variable
3. walking upward from the current directory looking for `chitin.key`
   (the same idea as `git` walking upward for `.git`)

```bash
kq -i ~/kotor info
export KQ_INSTALL=~/kotor
kq ls -t utc -n 20
cd ~/kotor/Override && kq which appearance.2da
```

`-i` is not limited to a full install. The same commands work on a single
file, a standalone capsule, or a folder of loose resources:

```bash
kq -i somefile.utc cat somefile
kq -i danm13.mod ls
kq -i ./extracted_override/ grep Bastila
```

A directory *inside* an install (`-i Override` from the game root) still
means the whole install. A named *file* never does: `-i modules/danm13.mod`
means that one archive.

---

## Commands

### `kq info`

Summarize the target: game, resource counts, containers, modules.

```bash
kq info
kq info --by-type
kq info --json
```

### `kq ls [pattern]`

List resources. Bare text is a substring of the ResRef; `*` and `?` are
globs.

```bash
kq ls bastila
kq ls 'k_ai_*' -t ncs
kq ls -t utc -m danm13 --loaded
kq ls -s override -q          # names only
kq ls -n 20                   # first 20
```

Filters (also work on `grep`):

| Flag | Meaning |
|------|---------|
| `-t`, `--type utc` | resource type (repeatable) |
| `-m`, `--module danm13` | module root (repeatable) |
| `-s`, `--source override` | source kind (repeatable) |
| `--loaded` | only the copy the game would load |

Source kinds: `override`, `module-mod`, `module-rim`, `lips`,
`texturepack`, `rims`, `stream`, `chitin`, `talktable`, `loose`
(standalone files and folders).

### `kq which <resref>`

Show every copy of a name, in engine resolve order. `*` is the copy the game
loads. Other copies say `(overshadowed)`.

```bash
kq which appearance.2da
kq which n_bastila -t utc
```

### `kq cat <resref>`

Print a resource as text. Default is an indented outline.

```bash
kq cat bastila00c.utc
kq cat appearance.2da -f gron
kq cat dialog.tlk --json
kq cat k_ai_master.ncs -f outline
kq cat n_bastila.utc --from Override
kq cat appearance.2da --raw > appearance.2da
# Resolve a placed GIT object tag to its door/placeable/trigger template.
kq cat --module end_m01aa --tag end_door01 --type utd
```

Formats (`-f`):

| Value | What you get |
|-------|----------------|
| `outline` | indented tree, for reading (default) |
| `gron` | one `path = value` line per leaf — safe to pipe through `rg` |
| `json` | the same tree as JSON, for `jq` |
| `raw` | exact bytes (`--raw` is the same) |

### `kq delta LEFT RIGHT`

Compare two decoded resources. Output is a `kq-delta-1` document (JSON Patch
ops). `--text` prints `+`/`-` gron lines. Exit `5` when they differ.

```bash
kq delta n_bastila.utc --shadow
kq delta appearance.2da --from Override --against 'data/2da.bif'
kq delta a.json b.json
kq delta n_bastila.utc --other /path/to/vanilla -o change.json
```

### `kq patch TARGET DELTA`

Apply a delta document to a resource; write the patched JSON.

```bash
kq patch n_bastila.utc change.json -o patched.json
```

### `kq merge BASE OURS THEIRS`

Three-way merge. Conflicts are `{ "_conflict": true, "base", "ours", "theirs" }`
unless `--prefer ours|theirs|base`. Exit `5` if conflicts remain.

```bash
kq merge stock.utc mine.utc theirs.utc
```

`--json` on the command itself is a global flag and also selects JSON
output.

### `kq grep <pattern>`

Search decoded resource contents. Each hit is a field path, not a byte
offset into a binary blob.

```bash
kq grep Bastila -t dlg -n 5
kq grep --ignore-case 'getobjectbytag' -t ncs
kq grep -F 'cdx_il' -t ncs
kq grep 'proceduretype' -t tpc -l
```

There is no `-i` for case-insensitive match: `-i` is already `--install`.
Use `--ignore-case`.

By default `grep` only reads types it can decode. `--include-binary` also
searches everything else as raw bytes (slow on a full texture pack).

### `kq graph [NAME]`

Live inventory of this install: used, unused, and overshadowed copies.
Default text is three counts, then unused / overshadowed / unused talk
lists. JSON only if `--json` is on the command line.

```bash
kq graph
kq graph --format summary
kq graph --format lists
kq graph --format tree
kq graph --json
kq graph end_m01aa
```

| `--format` | What you get |
|------------|----------------|
| *(omit)* | counts, then unused, overshadowed, unused talk |
| `lists` | the same, plus a `Used` path list |
| `tree` | reachability tree, then unused / overshadowed |
| `summary` | counts (and unused-by-type unless `-t`) |

`kq graph NAME` zooms one ResRef or module root. JSON `status` is `used`,
`unused`, or `overshadowed`. Overshadowed rows include `hidden_by`.

On a full install this is a *live graph*, not “mentioned anywhere.” Seeds
are engine-hardcoded names (`dialog.tlk`, `feat.2da`, `end_m01aa`, default
scripts, `StartingModule` in the ini). Isolated A↔B pairs stay unused.
Nothing in `rims/` is treated as live just because it is on disk.

This is still a mention scan, not a runtime trace. Scripts that build
names at runtime will not count. Textures and models stay in the report
unless `--no-assets`.

### `kq cache`

```bash
kq cache status
kq cache clear
```

---

## How it works

1. **Discover.** Find `chitin.key`, then the usual folders (`data/`,
   `modules/`, `Override/`, `lips/`, `texturepacks/`, `rims/`, stream
   directories) and `dialog.tlk` at the install root.
2. **Index.** Read every archive header and every loose file. Each resource
   becomes a `(name, type, file, offset, size, source)` row. Sources are
   ordered the way the engine resolves them: Override beats `NAME.rim`
   (CURRENTGAME IFO/ARE/GIT) beats `.mod` beats `_s.rim` / `_dlg.erf`, then
   lips, texture packs, `rims/`, streams, then the base `chitin.key` BIFs.
3. **Cache.** The index is written under `$KQ_CACHE_DIR` or the platform
   cache directory (`~/.cache/kq` on Linux). The cache key is a fingerprint
   of names, sizes and mtimes — not file contents — so a 1.3 GB set of BIFs
   is not hashed on every run. `--refresh` rebuilds and replaces the cache;
   `--no-cache` skips it. Standalone files/folders are never cached.
4. **Decode.** `cat` and `grep` memory-map the owning file, slice out the
   resource, and project it to text. Format is chosen by sniffing bytes, not
   by extension (a `.utc` and a `.dlg` are both GFF).

A module in this index is the usual trio: `name.rim` + `name_s.rim` +
`name_dlg.erf`, or a single `name.mod` that replaces them.

---

## What decodes to text

| Kind | Extensions | What you see |
|------|------------|----------------|
| GFF | `utc` `utd` `ute` `uti` `utm` `utp` `uts` `utt` `utw` `dlg` `are` `git` `ifo` `jrl` `gui` `pth` `fac` … | field tree |
| 2DA | `2da` | rows as objects, row label in `_row` |
| TLK | `tlk` | `strref` + `text` (+ `sound` when present) |
| SSF | `ssf` | 28 named creature sound-event StrRefs |
| LIP | `lip` | duration + mouth-shape keyframes |
| NCS | `ncs` | decompiled NSS (DeNCS-equivalent); `--disasm` / `-f json` for the instruction tree |
| LTR | `ltr` | single-letter name-generation probabilities |
| BWM | `wok` `dwk` `pwk` | vertices, faces, materials, area-transition edges |
| TPC | `tpc` | size, format, mipmaps, trailing TXI text (not pixels) |
| MDL | `mdl` | full model IR (nodes, meshes, controllers, animations); binary pairs a same-ResRef `.mdx` |
| WAV | `wav` `bmu` | kind, rate, channels (not samples) |
| Already text | `nss` `lyt` `vis` `txi` `ini` `txt` | passed through |

Containers (`key` `bif` `erf` `mod` `sav` `rim` `hak`) are indexed, not
printed as a blob — `kq ls` lists what is inside them.

TGA, DDS and other still-opaque types print
`<type, N bytes, no text form yet>` unless you use `--raw` or
`grep --include-binary`.

NCS defaults to decompiled NSS. Use `kq cat --disasm` or `-f json` for the
located instruction tree (`….instructions[123].name = "GetObjectByTag"`).

---

## Scripting

`--json` on any command. `ls` and `grep` emit one JSON object per line
(JSONL). `info`, `which` and `cache` emit one object. `kq graph` is text
unless `--json` is on the command line.

Exit codes (stable; scripts should branch on these, not on stderr text):

| Code | Meaning |
|------|---------|
| 0 | succeeded / matched |
| 1 | runtime error (I/O, truncated file, …) |
| 2 | bad command line (clap) |
| 3 | valid query, nothing matched |
| 4 | no install or path could be resolved |

Broken pipes (`kq ls | head`) are silent success, not an error.

---

## Environment

| Variable | Role |
|----------|------|
| `KQ_INSTALL` | default target path (same as `--install`) |
| `KQ_CACHE_DIR` | where index files are stored |

---

## What this is not

- Not a writer. `kq` does not patch, compile, or pack archives.
- Not an image or audio exporter. TPC/WAV metadata only.
- Not a Windows-only tool. It is an ordinary Rust CLI; it does not launch
  the game.

---

## License

MIT. See [LICENSE](LICENSE).
## Recovering NWScript includes

If a decompiler has turned shared functions into names like `sub1`, you can try
`kq recover-nss`. You need Python 3, `odynsscomp` on PATH, the game's
`nwscript.nss`, and a directory with its `k_inc_*.nss` files. Use the NCS
from the same module as the source. Two modules can use the same filename for
different scripts.

```sh
kq recover-nss yav50_suvspawn.nss --game 1 \
  --reference yav50_suvspawn.ncs --includes ./includes \
  --nwscript ./includes/nwscript.nss > candidate.nss
```

Use `--game 2` for TSL. Always redirect to a separate file. Your shell truncates
the destination before kq reads the source. The command prints raw NSS only
when the compiler reproduces every byte. Exit 3 means no proposal, 5 means
different bytes, and 1 means an input or compiler error.

If another archive has a script with the same filename, pass its path with
`--counterpart`. Keep `--reference` pointed at the NCS you're trying to
reproduce. For example, you can check a copy of `k_ai_master.nss` from
`scripts.bif` against the NCS from `global.rim`. The command checks the
counterpart in a temporary directory and leaves both inputs alone.

The matcher compares parameter types, calls, literals, and known layouts of
global variables. It infers local names from their initializers. A byte match
doesn't establish original spellings, comments, or include boundaries. Some
older scripts call engine routines with fewer parameters than the shipped
declarations specify. Keep alternate declarations separate and record which
file you used when reporting a match.

Use `--profile` to test a historical engine declaration. The default is
`stock`. The read-only MCP call accepts the same values in `profile`. Each
alternative changes declarations in a temporary copy of the specified
`nwscript.nss`. kq rejects the wrong game or an unexpected signature.

| Profile | Game | Declaration used for the comparison |
| --- | --- | --- |
| `conversation` | K1 | ActionStartConversation without bUseLeader |
| `conversation-5` | K1 | ActionStartConversation through bIgnoreStartRange, before the six ignored objects and bUseLeader |
| `party-gui` | K1 | ShowPartySelectionGUI with the exit script only |
| `nw-dialog` | K1 | StartConversation with no arguments at action 255 |
| `nw-spells` | K1 | ResistSpell, GetIsReactionTypeFriendly and nine spell constants |
| `action-bark` | K1 | ActionBarkString with a target object before the string reference |
| `endgame` | K1 | EndGame without the later GUI parameter |
| `party-object` | K1 | AddPartyMember and RemovePartyMember at actions 569 and 570, each taking one object |
| `join` | K1 | AddPartyMember with one creature argument |
| `module` | K1 | StartNewModule with a waypoint and two movie arguments |
| `pazaak` | K1 | PlayPazaak without the opponent object |
| `bark` | TSL | BarkString with the creature and string reference |
| `alignment` | TSL | AdjustAlignment without bDontModifyNPCs |

Keep the profile with your results. A script verified with `join`, for
example, may fail to compile with the current two-argument AddPartyMember.
Recovery exits 3 when a clean second pass has no proposal.

`party-object` verifies the original source unchanged. The shipped
`k_act_bastadd` and nine companion removal scripts call GetObjectByTag and
pass its result to a single party function. Their NCS files use slots 569
and 570, which the retail table assigns to MusicBackgroundGetBattleTrack
and GetHasInventory. This profile ends the temporary table after those two
reconstructed party calls. It prints the input unchanged on an exact match.
Use it for archival comparison only. The retail engine still uses its own
action table.

The `nw-dialog` profile verifies the unchanged `nw_g0_conversat` source.
For `nw_s0_lghtnbolt`, start with the original BIF source and run
`recover-nss --profile nw-spells --emit-spells-include`. In Kotor MCP use
`profile` set to `nw-spells` and `emit_spells_include` set to `true`.
Save the verified output as `nw_i0_spells.nss` in the include directory,
then rerun with the same profile and omit the emit flag. The section
banner identifies the include. The BIF source uses a two-second beam,
while the NCS stores 3.0. Recovery keeps the three-second duration.
These profiles reconstruct only the declarations needed for comparison.
The retail engine assigns different functions to some of these slots.

For the historical K1 layouts, copy `k_inc_plot_old.nss`, `k_inc_util_old.nss`
`k_inc_tat_old.nss` and `k_inc_man_old.nss` from the scripts checkout into the working include
directory with the stock K1 files. For the six Dreshdae scripts, add
`k_inc_kor33.nss` from M33AA. For TSL's secret tomb, use the three
`k_inc_kor_*.nss` helpers from 711KOR. One version records two quest journal
updates that the other omits. The shared party recovery helper is
`k_inc_revive.nss` in TSL's vanilla Scripts directory.

The early Lehon and mystery box scripts share a nine-field combat record.
Add `k_inc_gen_leh.nss`, `k_inc_util_leh.nss`, `k_inc_walk_leh.nss` and
`k_inc_walk_box.nss` to the K1 includes. The two waypoint routines use
different distance functions and print different messages. The recovery
command checks the global declarations before choosing a routine.

For the earlier Star Map and landing scripts, add `k_inc_map_old.nss` and
`k_inc_land_old.nss`. The first keeps the shorter Star Map diagnostic. The
second restores the landing movie for planet 45. Both use the shipped
includes for the functions that stayed the same.

For early Taris waypoint tests, include `k_inc_tar_early.nss` and
`k_inc_flag_early.nss` in the include directory. The Ebon Hawk swoop scripts
use the same eleven globals with a different getter. Add `k_inc_util_swp.nss`
and the shipped BIF copy of `k_pebn_swoop.nss`, then select `--profile module`.
The two module copies use four arguments for each of their 38 transitions.

For the Tomb of Ajunta Pall, copy `k_inc_kor37.nss` from M37AA into the
K1 include directory. The droids read their animation from the global after
the utility table. The two replica sword scripts check each party member
independently. The real sword stops at the first match. The Shaardan
conversation also needs the `conversation` profile.

For the Tomb of Naga Sadow, add the reconstructed module include
`k_inc_kor39.nss` to the K1 include directory. Recovery looks for the
utility globals followed by all ten pillar coordinates and facing values.
If the AI globals come first, the generated script includes the AI library
first too. Some encounters need `k_inc_gen_early.nss`. Use the matching
module NCS even when the script name starts with a different area prefix.

The two Leviathan `k_plev_corpse1` scripts use `action-bark`. Their bytecode
passes OBJECT_INVALID before the string reference in source order. For the
Rakatan mystery box death scripts use `endgame` with `k_inc_util_old.nss`.
For party scenes kq tries a literal `-1` when NPC_PLAYER compiles to a
single constant and the original negates 1. Some of these scenes also need
the `conversation` profile.

For the Endar Spire, copy `k_inc_end_door.nss`, `k_inc_end_trask.nss`,
`k_inc_gen_door.nss`, `k_inc_gen_trask.nss`, `k_inc_sup_end.nss` and
`k_inc_util_old.nss` into the K1 include directory. The door script uses
TRASK_DOOR_JAMMED at state 16. The later dialog script logs state changes.
For numeric state checks and updates, recovery also tries the unique name
for that value in the shipped `k_inc_end.nss`.

For K1 Gamorrean and rakghoul scripts, use a separate include directory per
Taris module. Start with the K1 includes and add `k_inc_gen_early.nss` for
Lower City combat scripts. Run `recover-nss --emit-creature-include` with the
flattened source and its module NCS. In Kotor MCP, set `emit_creature_include`
to `true`. Save the verified output outside the include directory, then move
it there as `k_inc_tar_cre.nss` and rerun without the flag to get the caller.
The four modules use different tags, distances or idle actions. If the header
doesn't match the caller's version, the Taris rule skips it.

For K1 treasure containers, put the stock treasure include and the reconstructed
`k_inc_util_old.nss` in a working directory. Run the original caller through
`recover-nss` with `--emit-treasure-include` to print the earlier loot table.
The MCP equivalent is `emit_treasure_include: true`. The command checks every
item name in order, recovers the roll ranges and compiles the caller with
the generated include. Save successful output as `k_inc_tres_old.nss` in
that directory, then rerun without the flag to recover the caller. Redirect
the first output outside the include directory to avoid creating an empty
file there before verification.

For earlier K1 combat scripts, add `k_inc_gen_base.nss`, `k_inc_gen_early.nss` and the corresponding
`k_inc_end_early.nss`, `k_inc_man_early.nss` and `k_inc_unk_early.nss` files.
These versions omit seven diagnostic calls. They also differ in how they
check Valor effects and handle a failed grenade selection. The stock files
remain available for later scripts. The intermediate version uses
`k_inc_gen_mid.nss` and `k_inc_tat_mid.nss`. It retains the shield and
grenade messages while omitting the three Valor messages.

For TSL, give `--game 2 --emit-treasure-include` a flattened caller and a
directory with the shipped TSL includes. The command uses `k_inc_treas_k2.nss`
to reconstruct the earlier saber rolls for types 141, 142 and 143. The crystal
roll still skips cyan. If the original NCS matches, save the output as
`k_inc_tres_old.nss` in the TSL directory and rerun without the emit flag.
Keep the K1 and TSL include directories separate. Their earlier treasure
headers share a filename and contain different code.

For the vanilla 702KOR script `a_open_vash_cage.nss`, also put the shipped
`a_give_quest_ls.nss` in the include directory. The same emit flag produces
`k_inc_tres_702.nss` for this caller. Save it under that name and run again
without the flag. The reference initializes the same 43 globals twice and
uses separate color rolls for sabers and crystals. The include name is inferred.

For `a_sion_end.nss`, use the NCS from 702KOR. The recovery code reads the
locations, stored actions and switch cases directly from that reference.
The waypoint version in the source archive describes a different scene revision.

For older TSL combat scripts, put the reconstructed `k_inc_ai_base.nss`,
`k_inc_ai_old.nss`, `k_inc_ai_alt.nss` and `k_inc_grenade.nss` alongside the shipped TSL includes
in a separate working directory. Pass it to `--includes`. The matcher follows
calls from the combat round routine, including recursive calls back from the
healer. It tries the shipped routines and the two recovered versions against
the same reference. The two versions differ in whether a party member with
pending combat actions returns early. Their filenames are inferred.

### Finding possible module includes

Run `kq nss-families /path/to/K1/Modules` on one game's decompiled source tree.
It reads `Modules/<module>/*.nss` and prints JSON. It needs Python 3.8 or
newer. The command doesn't change your files.

For each helper named like `sub1`, the scan compares the signature and body
tokens. It ignores comments and normalizes local subroutine numbers. Two calls
to different numbered helpers can still match if their positions agree. Check
the called functions and global declarations before extracting shared code.

Each module contributes one copy of each distinct source text with a parsed
helper. The report counts a helper once per script, even if it appears twice.
It reports clusters with at least three scripts and a one-sided hypergeometric
p-value of at most 0.05 after Bonferroni correction across all helper and module
pairs in this run. `lift` divides the within-module frequency by the frequency
across the examined scripts. Related script templates can inflate both the
count and the apparent significance. These numbers help prioritize review.
They don't give the probability that the original authors used an include.

Compile every affected caller against the corresponding archive's NCS before
accepting changes. If several modules have the same filename, keep each copy
separate. A new include's filename and symbols are inferred unless an original
source or another independent record confirms them.
