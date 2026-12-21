# kq user guide

This is the end-user manual for `kq`: what it is for, how to point it at a
game, and how each command behaves. The [README](../README.md) is the short
version of the same story.

## Who this is for

Anyone who already has Knights of the Old Republic or The Sith Lords
installed and wants to *look* at that install without extracting archives
by hand:

- finding which copy of a resource the game will load
- reading a creature, dialogue, 2DA, or talk-table entry as text
- searching scripts and dialogue for a tag, a StrRef, or a function name
- piping that text into `rg`, `jq`, or a script

You do not need to know Rust. You do need a KotOR install (or a single
`.mod` / `.utc` / folder of loose files) and a `kq` binary.

## Install the tool

macOS / Linux:

```bash
curl -LsSf https://github.com/kolto-labs/kq/releases/latest/download/install.sh | sh
```

Windows:

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/kolto-labs/kq/releases/latest/download/install.ps1 | iex"
```

`wget -qO- …/install.sh | sh` works if you do not have `curl`. Linux x86_64
downloads a binary; other platforms use `cargo` when it is installed.

```bash
cargo install --git https://github.com/kolto-labs/kq --locked
```

From a checkout: `cargo build --release`. Cargo/source builds need
[Rust](https://rustup.rs/) 1.82+.

Query commands never modify the game folder (except maintaining an optional
index cache; see [Caching](#caching)). Write commands (`set`, `unset`, `add`,
`new`, `import`, `rm`) target `Override` by default, back up any overwritten
file under your local data directory (`kq/backups/<install-id>/<UTC>/`) unless
`--no-backup` is passed, support `--dry-run` previews, and report whether the
written file is effective or shadowed (see [Editing](#editing)).

## Point it at something

`kq` needs a *target*. That can be:

- a full install (a directory that contains `chitin.key`)
- a standalone capsule (`.erf` / `.mod` / `.sav` / `.rim`)
- a folder of loose resource files
- one resource file (`.utc`, `.ncs`, `.2da`, …)

Resolution order:

1. `-i` / `--install PATH`
2. `KQ_INSTALL`
3. walk upward from the current directory until `chitin.key` is found

```bash
kq -i /path/to/Steam/steamapps/common/swkotor info
export KQ_INSTALL=/path/to/swkotor
kq ls -t dlg -n 5
```

If you `cd` into `Override/` (or any subdirectory of an install) and run
`kq` with no `-i`, it still finds the install root. That is deliberate:
`kq ls` from inside Override should list the *game*, not surprise-index
only that folder.

To index just one folder or file, name it with `-i`:

```bash
kq -i ./Override ls                  # still the whole install (directory inside one)
kq -i ./Override/n_bastila.utc cat n_bastila
kq -i ./modules/danm13.mod ls
```

A missing or bogus path exits with code **4**.

## The mental model

KotOR stores most content as *resources*: a 16-character ResRef plus a
type (`utc`, `dlg`, `2da`, `ncs`, …). Those resources live in:

| Place | Typical path | Wins over |
|-------|----------------|-----------|
| Override | `Override/*.utc` | everything |
| Module CURRENTGAME rim | `modules/danm13.rim` (IFO/ARE/GIT) | `.mod` |
| Module `.mod` | `modules/danm13.mod` | `_s.rim` / `_dlg.erf` |
| Module script rims | `danm13_s.rim`, `danm13_dlg.erf` | lips / packs / BIFs |
| Lips | `lips/*.mod` | texture packs |
| Texture packs | `texturepacks/swpc_tex_*.erf` | `rims/` |
| Global rims (K1) | `rims/*.rim` | streams |
| Streams | `streamwaves/`, `streammusic/`, … | chitin |
| Base game | `chitin.key` → `data/*.bif` | (nothing; lowest) |
| Talk table | `dialog.tlk` at the install root | (its own name only) |

`kq` indexes every one of those places. When two resources share a name,
`which` shows the whole chain: `*` is the copy the game loads, and the
other lines say `(overshadowed)`. `ls --loaded` and `grep --loaded`
keep only that copy.

Every listed path is relative to the install root. An archive
(`.mod` / `.rim` / `.erf` / `.bif` / `.hak` / `.sav`) is a folder:

`modules/end_m01aa.mod/end_trask.utc`, `data/2da.bif/appearance.2da`,
`Override/appearance.2da`. `--from` still matches the container label
(`end_m01aa.mod`, `data/2da.bif`), not that virtual path. A bare archive
name (`2da.bif`) also works when only one container has that name.

A *module* is usually `name.rim` + `name_s.rim` + `name_dlg.erf`, or one
`name.mod` that replaces the trio. `-m danm13` selects that combined
root; the `.mod` still overshadows the three pieces, and Override
overshadows the `.mod`.

## Command recipes

### What is in this install?

```bash
kq info
kq info --by-type
kq info --json | jq '.resources, .modules'
```

### Where is appearance.2da, really?

```bash
kq which appearance.2da
```

```
* Override/appearance.2da              102106 bytes
  rims/global.rim/appearance.2da         98610 bytes
  rims/miniglobal.rim/appearance.2da     98610 bytes
  data/2da.bif/appearance.2da            98610 bytes
```

`*` is the file the engine will open. The other lines are copies that
never load unless you delete or rename that file. They print
`(overshadowed)`.

### List Bastila-related creatures in Dantooine

```bash
kq ls bastila -t utc -m danm13
```

Bare `bastila` is a substring. `'n_bast*'` is a glob.

### Read a creature

```bash
kq cat n_bastila.utc
kq cat n_bastila.utc -f gron | rg Tag
kq cat n_bastila.utc --json | jq '.Tag'
```

`outline` is for people. `gron` is for `rg` (every line carries its own
address). `json` is for `jq`.

To read an overshadowed copy, not the one the game loads:

```bash
kq cat appearance.2da --from 'data/2da.bif'
```

### Compare, patch, merge

```bash
kq delta n_bastila.utc --shadow
kq diff original.ncs rebuilt.ncs
kq diff -u before.nss after.nss -o changes.diff
kq diff -U5 --disasm original.ncs rebuilt.ncs
kq diff --hex original.ncs rebuilt.ncs
kq diff --stat appearance.2da --shadow
kq --text delta appearance.2da --from Override --against 'data/2da.bif'
kq delta n_bastila.utc --other /path/to/vanilla -o change.json
kq patch n_bastila.utc change.json
kq merge stock.utc mine.utc theirs.utc
```

Use `-u`, `--unified`, `--udiff` or `--format=udiff` for a unified diff.
The default is three context lines. Set `-U0` for changed lines alone,
or `--unified=5` for five lines of context. Choose `--diff-algorithm`
from `myers` (default), `patience` or `lcs`. Use `--stat` for a summary
or `--numstat` for tab-separated counts of additions and deletions.
Identical views emit nothing and exit 0. Differences exit 5.

Line reports compare decoded text, including decompiled NCS source, or
pretty-printed JSON for structured data. `--disasm` shows one NCS
instruction per line. If two NCS files have identical displayed content
and different bytes, the report falls back to hex. `--hex` always compares
raw payloads in 16-byte rows. A unified patch applies to the displayed
text. Keep the default structural JSON for `kq patch`.

MCP clients can request `format` (`unified`, `udiff`, `stat` or `numstat`),
`context`, `diff_algorithm`, `disasm` and `hex` through `kq_delta`.

`delta` compares decoded JSON (`content` only, unless `--envelope`). It is
not a git wrapper: the document is `kq-delta-1` (JSON Patch ops). `patch`
applies that document. `merge` is a three-way merge; leftover conflicts are
`_conflict` objects. Exit `5` means “they differ” or “unresolved conflicts”.

The aliases `diff` and `compare` run `delta`. Two NCS inputs also get a
full byte comparison under `ncs`, including the header and trailing bytes.
Check `equal` for the overall verdict and `ncs.exact` for byte identity.
Decoded patch operations can be empty even when the byte streams differ.

`--from` matches the container label `which` prints, or its bare file
name when that is unambiguous (`--against 2da.bif`). A name that matches
no container is an error that lists where the resource is.

### Git-style comparisons

`kq diff`, `kq compare` and `kq delta` resolve the same inputs. The
default is structural JSON. Line reports use the decoded representation.
Use `--no-index` when you want a direct filesystem comparison, including
original encodings, binary patches or directory trees.

| Question | Example |
|---|---|
| What would undo this change? | `kq diff -R a.utc b.utc` |
| Did any decoded fields change? | `kq diff --quiet a.utc b.utc` |
| How many lines changed and where? | `kq diff --stat -p -U4 a.nss b.nss` |
| Which words changed in this function? | `kq diff -W --word-diff a.nss b.nss` |
| Does the change survive whitespace filtering? | `kq diff -w a.nss b.nss` |
| Did the count of a particular call change? | `kq diff -SGN_WalkWayPoints a.nss b.nss` |
| Did either side change an instruction containing this text? | `kq diff --disasm -G 'JZ|JNZ' a.ncs b.ncs` |
| Did the edit introduce whitespace errors or conflict markers? | `kq diff --check a.nss b.nss` |
| Which files were moved or copied? | `kq diff --no-index -M -C --name-status old/ new/` |
| Can Git apply a patch for the actual bytes? | `kq diff --no-index --binary old/item.ncs new/item.ncs -o item.patch` |

The built-in renderer supports `-p`, `--patch-with-stat`, `--shortstat`,
`--name-only`, `--name-status`, `-z`, `--src-prefix`, `--dst-prefix`,
`--default-prefix`, `--no-prefix`, `--line-prefix` and global `--color`.
Output files stay free of automatic terminal colors. `-R` swaps inputs after
resolution, so it also works with `--shadow`. Exit 5 indicates a selected
difference, or a new problem under `--check`. Exit 0 means none. Filtering
can hide changes. Use the default NCS report to test byte equality.

Advanced modes require Git on PATH. They run `git diff --no-index` with
external helpers and text conversion disabled. For decoded comparisons
only the two rendered views enter a temporary directory. Git receives
the paths directly for explicit `--no-index`. Its algorithms include
histogram, minimal, anchored and patience. LCS is native only. See
`kq diff --help` for the whitespace, matching, context, color and tree
options. Git-specific history, staging, submodules, custom diff drivers
and arbitrary option forwarding are outside the resource model.

For archives and installations use `module-diff` and `install-diff`.
Both accept `-R`, `--quiet`, `--name-only`, `--name-status`, `-z` with a
name report, `--stat` (payload sizes), `--shortstat` and `--diff-filter`
(`AM` selects added or modified, `d` excludes deletions). Keys include
resource type. A renamed ResRef counts as a deletion and an addition.

MCP uses `kq_delta`, `kq_module_diff` and `kq_install_diff`. Select a
report with `format`, e.g. `name-status`. Use snake_case keys such as
`ignore_space_at_eol`, `word_diff`, `diff_regex`, `pickaxe`, `reverse`,
`no_index` or `diff_filter`. Repeated anchors and ignored line patterns
accept arrays. Empty or quiet results carry `different` and `exit_code`.
MCP does not write patch files. Large text responses are subject to the
server's usual truncation, so save complete patches from the CLI.

### Search dialogue for a speaker

```bash
kq grep Bastila -t dlg -n 10
```

Hits look like:

```
modules/danm13.mod/22aa_zaalb01_01.dlg 22aa_zaalb01_01.dlg.EntryList[10].Speaker = "Bastila"
```

The first column is the install-relative path (archive as a folder);
the rest is a self-locating field path. You can paste that field path
into a later `jq` query after `--json`.

### Search compiled scripts

```bash
kq grep GetObjectByTag -t ncs
kq grep --ignore-case cdx_il -t ncs
```

NCS is shown as a disassembly: constants, jumps, and engine calls. When
available, names from `nwscript` are included (`GetObjectByTag` is routine
200). This is **not** recovered source. It is enough to find a tag or a
function.

Engine function names come from the game's `nwscript.nss`, which kq does not
ship. Pass `--nwscript FILE`, or `-i` to an install that has one. Without
either, kq still shows the disassembly with numeric routine IDs.

`--ignore-case` has no short flag. `-i` is `--install` on every command.

### Reconstruct NWScript

Install odynsscomp on PATH or set `KQ_ODYNSSCOMP`. Supply the corresponding
game table and repeat `--include-dir` for ordered library roots.

```bash
kq reconstruct --game k1 --nwscript nwscript.nss --include-dir headers --diff example.nss
kq reconstruct --game k2 --nwscript nwscript.nss --candidate proposal.nss original.ncs
kq reconstruct --game k1 --nwscript nwscript.nss --include-dir headers --out-dir edits --report-out results.json --check-idempotency 500 scripts
```

An NSS input alone uses a local compilation as its reference. For a direct
binary comparison supply the NCS as input or use `--authoritative-ncs` with
a single NSS file. `--candidate` checks existing proposed source first.
Directory exports are sparse. Keep the originals and headers when applying
changes. For read-only MCP use `kq_reconstruct`. See the
[comparison and replay guide](reconstruction/strategy-comparison.md).

### Search texture TXI strings

```bash
kq grep proceduretype -t tpc -l
```

TPC output includes header metadata and the embedded TXI. For a native
flipbook, `kq cat texture.tpc` also shows the frame dimensions, frames per
second, grid, and mip levels per frame under `flipbook`. The top-level
`mipmaps` still reports the header value. When the texture uses the legacy
`fp` spelling, `uses_legacy_rate` is true.

### What does the game never reach?

```bash
kq graph
kq graph --format summary
kq graph --format lists
kq graph --format tree
kq graph --json | jq '.unused.count, .overshadowed.count'
kq graph -t utc
kq graph end_m01aa
```

One command, `kq graph`, reports used, unused, and overshadowed copies.

1. Catalog every ResRef in the install, and every `dialog.tlk` row.
2. Scan GFF, 2DA, NCS, SSF, layouts (not textures or audio) for ResRef
   tokens and Holocron-style StrRefs (`CExoLocString`, 2DA name/desc
   columns, SSF events). NCS `CONSTS` strings count, so a script that
   hardcodes a `.dlg` name will mark it.
3. Seed the graph from names the engine itself opens — talk files, the
   2DAs hardcoded in the exe, default `k_def_*` / `k_hen_*` scripts, plus
   `StartingModule=` in the ini. A module *folder* is not a ResRef: K1
   `end_m01aa` enters that module's `module.ifo` and `m01aa.git` (and
   are/lyt/vis), not a file named `end_m01aa`. `StartNewModule("danm13")`
   does the same for later areas. **Not** every folder under `modules/`,
   and **not** `rims/`.
4. Breadth-first walk over *resource ids*, not shared ResRef strings.
   Every module has a `module.ifo`; they are not one node. Unused means
   the copy the game would load, that the walk never entered.
   Overshadowed copies are listed separately (`hidden_by` in JSON).
   `.nss` is omitted (the engine loads `.ncs`).

Default text is three counts (`used` / `unused` / `overshadowed`), then
unused paths, overshadowed paths (`hidden by …`), and unused talk-table
rows. `--format lists` also prints used paths. `--format tree` is the
reachability tree, then unused / overshadowed. `--format summary` is
counts (and unused-by-type unless `-t`). `-q` prints paths only. JSON
(`--json`) uses `status` of `used`, `unused`, or `overshadowed`.
`kq graph NAME` zooms one ResRef or module root.

What this is good for: unused creature/item/placeable templates,
dialogue files the walk never entered, scripts nothing live calls, and
unused TLK rows that might be worth restoring.

What it is not: a play-through. `GetObjectByTag("foo" + bar)` will not
mark `foobar` used. Fonts hardcoded only in the TSL exe are not seeded.
Textures, models and audio stay in the report unless `--no-assets`.

### One archive, no install

```bash
kq -i ~/kotor/modules/danm13.mod info
kq -i ~/kotor/modules/danm13.mod ls -t git
kq -i ~/kotor/modules/danm13.mod cat m13aa.git -f gron | rg Tag
```

## Output formats in more detail

`kq cat` and the projection `kq grep` searches are the same tree:

- **GFF** becomes a JSON object of fields. Localized strings keep
  `{ "strref": N, "substrings": … }`. Vectors stay arrays.
- **2DA** becomes an array of row objects. The row label is `_row`
  because it is not always the numeric index.
- **TLK** becomes an array of `{ strref, text, sound? }` in StrRef order.
  The text is decoded in the code page of the header's language id:
  Windows-1252 for English, French, German, Italian and Spanish,
  Windows-1250 for Polish, and the Windows code pages for Korean, Chinese
  and Japanese. A table that claims a Western language but is mostly
  Cyrillic (such as a Russian fan translation) is read as Windows-1251,
  with a warning on stderr.
- **NCS** becomes `{ declared_size, instructions: [{ offset, op, … }] }`.
  ACTION calls include `routine` and `argc`. When `nwscript.nss` is available
  (see `--nwscript`), they also include `name`.
- **SSF** is a map of event name → StrRef (`-1` means no sound).
- Plain text formats (`nss`, `lyt`, `vis`, `txi`) are line arrays in
  gron (`file.nss[12] = "…"`) and a single string in JSON.

Gron quotes strings as JSON, so a value that contains a newline cannot
break the one-leaf-per-line rule.

## Filters

`-t`, `-m`, and `-s` are repeatable and combine as AND across kinds
(type AND module AND source) and OR within a kind (`-t utc -t utd`).

Unknown `-t` values are an error (exit 1), not a silent empty list.

`--loaded` keeps only the copy the game would load after filtering. Use
it when you care about what actually loads, not about every copy.

## Caching

First `info` / `ls` / `which` / `cat` / `grep` on a full install builds
an index (a few seconds on a retail K1 tree). Later runs reuse it.

- Location: `$KQ_CACHE_DIR` if set, otherwise the platform cache dir
  (`~/.cache/kq` on Linux, similar on macOS/Windows).
- Invalidation: schema version + a fingerprint of file names, sizes, and
  modification times. Editing a file in Override invalidates the cache.
  Editing *inside* a BIF without changing its size or mtime will not
  (that is the same trade-off as “don't hash 1.3 GB on every run”).
- `--refresh` rebuilds and **writes** the new index (it used to discard
  the rebuild; it no longer does).
- `--no-cache` neither reads nor writes.
- `kq cache status` / `kq cache clear` inspect or wipe the directory.

Standalone targets skip the cache. One file or one `.mod` is already a
cheap parse.

## Exit codes

| Code | When |
|------|------|
| 0 | The command did what you asked (including “printed the resource”). |
| 1 | I/O or a malformed file the command could not recover from. |
| 2 | Clap rejected the command line. |
| 3 | The query was valid and matched nothing (`ls` empty, `grep` no hits, `which`/`cat` unknown name). |
| 4 | No install / file / folder could be resolved. |
| 5 | `delta` found changes, or `merge` still has conflicts. |

`grep` of a large install can skip individual corrupt resources (they
do not crash the process). Each one becomes a per-file error, not a panic.
A 2DA that kq cannot read is always an error; kq never guesses at its rows.

## Limits (honest)

- **Editable formats.** `kq` writes GFF-family files (including K1/K2 templates, dialogues, areas, and modules), 2DA tables, `dialog.tlk`, SSF soundsets, and ERF/MOD/RIM/SAV archives. LIP tracks use whole-file import and export. Use `ltr-edit` to change selected name-generation probabilities in a native KotOR LTR.
- **NCS is disassembly.** You will see `CONSTS "cdx_il"` and
  `ACTION GetObjectByTag`, not the original `.nss`.
- **MDL is a full model tree.** ASCII, JSON, and binary (paired with the same-ResRef `.mdx`) share one IR: nodes, meshes, controllers, animations. There is no binary writer yet.
- **TPC / WAV are metadata.** No PNG or PCM export.
- **TGA / DDS / MVE / BIK** have no decoder yet.
- **TSL ACTION names** are used as a superset of K1. Shared routine ids
  (0–767) match; TSL-only ids exist only in TSL.

## Editing

Every editing verb follows `kq <verb> <TARGET> [PATH] [VALUE] [flags]` and accepts ResRefs inside an install, standalone files, or `--from <CONTAINER>`.

### Path syntax

- **GFF**: dot-bracket `ClassList[0].ClassLevel` or TSLPatcher backslash `ClassList\0\ClassLevel`, with optional trailing `(strref)` or `(lang0)` for `ExoLocString` fields. Creating a missing field requires `--type` (`Byte`, `Short`, `Int`, `Float`, `ExoString`, `ResRef`, etc.).
- **2DA**: `<row>.<column>` (`0.cost`) or `@<rowlabel>.<column>` (`@0.cost`). `unset` clears a cell to `****`.
- **TLK**: `<strref>.<field>` (`text`, `sound`, `sound_length`, `volume_variance`, `pitch_variance`, `flags`).
- **SSF**: exact `ENTRY_LABELS` name, case-insensitive (`Battlecry 1`, `Low health`).

### Destinations, backups, dry-run, and precedence

- **Default destination**: editing a ResRef in an install writes to `Override/` (`--to override`) unless `--to module:<name>` or `-o FILE` is specified. Editing a standalone file requires `--in-place` or `-o` so encoded binary is never dumped to your terminal.
- **Atomic writes & backups**: writes go through a temporary file in the destination directory and atomically replace the target. Existing files are backed up to `<data_local_dir>/kq/backups/<install-id>/<UTC>/` unless `--no-backup` is passed.
- **`--dry-run`**: previews changes as a `kq-delta-1` diff of old vs new values without touching disk.
- **`effective` vs `shadowed_by`**: after writing into an install, `kq` updates the index cache and checks `which` precedence, warning if a copy elsewhere (such as `Override/` when you wrote `--to module:<name>`) shadows your edit.

### Name-generation probabilities

```sh
kq ltr-edit names.ltr '[{"position":"start","letter":"a","chance":0.25},{"context":"ab","position":"end","letter":"e","chance":0.75}]' -o updated.ltr --dry-run
```

Omit `context` for the single-letter table. One preceding character selects the double-letter table. Two preceding characters select the triple-letter table. Each entry specifies `start`, `middle`, or `end`, a resulting letter from the KotOR alphabet (`a` through `z`, apostrophe and hyphen), and a chance from 0 to 1. Edits apply in list order and every other probability keeps its original bits. Remove `--dry-run` to write the destination. To overwrite an existing destination without a backup, pass `--no-backup`.

The CLI also accepts `@FILE` or `-` in place of the JSON array. The MCP tool `kq_ltr_edit` accepts that same array as `edits`, plus `input`, `output`, `dry_run`, and `no_backup`.

### Lossless export & import (`kq-typed-1`)

Use `kq export <TARGET> --format typed` and `kq import <FILE>` for full-file round-trips without losing GFF integer widths or `ExoString`/`ResRef` distinctions. For 2DA tables, `--format csv` exports RFC-4180 CSV that `kq import` converts straight back into native `.2da`.

Nonfinite GFF floats use a bits object, such as `{"bits":"0xffc01234"}`.
This keeps the sign and payload of infinity and NaN. Single-precision
fields and Position or Orientation components use eight hex digits.
A Double uses sixteen. Finite values keep their ordinary JSON numbers.
TLK sound lengths use the same eight-digit representation for nonfinite
values. Missing or null sound lengths still read as zero.

For an Odyssey LIP track, export `kq export signal.lip -o signal.json`, edit the duration and keyframes, and run `kq import signal.json -o signal.lip`. For MCP, use `kq_export` to read the typed JSON and `kq_import` with the path to the edited JSON file.

```json
{
  "schema": "kq-typed-1",
  "format": "LIP",
  "length": 1.25,
  "keyframes": [
    { "time": 0.0, "shape": 0 },
    { "time": 0.5, "shape": 7 },
    { "time": 1.0, "shape": 0 }
  ]
}
```

Set `length` to the duration in seconds of the matching voice-over. Each `time` is a second offset from the start. Import preserves keyframe order and timing by default, including stock tracks outside authoring rules. For authored tracks, pass `--validate-timeline` (MCP `validate_timeline: true`) to require a nonnegative duration and nondecreasing keyframe times within that duration. Shape IDs are raw bytes from 0 through 255. The same optional check applies to typed and native imports. Empty or truncated native files remain invalid.


### Coming from Unity / Unreal / Roblox / Minecraft

| Engine concept | `kq` equivalent |
|---|---|
| Unity Inspector edits | `kq cat` / `kq set` |
| Prefab | UTC/UTP template, `kq new --from` |
| AssetBundle / Package | `.mod` / `.erf` via `kq pack` |
| Unreal Content Browser | `kq ls` / `kq which` |
| uasset import / export | `kq import` / `kq export` |
| Roblox `Instance.new` / Properties | `kq new` / `kq set` |
| Minecraft resource pack override | `Override/` folder |
| Minecraft `/data modify` | `kq set` |

## Environment reference

```
KQ_INSTALL=/path/to/swkotor     # default --install
KQ_CACHE_DIR=/tmp/kqcache       # override cache location
```

## Global flags

```
-i, --install <PATH>    target (also KQ_INSTALL)
    --json              JSON / JSONL instead of text
    --color <WHEN>      auto | always | never
    --no-cache          do not read or write the index cache
    --refresh           rebuild the index and replace the cache
-h, --help
-V, --version
```

These apply to every subcommand. Subcommand flags never reuse `-i`.

## AI assistants

Cursor, Claude Code, Copilot, Gemini CLI, and OpenCode can load the same
contract. See [Using kq with AI agents](ai-agents.md).
