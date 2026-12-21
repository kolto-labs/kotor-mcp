# kotor-mcp (`kq` cli)

**Query and edit a Knights of the Old Republic installation like it was plain text.**

**kotor-mcp**, hereby referred to as the cli `kq`, is a command-line tool that treats a KotOR (or KotOR II) game folder as
structured, searchable, and editable data. It reads and modifies the game's
archives and resources cleanly, and answers questions the way `rg` answers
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

Full walkthrough, recipes, and format notes: **[User guide](docs/user-guide.md)**. Interactive MCP setup for Claude, Gemini, ChatGPT, and Cursor: **[kolto-labs.github.io/kotor-mcp](https://kolto-labs.github.io/kotor-mcp/)**.

---


## Compile and patch with installed tools

```sh
kq -i /path/to/game compile example.nss --dry-run
kq -i /path/to/game compile example.nss
kq -i /path/to/game mod install /path/to/mod/tslpatchdata --dry-run
kq -i /path/to/game mod install /path/to/mod/tslpatchdata
```

Install the compiler and patcher with Cargo, or put compatible binaries on
your PATH.

```sh
cargo install --locked --git https://github.com/kolto-labs/odynsscomp --rev 872142da7714f5ba81393a55cd0b5e0eb59f4656 odynsscomp-cli
cargo install --locked --git https://github.com/kolto-labs/OdyPatcher --rev 3d0111ec6d75ccd7f1e38146a7d44cb2ae0f935d --no-default-features --features nss-compiler odypatcher
```

Set `KQ_ODYNSSCOMP` or `KQ_ODYPATCHER` on the kq process to select an
executable explicitly.

The compiler stages the effective NSS files from the index. When you
pass a loose source file, headers beside that file take precedence. Use `--nwscript FILE` to supply an explicit
engine routine table and `--game k1` or `--game k2` with `--output FILE`
for standalone compilation. Install output defaults to Override and keeps
a backup of any file it replaces.

Mod install dry-runs patch a temporary copy of the install and package.
The report lists changed files and the effective indexed copy of each
resource found in those files. Use `--namespace N` for a zero-based
namespace index. Live installs report the backup directories created by
OdyPatcher. The install preview requires space for the temporary copies.

MCP exposes these commands as `kq_compile` and `kq_mod_install` when
write tools are enabled.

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
- **read, edit, create, export, import, and pack** GFF, 2DA, TLK, SSF, and
  ERF/MOD/RIM/SAV resources (`kq get`, `kq set`, `kq unset`, `kq add`, `kq new`,
  `kq export`, `kq import`, `kq pack`, `kq unpack`, `kq rm`)
- **build** an Odyssey area walkmesh from indexed triangles (`kq walkmesh-build`)

Install writes go to `Override` by default with automatic backups under your
local data directory and report whether the result is `effective` or shadowed
by another container. Resource edits preview a `kq-delta-1` diff with
`--dry-run`.

---

## Install

### Standalone installer

macOS and Linux:

```bash
curl -LsSf https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.sh | sh
```

If you do not have `curl`:

```bash
wget -qO- https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://raw.githubusercontent.com/kolto-labs/kotor-mcp/main/scripts/install.ps1 | iex"
```

Set `KQ_VERSION=v0.4.0` to install from a specific release. The installer uses
a prebuilt binary when one is available for your platform and builds from
source otherwise ([Rust 1.82+](https://rustup.rs/)). Set `KQ_INSTALL_DIR` to
choose the destination directory.

### Cargo

```bash
cargo install --git https://github.com/kolto-labs/kotor-mcp --locked kq-cli
```

From a checkout: `cargo build --release` → `target/release/kq`.

KotOR / KotOR II themselves are **not** bundled. Point `kq` at an install you
already have.

### AI agents (MCP server and plugin)

`kq mcp` runs kq as a [Model Context Protocol](https://modelcontextprotocol.io) server over stdio,
so any MCP client can query an install directly. For Claude Code, the plugin bundles the server
with skills and an explorer agent:

```text
/plugin marketplace add kolto-labs/kotor-mcp
/plugin install kq@kolto-labs
```

Interactive setup generator and prompt cookbook: **[kolto-labs.github.io/kotor-mcp](https://kolto-labs.github.io/kotor-mcp/)**. Other clients, Cursor, and config snippets: **[Using kq with AI agents](docs/ai-agents.md)**.

---

## Point it at a game

Query commands resolve a target in this order:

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

### Engine function names

Decompiling a script (`kq cat x.ncs`, `--disasm`, `kq grep -t ncs`, `kq graph`)
can use the game's `nwscript.nss` for engine function names and signatures. kq
does not ship it. Supply one of these sources when it is available:

```bash
kq --nwscript ~/kotor/Override/nwscript.nss cat k_sup_dialog.ncs --text
kq -i ~/kotor cat k_sup_dialog.ncs --text
```

With `-i`, kq finds `nwscript.nss` the way the game does: `Override` first,
then the game's archives. Without either, kq still decodes the script and keeps
numeric ACTION routine IDs, but it cannot add names or signatures from the game.

---

## Convert an Odyssey texture

`texture-convert` converts an uncompressed grayscale, RGB, or RGBA TGA to
a single-level TPC. It can also export one level of an uncompressed TPC to
TGA. Use the JSON receipt to see the source mip count and TXI byte count.
The TGA output contains only the selected pixels.

```bash
kq texture-convert floor.tga --to tpc -o floor.tpc
kq texture-convert floor.tpc --to tga --level 0 -o floor.tga --dry-run
```

## Resize a GUI layout

`gui-resize` sets the panel dimensions and scales control extents to match.
It includes nested controls, scrollbars and prototype items and retains the
other GUI settings. Use a loose `.gui` or pass an indexed resource with
`--install`. Use `--from` to select its archive when several copies exist.

```sh
kq gui-resize menu.gui --width 1280 --height 720 -o menu-wide.gui --dry-run
```

The MCP equivalent is `kq_gui_resize`.

To convert several layouts at several resolutions in one operation, use
`gui-resize-batch`. The command publishes a fresh directory with one subdirectory
per resolution after all layouts validate. Filenames must be distinct, ignoring
case. The MCP tool `kq_gui_resize_batch` accepts the same lists as `inputs` and
`resolutions`.

```sh
kq gui-resize-batch --input menu.gui --input journal.gui \
  --resolution 1280x720 --resolution 1920x1080 -o resized --dry-run
```

## Edit TXI metadata

Use `check-txi` to validate a sidecar or indexed TXI. Use `txi-set` to
edit a scalar directive or replace a coordinate block. The shared codec
preserves the other directives, comments and line endings. The output is
an explicit `.txi` path.

```sh
kq check-txi floor.txi
kq txi-set floor.txi mipmap 0 -o edited-floor.txi --dry-run
kq txi-set font.txi upperleftcoords '[[0,0,0],[0.5,0,0]]' -o edited-font.txi
```

For an indexed TXI, pass the resource name and `--install`. Use `--from`
to select a specific archive. The MCP equivalent is `kq_txi_set`.

## Create a starter game root

Generate Sky Study, an original room with a walkable platform, a player model, an entry camera and a scripted threshold. Enter the rectangle at X 3–5 and Y −3–3 to set the `STUDY_GATE` global and log a first crossing. Leave and re-enter to log a repeat crossing. The module includes the editable `study_cross.nss` source and its compiled script. Choose an existing parent and a new directory name.

```bash
kq init-game --game k1 --output ./sky-study --dry-run
kq init-game --game k1 --output ./sky-study
kq --install ./sky-study info
kq --install ./sky-study cat module.ifo --module study
```

Use `--game k2` for The Sith Lords. The root contains native KEY/BIF resources, a talk table, editable 2DA tables and the `study` module. The edition-specific INI records the edition and entry module under `[Sky Study]`. To play the scene, [build and launch the tested reone runtime](docs/sky-study-runtime.md).

Add `--menu` to include the original Sky Study title screen with Start and Exit. Use a [runtime with project menu support](docs/sky-study-runtime.md#start-from-the-title-screen) to enter `study` from that screen.

## Place an area waypoint

```bash
kq --install ./sky-study waypoint-add atrium.git \
  '{"tag":"study_arrival","position":[0,0,0],"bearing_degrees":90,"map_note":"Arrival"}' \
  --from study.mod --to module:study --dry-run
```

Positions are in area coordinates. For an embedded English name or map note,
use `name` or `map_note`. Use `template` for an existing UTW ResRef. Remove
`--dry-run` to apply the change through the normal backup and write path.

## Place an area trigger

```bash
kq --install ./sky-study trigger-add atrium.git \
  '{"tag":"study_threshold","template":"study_gate","position":[4,0,0],"geometry":[[-1,-3,0],[1,-3,0],[1,3,0],[-1,3,0]]}' \
  --from study.mod --to module:study --dry-run
```

`template` is the ResRef of an existing UTT blueprint, without `.utt`.
Its scripts and behavior stay in that blueprint. `position` uses area coordinates;
`geometry` contains at least three relative XYZ polygon points with nonzero XY
area. The caller must make the UTT available in the target game. This operation
does not author transitions. Pass `-` instead of JSON to read stdin. Remove
`--dry-run` to apply the change with normal backups; `--no-backup`, `--to` and
`--output` use the same transport as `waypoint-add`.

MCP clients use `kq_trigger_add` with `target`, a `trigger` object containing the
same four JSON fields, and optional `from`, `to`, `output`, `dry_run` and
`no_backup` properties. Rust SDK callers share
`kq_edit::trigger::add_trigger(&mut gff, &Trigger { ... })`.

## Build KEY/BIF archives

Put each archive's resources directly under its own directory. For example,
`members/scripts/hello.nss` and `members/textures/sky.tga` produce
`data/scripts.bif` and `data/textures.bif`, indexed by `chitin.key`.

```sh
kq key-pack --input members --output packed --dry-run
kq key-pack --input members --output packed
```

The destination must be a new directory in an existing parent outside the
input tree. Archive and member names are sorted before encoding. Symlinks,
nested resources, unknown extensions and duplicate resource identities across
archives are rejected. Empty archives and zero-byte resources are supported.
The MCP tool `kq_key_pack` accepts `input`, `output`, and optional `dry_run`
and `no_backup`. Output is published as a complete directory.


## Commands

### `kq walkmesh-build FILE -o OUTPUT`

Build a KotOR or KotOR II area walkmesh (BWM V1.0, type 1) from typed JSON.
`FILE` can be `-` for stdin. The command takes an explicit output path and
works without a game install. Sky Study builds its platform walkmesh with
the same encoder.

```json
{
  "vertices": [[-12, -12, 0], [12, -12, 0], [12, 12, 0], [-12, 12, 0]],
  "triangles": [
    {"vertices": [0, 1, 2], "material": 1, "transitions": [null, 1, null]},
    {"vertices": [0, 2, 3], "material": 1}
  ],
  "position": [0, 0, 0]
}
```

- `vertices` are room-local XYZ coordinates. Use zero-based indices, shared
  vertex indices at shared edges, and consistent winding.
- Each triangle's `material` is a zero-based `surfacemat.2da` row index.
  The encoder uses the stock KotOR material classification by default.
  Set `"walkable": true` or `false` to match a custom table, consistently
  for all triangles using that row.
- Optional `transitions` lists a zero-based adjacent room index from the
  area's LYT or `null` for each directed edge (vertex 0 to 1, 1 to 2,
  then 2 to 0). Integers are valid on the walkable boundary. Omitting the
  list leaves all three edges without a room transition.
- Optional `position` stores the room position in the WOK header and
  defaults to `[0, 0, 0]`.

```bash
kq walkmesh-build platform.json -o platform.wok --dry-run
kq walkmesh-build platform.json -o platform.wok
```

Dry-run validates the mesh and reports vertex count, triangle count, and
encoded size. Writes replace the output atomically and back up an existing
file under the local kq data directory unless you pass `--no-backup`.

For door or placeable collision, use a `.dwk` or `.pwk` output. Each triangle
defines indexed `vertices` and a `material`. The object JSON accepts optional
`relative_hooks` and `absolute_hooks`, each with two XYZ points. An empty
`vertices` and `triangles` pair makes a hook-only object mesh. The same
`kq_walkmesh_build` MCP tool selects the format from the output extension.

```sh
kq walkmesh-build door-collision.json -o study_gate0.dwk --dry-run
```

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

Print a resource. Default is the JSON envelope; `--text` gives an indented
outline. An explicit `-f` always wins, with or without `--text`.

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
| `outline` | indented tree, for reading (default with `--text`) |
| `gron` | one `path = value` line per leaf — safe to pipe through `rg` |
| `json` | the resource envelope with the tree in `content`, for `jq` (default) |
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

### `kq module-diff LEFT [RIGHT]`

Compare resource payloads in two archives from the installation's `modules`
folder. The report lists added, removed, and modified resources by ResRef and
numeric type. Archive ordering and packing can change without making the
payloads different. Use `--other` to compare with a second installation.

```bash
kq -i ./game module-diff study.rim study.mod
kq -i ./game module-diff study.mod --other ./reference
```

The command exits with `5` when payloads differ and `0` when they match.
The read-only MCP equivalent is `kq_module_diff`.

### `kq install-diff OTHER [PATTERN]`

Compare indexed resource copies across two installations. kq reports added,
removed, and modified payloads by install-relative path and numeric type.
Each archive member and loose copy gets its own row, so a changed MOD
member appears even if Override contains an identical ResRef. Archive
repacking alone does not produce changes. Executables and other files
outside the resource index are outside this comparison.

```bash
kq -i ./before install-diff ./after
kq -i ./before install-diff ./after --module study --type git
```

Exit `0` means the selected resources match, `5` means there are changes,
and `1` means an error, including an incomplete index. Use
`kq_install_diff` to get the same JSON report in read-only MCP.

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

### `kq mcp`

Serve `kq` query and edit tools as an MCP server over stdio or Streamable HTTP
(`--http` / `--tunnel`, read-only over HTTP unless `--allow-writes` is passed).
A global `-i` sets the default install; each tool call may override it. See
[Using kq with AI agents](docs/ai-agents.md).

```bash
kq mcp -i ~/kotor
```

### Author a module path graph

Both game editions use directed, zero-based path connections. Each point has a
two-dimensional `position` and an optional list of outgoing `destinations`.

```bash
printf '%s\n' '{"points":[{"position":[0,0],"destinations":[1]},{"position":[4,0]}]}' | \
  kq path-build - --output atrium.pth
```

Use `--dry-run` to check indices and preview the output. The same format is
accepted by `kq_path_build` through MCP.

### Project and scene workflow

If you use Unity, Unreal, Godot, or Roblox Studio, think of a KotOR
installation or Sky Study root as your project. A module is the playable
scene target. Its GIT resource holds placed instances, and LYT and VIS
describe room layout and visibility.

| Task | CLI | MCP |
| --- | --- | --- |
| Create or select a project | `init-game`, then `--install ROOT info` | `kq_init_game`, then `kq_info` with `install` |
| Inspect a scene | `ls --module study`, `cat --module study atrium.git`, `layout-check --area atrium --module study` | `kq_ls`, `kq_cat`, `kq_layout_check` |
| Build a room path graph | `path-build` | `kq_path_build` |
| Place an object | `waypoint-add` | `kq_waypoint_add` |
| Import an asset | `import` | `kq_import` |
| Save and verify a resource | Preview with `--dry-run`, then apply and check with `which` or `get` | Preview with `dry_run: true`, then apply and check with `kq_which` or `kq_get` |
| Play the saved scene | [Launch the game or reone](docs/sky-study-runtime.md) | Launch the runtime separately and use the same project root |

Pass the same `install` on MCP calls when working across projects. See
[the waypoint example](#place-an-area-waypoint) for a previewable edit
that writes into the `study` module.

### Editing, importing, exporting, and packing

```bash
kq get n_bastila.utc ClassList[0].Class
kq set n_bastila.utc HitPoints 120 --dry-run
kq set n_bastila.utc HitPoints 120                 # writes Override/n_bastila.utc with backup
kq unset custom.utc Comment
kq add custom.2da @my_row '{"label":"new","cost":"50"}'
kq new utc c_companion --from n_bastila.utc
kq export appearance.2da --format csv -o appearance.csv
kq import appearance.csv --as appearance.2da
kq pack ./my_mod_dir -o modules/mymod.mod
kq pack ./save_members --kind erf -o savegame.sav
kq unpack modules/mymod.mod -o ./extracted
kq rm custom.utc --from override
```

Pack infers the archive header from the output extension. Use `--kind erf`
when a runtime requires an ERF header in a file named `savegame.sav`, as reone
does for its save reader.

Native NCS import and export preserve the validated compiled bytes, including padding. The `kq-typed-1` representation uses `format: "NCS"` and a `data_base64` string; it does not expose instruction editing.

See the [Editing](docs/user-guide.md#editing) section for path syntax, destination defaults, backups, and `kq-typed-1` JSON.

### `kq dialogue`

Build a new DLG from a JSON blueprint. For example, save this as
`study_chat.json`:

```json
{
  "resref": "study_chat",
  "starts": [{"target": "welcome"}],
  "entries": [
    {"id": "welcome", "text": "The study is open.", "links": [{"target": "leave"}]}
  ],
  "replies": [{"id": "leave", "text": "Goodbye."}]
}
```

```bash
kq dialogue build study_chat.json --output ./study_chat.dlg --dry-run
kq dialogue build study_chat.json --output ./study_chat.dlg
```

Use an entry ID for a start or reply link and a reply ID for an entry link.
Keep links in the order the game should consider them. Use a string for inline
English text or `{"strref": 42}` to look it up in the game's talk table. Set
`condition` on a link and `script` on a node to reference compiled NWScript
resources. KotOR II also supports `condition2` and `script2`.
The MCP tool is `kq_dialogue_build`.

List DLG links and identify dangling targets. Use a link path from the graph
or a path such as `StartingList[0]` to retarget one link. Entry and reply
indices are zero-based.

```bash
kq dialogue graph conversation.dlg
kq dialogue redirect conversation.dlg 'StartingList[0]' 1 --dry-run
kq dialogue redirect ./conversation.dlg 'StartingList[0]' 1 --output ./edited.dlg
```

The MCP tools are `kq_dialogue_graph` and `kq_dialogue_redirect`. Redirect
uses the same destination, backup, and write permissions as `kq set`.

Run `kq dialogue twine-export conversation.dlg > story.json` to export a
Twine JSON graph readable by PyKotor. The export includes the first starter,
entry and reply links, one inline text variant, and basic speaker and audio
metadata. The `kq-startnodes` extension lists all starters. Use native DLG
or typed GFF to preserve executable dialogue conditions and the full metadata.
The equivalent read-only MCP tool is `kq_dialogue_twine_export`.

Edit passage `text` in the exported JSON, then preview and apply it to the
same base DLG:

```sh
kq dialogue twine-apply ./conversation.dlg ./story.json --dry-run
kq dialogue twine-apply ./conversation.dlg ./story.json --output ./edited.dlg
```

Keep the export's IFID, passage names, IDs, tags, starting passages, and
KotOR metadata. Keep each trailing `[[target]]` or `[[label->target]]` link
in its original slot. Changing its target preserves that slot's script
conditions and other fields. Text changes affect only the inline translation
shown in the export. Edit talk-table references and unprojected fields through
the typed GFF or TLK API. The MCP write tool is `kq_dialogue_twine_apply`.

### `kq sound-convert`

Export a loose or indexed audio resource to WAV, MP3, or Aurora BMU.

```bash
kq sound-convert effect.wav --format wav --output effect_clean.wav
kq sound-convert music.bmu --format wav --output music.wav --dry-run
```

The command copies compatible audio payloads directly. Converting between
WAVE and MP3 requires FFmpeg on PATH or at the path in `KQ_FFMPEG`.
Dry runs show whether conversion needs FFmpeg without invoking it.
Output uses the normal backup and atomic write behavior. The equivalent
`kq_sound_convert` MCP tool requires write access.

### `kq generate-patch`

Generate a package for selected differences between two installations of the
same game. Select loose GFF, 2DA or SSF resources already present in both
Override directories, new Override files (including ones that shadow stock
resources), or appended entries in the root `dialog.tlk`. Use `--scan` to
discover indexed Override resources and root talk tables in both installations.
Use `--module study.mod` to compare GFF changes inside that archive in both
installations. Pass explicit resources or scan the archive. Other copies of
those resources do not affect the comparison. The generated GFF sections
target that archive through `!Destination`. Repeat `--module` to include more
archives in the same package. Scan mode discovers changes in each archive,
while explicit resource names must exist in every selected archive. The
command reports unsupported changes, including removals, before writing.

```bash
kq generate-patch ./clean ./modified --resource camerastyle.2da \
  --resource dialog.tlk --output ./my-patch --dry-run
kq generate-patch ./clean ./modified --scan --output ./my-patch --dry-run
kq generate-patch ./clean ./modified --module study.mod --resource module.ifo \
  --output ./module-patch --dry-run
kq generate-patch ./clean ./modified --module study.mod --module second.mod \
  --scan --output ./multi-module-patch --dry-run
```

Remove `--dry-run` to write the package into a new directory. The equivalent
MCP tool is `kq_generate_patch` and requires write access. Pass `scan: true`
in place of `resources` to discover the changes. Pass `module` for one archive
or `modules` for an array of archive names.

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

## Export a room kit

Use `kit-export` or `kq_kit_export` to take standalone room components from
an area into Holocron's Indoor Builder. Select the module and area explicitly.

```sh
kq -i ./game kit-export --module study --area atrium --output ./study-kit --dry-run
kq -i ./game kit-export --module study --area atrium --output ./study-kit
```

Open the output directory as a kit folder. It contains a manifest and the
room MDL, MDX, WOK, textures, lightmaps, and any TXI sidecars. The kit stores collision in room-local
coordinates so Indoor Builder can place the component at a new origin.
Holocron can generate the preview from each WOK. Kit export supports standalone rooms
without door hooks, room transitions, or animation parent models. Texture
inputs can be TGA or uncompressed TPC. The destination must be new, and
the source installation is read without changing its assets.

### Move a connected room group

Use a native connected kit to keep room order, visibility, and WOK transitions
when placing a room group at a new origin.

```sh
kq -i ./game kit-export --module bridge --area bridge --connected --output ./bridge-kit
kq kit-build ./bridge-kit --offset 16,-8,2 --output ./bridge-resources --dry-run
kq kit-build ./bridge-kit --offset 16,-8,2 --output ./bridge-resources
```

The build emits LYT, VIS, baked WOK, MDL, MDX, and material resources for use
in a module. The kit preserves room indices, including one-way links. Both
commands require a new output directory.

The kit also carries LYT door hooks, native GIT door instances, and their
referenced UTD blueprints. Build applies the same offset to the hooks and
door positions. A kit with doors emits an area GIT with its door list. Use
`--base-git FILE` to append those doors to a copy of an existing GIT and
retain its other placements. A conflicting door tag stops the build.
Use the source edition and the same door appearance resources when installing
the output. The build also moves LYT tracks and obstacles and carries their
model pairs, including empty MDX files. Those placements come from the LYT.
Keep the target area's minigame settings and scripts when assembling a module.
Connected kit export also reads 2D BC1 and BC3 TPC textures and writes their
base mip as TGA with any TXI sidecar. Add `--preserve-tpc` to copy the source
TPC bytes and any separate TXI sidecar. This keeps mip chains, cubemaps, and
animated textures available when building the kit. For MCP, set
`preserve_tpc: true` alongside `connected: true`.
Connected export checks VIS room references. Use `--prune-vis` or MCP
`prune_vis: true` to drop observer rows and targets for rooms absent from
the LYT. The exported VIS keeps all visibility links between listed rooms.
The MCP tools are `kq_kit_export` with `connected: true` and
`kq_kit_build`, which accepts `base_git` for the GIT overlay.

Use `layout-check --area AREAREF --module MODULE --walkmeshes` to check
baked WOK transitions. The report keeps the original LYT room order and
identifies each directed link by source room, edge and destination room.
An invalid room reference fails the check. An edge without a geometrically
matching reverse link is reported separately so one-way links remain visible.
Rooms without collision are listed and become errors if a transition targets
them. The MCP equivalent is `kq_layout_check` with `walkmeshes: true`.

## Moving from PyKotor CLI

| PyKotor task | kq workflow |
| --- | --- |
| Read an archive member | `kq cat NAME.EXT --from ARCHIVE`. Use `--raw` for the original bytes. |
| List or extract an archive | `kq --install ARCHIVE ls` or `kq unpack ARCHIVE -o DIRECTORY`. |
| Find the copy a game loads | `kq --install ROOT which NAME.EXT`, followed by `cat` or `get`. |
| Inspect an area's room references | `kq --install ROOT layout-check --area AREA --module MODULE`. Existing LYT/VIS paths also work. |
| Verify a module's entry area | `kq --install ROOT module-check MODULE` or `kq --install MODULE.mod module-check`. Checks the IFO and the entry area's ARE and GIT within the selected module or capsule. Add `--all-areas` to check the IFO area list and the ARE/GIT pair for every declared area. Exit 5 reports invalid relationships or resources. |
| Convert a texture | `kq texture-convert INPUT --to tga -o OUTPUT.tga`. Choose the destination explicitly. |
| Generate a module patch | See [`kq generate-patch`](#kq-generate-patch). |

Use these examples to translate existing workflows. kq uses its own command
arguments and JSON output. PyKotor package projects defined in
`pykotorcli.cfg` still use PyKotor for their existing build sequence.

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
| 5 | `delta` found differences, or `merge` left conflicts |

Broken pipes (`kq ls | head`) are silent success, not an error.

---

## Environment

| Variable | Role |
|----------|------|
| `KQ_INSTALL` | default target path (same as `--install`) |
| `KQ_CACHE_DIR` | where index files are stored |

---

## Runtime and media support

- Not an image or audio exporter. TPC/WAV metadata only.
- Not a Windows-only tool. It is an ordinary Rust CLI; it does not launch
  the game.

---

Place a UTP instance with `kq placeable-add atrium.git '{"template":"plc_example","position":[1,2,0],"bearing":0}' --dry-run`. Bearing is in radians. The MCP equivalent is `kq_placeable_add`.

Build a reusable Odyssey placeable blueprint for an existing `placeables.2da` row:

```sh
kq placeable-build '{"resref":"study_switch","tag":"study_switch","name":"Study switch","appearance":123,"static_object":false,"usable":true,"on_used":"study_used"}' -o study_switch.utp --dry-run
```

Remove `--dry-run` to write the UTP. `on_used` is optional and requires a usable, non-static object. The corresponding write-enabled MCP tool is `kq_placeable_build` with a `blueprint` object and the usual write options. Use `placeable-add` to place the resulting blueprint in an area GIT; provide the referenced compiled NCS separately.

Build an indestructible generic door blueprint for an existing `genericdoors.2da` row and its model:

```sh
kq door-build '{"resref":"study_gate","tag":"study_gate","name":"Study gate","generic_type":7}' -o study_gate.utd --dry-run
```

Use the row index for your installation in `generic_type`. Remove `--dry-run` to write the UTD. Set `lock_dc` to make the door start locked, and supply `on_open` if you have a compiled script for that event. A door in an area GIT must reference the UTD through `TemplateResRef`. For MCP, pass the same `blueprint` object to `kq_door_build` with the usual write options.

Place the door and optionally link it to a destination door or waypoint:

```sh
kq -i ROOT door-add atrium.git --from study.mod --to module:study \
  '{"template":"study_gate","tag":"study_exit","position":[2,-1,0],"bearing":0,"transition":{"module":"annex","kind":"waypoint","tag":"annex_arrival"}}' --dry-run
```

Bearing is in radians. Omit `transition` for an ordinary door or use `kind: "door"` for a destination door tag. Pass the same `door` object to `kq_door_add` in MCP. After saving, `module-check --links` checks the destination.

Build an item using a row from the target game's `baseitems.2da`, then add
its ResRef to a placeable's `inventory`. The UTI must be in the module or
Override when the game loads the placeable.

```sh
kq item-build '{"resref":"study_token","tag":"study_token","name":"Study token","base_item":0,"stack_size":1}' -o study_token.uti
kq placeable-build '{"resref":"study_cache","tag":"study_cache","name":"Study cache","appearance":0,"static_object":false,"usable":true,"inventory":["study_token"]}' -o study_cache.utp
```

`item-build` supports optional item properties using the game's native table
indices. Supply `property_name`, `subtype`, `cost_table`, `cost_value`,
`param1`, and `param1_value` for each property. `chance_appear` defaults
to 100. Use `prop_upgrade` only for KotOR II. The builders support
`--dry-run` and the corresponding MCP tools, `kq_item_build` and
`kq_placeable_build`, accept the same blueprint objects.

Build a single-class NPC and place it in an area. Use the target game's
appearance, faction, race, gender, and class IDs. If you specify
`conversation`, make that DLG available to the module.

```sh
kq creature-build '{"resref":"study_keeper","tag":"study_keeper","name":"Study keeper","appearance":0,"faction":2,"race":0,"gender":0,"class":0,"level":1,"hit_points":10,"conversation":"study_chat"}' --to module:study
kq creature-add atrium.git '{"template":"study_keeper","position":[3,-1.5,0],"bearing":0.75}' --to module:study --dry-run
```

Remove `--dry-run` to append the creature to the area. Position is XYZ in
game units and bearing is in radians, with zero facing +Y. The MCP tools
are `kq_creature_build` and `kq_creature_add`.

Build an encounter from existing UTC templates, then place its activation
polygon in the area. Use the target game's faction and encounter difficulty
IDs. The creature's `appearance` records its appearance table row in the UTE.

```sh
kq encounter-build '{"resref":"study_encounter","tag":"study_encounter","faction":2,"difficulty_index":1,"recommended_creatures":1,"max_creatures":1,"creatures":[{"template":"study_keeper","appearance":0,"challenge_rating":1.5}]}' --to module:study
kq encounter-add atrium.git '{"template":"study_encounter","position":[2,1,0],"geometry":[[-1,-1,0],[1,-1,0],[1,2,0],[-1,2,0]],"spawn_points":[{"position":[3,-1.5,0],"orientation":0.75}]}' --to module:study --dry-run
```

Activation vertices are relative to the encounter position. Spawn coordinates
are absolute within the area, and their orientation is in radians. Without
`respawn`, the encounter has one wave. Add
`"respawn":{"delay_seconds":30,"count":2}` to allow two more waves, or set
`count` to `-1` for unlimited waves. Set `guaranteed_count` only for KotOR II.
The MCP tools are `kq_encounter_build` and `kq_encounter_add`.

Build a merchant and place it in an area GIT. Supply each item's UTI in
the module or Override. An `infinite` entry remains stocked after purchase.

```sh
kq store-build '{"resref":"study_shop","tag":"study_shop","name":"Study shop","mark_up":25,"mark_down":10,"can_buy":true,"can_sell":true,"inventory":[{"item":"study_token","infinite":true}]}' -o study_shop.utm
kq store-add atrium.git '{"template":"study_shop","position":[3,1,0],"bearing":0}' --to module:study --dry-run
```

The pricing fields are the native UTM `MarkUp` and `MarkDown` values.
`on_open` optionally names a compiled script. Merchant placement makes the
store available to game scripts. Use the engine's `OpenStore` action to open
the store from a dialogue or script. The MCP tools are `kq_store_build`
and `kq_store_add`.

Build and place a native sound emitter. Supply its audio ResRefs separately and use a row from the destination game's `prioritygroups.2da` for `priority`:

```sh
kq -i ROOT sound-build '{"resref":"study_tone","tag":"study_tone","sounds":["tone_a","tone_b"],"volume":100,"priority":5,"active":true,"looping":true,"interval_ms":1500}' --to module:study --dry-run
kq -i ROOT sound-add atrium.git '{"template":"study_tone","position":[3,1,0]}' --from study.mod --to module:study --dry-run
```

Set `distance` to a pair of named `min` and `max` distances for positional playback. Omission selects non-positional playback. The emitter starts inactive unless you pass `active: true`. The matching write-enabled MCP tools are `kq_sound_build` and `kq_sound_add`.

Build a generic scripted trigger blueprint, then place it with `trigger-add`:

```sh
kq trigger-build '{"resref":"study_region","tag":"study_region","on_enter":"study_enter"}' -o study_region.utt --dry-run
```

Remove `--dry-run` to write the UTT. For a generic region, provide the ResRef of at least one compiled script in `on_enter` or `on_exit`. Import the compiled script separately. In MCP, pass the same `blueprint` object to `kq_trigger_build` with the destination you want.

For a waypoint-linked module transition, build the UTT with `{"resref":"study_exit","tag":"study_exit","transition":true}`. In the `trigger-add` placement JSON, add `"transition":{"module":"destination","waypoint":"arrival_tag"}` alongside the existing position and geometry. The module is a ResRef and the waypoint is its destination tag. Supply both the destination module and its waypoint separately.

Use `kq -i ROOT module-check MODULE --links` to audit door and trigger links in the entry area, or add `--all-areas` to inspect every declared area. The read-only MCP equivalent is `kq_module_check` with `links: true`. Each finding names its source area and destination; missing or malformed destinations make the check fail. Destination lookup is limited to the named module's entry GIT. Door tags use the instance tag or its module-scoped UTD tag; unresolved templates are reported instead of assumed valid.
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
counterpart in a temporary directory and leaves both inputs alone. The MCP
argument is `counterpart`.

The matcher compares parameter types, calls, literals, and known layouts of
global variables. It infers local names from their initializers. A byte match
doesn't establish original spellings, comments, or include boundaries. Some
older scripts call engine routines with fewer parameters than the shipped
declarations specify. Keep alternate declarations separate and record which
file you used when reporting a match.

The read-only MCP tool `kq_recover_nss` takes `source`, `reference`, `includes`,
`nwscript`, and `game` ("1" or "2"). The server selects the compiler from PATH.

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

The read-only MCP tool `kq_nss_families` accepts the same directory in `modules`.
