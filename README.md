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

Run `kq licenses` to read KQ's MIT notice, the locked dependency inventory
for Linux, macOS, and Windows on x86-64 and ARM64, and the upstream license
and copyright texts. They come with the executable whether you install it
through Cargo or an installer.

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
a single-level TPC. It can also export one mip of a 2D TPC to TGA, including
BC1 (DXT1) and BC3 (DXT5) textures. Use the JSON receipt to see the source
mip count and TXI byte count.
The TGA output contains only the selected pixels. Texture inputs can be files
or indexed resources. Use `--from` to read from a specific container.

```bash
kq texture-convert floor.tga --to tpc -o floor.tpc
kq texture-convert floor.tpc --to tga --level 0 -o floor.tga --dry-run
```

Use `--to dds` for Microsoft DDS interchange or `--to bioware-dds` for
the compact BioWare resource. DDS import accepts both containers and can write
a TPC or export a single TGA mip. DDS output retains the full compressed mip
chain and source block order. An external editor may display a different
vertical orientation. TPC TXI text stays in the source, and Microsoft DDS has
no field for the BioWare alpha value.

Microsoft DDS input accepts one BC1 or BC3 2D surface in a legacy DXT1/DXT5 or
DX10 container. The same DDS input support applies to each face of
`cubemap-build` and each frame of `flipbook-build`. Microsoft DDS output
keeps the source's DX10 color and alpha metadata when present. TPC and compact
BioWare DDS keep the compressed blocks and mip chain. Their headers have no
DX10 color-space field. TGA exports the decoded samples without a color-space
conversion. Inputs tagged as premultiplied or custom alpha require Microsoft
DDS output so their alpha mode stays explicit.

```sh
kq texture-convert texture.tpc --to dds -o texture.dds --dry-run
kq texture-convert texture.dds --to tpc -o texture.tpc
kq texture-convert texture.tpc --to bioware-dds -o compact.dds
```

KQ imports raw or RLE-compressed 8-bit grayscale and 24/32-bit true-color
TGA. Both use the same origin and alpha handling, with no extra flags.
TGA export writes uncompressed images.

Use `--compression bc1` or `--compression bc3` to encode TGA artwork
for TPC or either DDS output. Add `--mipmaps` for a complete chain down to
1×1. KQ uses an alpha-weighted box filter and includes the edges of odd
image dimensions. BC1 stores binary alpha and BC3 fits an alpha palette.
KQ honors the TGA origin flag when arranging the compressed rows in
Odyssey order.

```sh
kq texture-convert artwork.tga --to tpc --compression bc3 --mipmaps -o artwork.tpc
```

Pass `--txi` to embed a sidecar in the TPC you build from TGA or DDS.
Use `--to txi` to extract the embedded sidecar from a 2D texture, cubemap,
or flipbook. These operations preserve the TXI bytes, including line endings
and trailing NULs. Supply the sidecar explicitly. The MCP options are
`txi` on import and `to: "txi"` on export.

```sh
kq texture-convert artwork.tga --txi artwork.txi --to tpc -o artwork.tpc
kq texture-convert artwork.tpc --to txi -o extracted.txi
```

For a native TPC cubemap, `--face` selects one face in file order (0 through
5). Use `--level` to pick a mip for TGA. DDS export carries the selected face's
compressed mip chain as a 2D texture. This is the stored Odyssey face
orientation. Use the same options as `face` and `level` in
`kq_texture_convert`.

```sh
kq texture-convert reflection.tpc --face 0 --level 1 --to tga -o face-0.tga
```

Use `cubemap-build` or `kq_cubemap_build` to put six square BC1 or BC3 DDS
faces into a native TPC cubemap. Pass the faces in Odyssey file order. The
builder keeps the mip blocks and does not rotate or swap faces. DDS files
exported with `texture-convert --face` already use that order. The optional
TXI preserves other settings and the builder writes `cube 1`.

```sh
kq cubemap-build -o reflection.tpc face-0.dds face-1.dds face-2.dds \
  face-3.dds face-4.dds face-5.dds
```

To build directly from six square TGA faces, supply `--compression bc1`
or `--compression bc3`. KQ generates each face's mip chain and keeps the
same file order as DDS input. Use BC3 for graded alpha. In MCP, pass the
same paths in `faces` and choose `compression`.

```sh
kq cubemap-build --compression bc3 -o reflection.tpc \
  face-0.tga face-1.tga face-2.tga face-3.tga face-4.tga face-5.tga
```

Use `texture-convert --cube-strip --to tga` to export all six faces as
one vertical strip. Face zero is at the top, and each tile uses the same
orientation as its standalone `--face` export. Use `--level` to choose
a mip across all six faces. `cubemap-build --sheet` accepts six square
tiles in a row or column in Odyssey file order and defaults to BC3.
To carry the original texture settings into a rebuild, extract the embedded
TXI with `texture-convert --to txi`, pass it to `cubemap-build --txi`, and
supply `--alpha-test` when the texture uses a custom threshold.
In MCP, use `cube_strip: true` on export and `sheet` on import.

```sh
kq texture-convert reflection.tpc --cube-strip --to tga -o faces.tga
kq cubemap-build --sheet faces.tga -o rebuilt.tpc
```

For a native animated TPC, use `--frame N` to export a frame in file order,
starting at zero. TGA exports one mip. Either DDS format exports the frame's
full compressed mip chain as a 2D texture. `kq_texture_convert` accepts
`frame` and reports the source grid and playback rate. If the source uses
the stock KotOR II spelling `fp` in place of `fps`, pass `--compatible`
(`compatible: true` in MCP) to recover the frame rate. KQ reports when the
legacy value was used.

```sh
kq texture-convert door_field.tpc --frame 2 --to tga -o frame-2.tga
```

Use `--sheet --to tga` to export a flipbook as one sprite sheet. Frame zero
is at the top left. The other frames fill the TXI grid from left to right
and top to bottom. Each tile has the same orientation you see when
exporting that frame alone. Use `--level` to export the same mip from
every frame and `--compatible` for the legacy KotOR II rate spelling.
The MCP equivalents are `sheet`, `level` and `compatible`.

```sh
kq texture-convert door_field.tpc --sheet --to tga -o sheet.tga
```

Use `flipbook-build` or `kq_flipbook_build` to assemble a new TPC from
ordered compressed DDS frames. Supply a complete mip chain in each frame,
with matching dimensions and BC1 or BC3 compression. KQ keeps the supplied
block order, so prepare each image in Odyssey row order. DDS frames exported
by `texture-convert --frame` already use that order. The optional TXI supplies
extra texture settings. The command writes `proceduretype`, `numx`, `numy`
and `fps` from the requested grid and rate. It retains a shared alpha-test
value, or you can choose one explicitly with `--alpha-test`.

```sh
kq flipbook-build --columns 2 --rows 1 --fps 12.5 --txi effect.txi \
  -o effect.tpc frame-0.dds frame-1.dds
```

If the frames are already separate TGA files, use the same ordered list
with `--compression bc1` or `--compression bc3`. KQ generates just the
native mip levels for each frame. In MCP, pass `frames` and `compression`.

```sh
kq flipbook-build --compression bc3 --columns 2 --rows 1 --fps 12.5 -o effect.tpc \
  frame-0.tga frame-1.tga
```

Odyssey rectangular flipbook frames stop shrinking when either dimension
would reach zero. For example, an 8×4 frame stores 8×4, 4×2 and 2×1.
A full DDS chain also has a 1×1 mip. Use `--trim-mip-tail`
(`trim_mip_tail: true` in MCP) to omit these extra levels. Preview with
`--dry-run` to see the total omitted mip levels across all frames.
All required native mips must still be present.

You can also build directly from an uncompressed or RLE TGA sprite sheet.
Use `--sheet` in place of the DDS paths. KQ reads the grid left to right
and top to bottom, then compresses and builds the native mip chain for each
frame independently. The grid must divide the image evenly. BC3 is the
default to preserve graded alpha. Use `--compression bc1` for opaque or
cutout artwork. In MCP, use `sheet` and, optionally, `compression`.

```sh
kq flipbook-build --sheet sheet.tga --columns 2 --rows 1 --fps 12.5 -o effect.tpc
```

The same two output choices are available in `kq_texture_convert`. Give an
indexed DDS resource with its `.dds` extension. A compact DDS with opaque
trailing bytes can be rewritten as compact DDS or viewed as TGA. Other
conversions reject that suffix to avoid dropping its bytes.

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

Use `txi-set --embedded` to edit a native TPC's metadata in place or in a copy
without recompressing the texture. It supports 2D textures, cubemaps and
flipbooks. It preserves the header, all image blocks and trailing TXI NULs.
Use the texture builders to change cube or animation layout directives.
Use `--install` to find an indexed TPC and `--from` to select a specific
source. In MCP, pass `embedded: true`.

```sh
kq txi-set --embedded floor.tpc envmaptexture reflection -o edited-floor.tpc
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

The starter root also includes an original dialogue panel for its edition. It uses the generated font for dialogue text and replies.

Add `--menu` to include the original Sky Study title screen with Start and Exit. Use a [runtime with project menu support](docs/sky-study-runtime.md#start-from-the-title-screen) to enter `study` from that screen.

See [Odyssey authoring and validation references](docs/odyssey-sdk-references.md)
for PyKotor migration, engine-editor workflow mappings, and independent readback checks.

## Calibrate an area map

Update the two map anchors and their matching world positions together.
For an indexed area, select the source MOD and preview the native ARE
edit before writing:

```sh
kq --install ./sky-study area-map-set atrium.are '{"north_axis":"positive_y","resolution_x":24,"zoom":1,"world_points":[[-5,-5],[5,5]],"map_points":{"units":"normalized","game":"k1","points":[[0.125,0.25],[0.875,0.75]]}}' --from study.mod --to module:study --dry-run
```

Use `"game":"k2"` for normalized anchors in The Sith Lords. The games
convert normalized coordinates to pixels at different resolutions. Use
`{"units":"pixels","points":[[44,62],[401,198]]}` for integer pixel
anchors. Use `positive_x`, `negative_x`, `positive_y`, or `negative_y`
for north. `resolution_x` sets the horizontal exploration grid.
Set it to zero to disable the native area map. Supply the matching
`lbl_map<module>` TGA or TPC separately. The MCP equivalent is
`kq_area_map_set`, with the same `calibration` object.

For lighting, pass the settings you want to change. Colors use three RGB
channels from 0 to 255. If you include `sun_fog`, supply its toggle, distance
pair and color together. Enabled fog needs a far distance greater than its
near distance.

```bash
kq --install ./sky-study area-lighting-set atrium.are '{"sun_ambient":[40,64,96],"sun_fog":{"enabled":true,"near":5,"far":20,"color":[12,34,56]}}' --from study.mod --to module:study --dry-run
```

Remove `--dry-run` to save the ARE. In MCP, use `kq_area_lighting_set` and pass
the same `lighting` object with the usual write options.

The area's GIT holds music and ambient-audio settings. For example, to assign
day and night music to different rows in `ambientmusic.2da`:

```bash
kq --install ./sky-study area-audio-set atrium.git '{"music_day":1,"music_night":2}' --from study.mod --to module:study --dry-run
```

Use rows that exist in the target installation and supply their audio assets
before playing the area. You can also set `music_battle`, `music_delay`,
`ambient_day`, `ambient_day_volume`, `ambient_night`, `ambient_night_volume`,
or `environment`. Only supplied fields are edited. Remove `--dry-run` to
write the GIT. MCP accepts the same `audio` object in `kq_area_audio_set`.

## Place an area waypoint

```bash
kq --install ./sky-study waypoint-add atrium.git \
  '{"tag":"study_arrival","position":[0,0,0],"bearing_degrees":90,"map_note":"Arrival"}' \
  --from study.mod --to module:study --dry-run
```

Positions are in area coordinates. Remove `--dry-run` to apply the change.
Use `template` to record an existing UTW ResRef on a placement.

To reuse a waypoint's name and map note, build a UTW and pass it to the
placement command. The placement still supplies its own tag and coordinates.

```sh
kq --install ./sky-study waypoint-build '{"resref":"study_marker","tag":"marker_template","name":"Study marker","map_note":"Exit to the annex"}' --to module:study
kq --install ./sky-study waypoint-add atrium.git '{"tag":"study_exit","position":[3,1,0]}' --blueprint study_marker.utw --to module:study --dry-run
```

Use inline English text or a talk-table reference such as `{"strref":42}`
in a blueprint. Set `map_note_enabled` to `false` to keep the note text
without enabling it. `--blueprint` takes an indexed resource or a UTW
file path and copies the localized fields into the GIT. Explicit
placement `name` or `map_note` replaces the copied field.
In MCP, use `kq_waypoint_build` and pass the UTW path or resource name as
`blueprint` to `kq_waypoint_add`.


## Place an area camera

```bash
kq --install ./sky-study camera-add atrium.git \
  '{"camera_id":7,"position":[3,1,0],"orientation":[0.7071068,0,0,-0.7071068],"field_of_view":55,"height":1.5,"pitch":85}' \
  --from study.mod --to module:study --dry-run
```

Pick a camera ID that is unused in the area's `CameraList`. The position
and orientation use native GFF component order (XYZ and XYZW respectively).
Height, field of view, pitch, and optional `mic_range` are stored as supplied.
Remove `--dry-run` to save with the usual backup. To use a camera in a
conversation, set the entry’s `static_camera_id` in the dialogue blueprint.

Use `kq_camera_add` in MCP with the same camera fields under `camera`,
the area GIT as `target`, and the usual write options.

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

## Build a static Odyssey model

Save this triangle as `floor.json`. Coordinates use model space, normals have unit length, and each triangle indexes three vertices in counterclockwise order. Duplicate vertices at texture seams or hard edges.

```json
{
  "name": "floor",
  "texture": "stone",
  "vertices": [
    {"position": [0, 0, 0], "normal": [0, 0, 1], "uv": [0, 0]},
    {"position": [2, 0, 0], "normal": [0, 0, 1], "uv": [1, 0]},
    {"position": [0, 2, 0], "normal": [0, 0, 1], "uv": [0, 1]}
  ],
  "triangles": [[0, 1, 2]]
}
```

```sh
kq model-build --game k1 --input floor.json --output floor-assets --dry-run
kq model-build --game k1 --input floor.json --output floor-assets
```

A room can set `"lightmap": {"texture": "my_lightmap", "coordinates": [[0, 0], [1, 0], [0, 1]]}`
on the JSON input, with one coordinate pair per vertex. Provide that
lightmap resource in the game alongside the diffuse texture.

The second command publishes `floor.mdl` and `floor.mdx` together in the new directory. Use `--game k2` for the PC sequel. The JSON input describes one static mesh, a diffuse texture and optional lightmap coordinates. Supply both textures and any room collision separately. The MCP tool `kq_model_build` accepts the same game, input file and output directory.

For an ASCII MDL, select the ASCII input format explicitly:

```sh
kq model-build --game k2 --input floor-ascii.mdl --input-format ascii --output floor-assets --dry-run
```

The ASCII importer accepts a dummy root named after the model and one or
more untransformed, textured meshes directly below it. It splits UV seams and hard edges and
computes area-weighted normals within each smoothing group. It accepts
single-bit smoothing groups and material 1. To include a lightmap, give
its texture with `lightmap` and its UVs with `tverts1`. The importer also
accepts `bitmap2` in existing files. Use
`texindices1` for a separate UV index triplet per face. Without that table,
both UV channels use the indices in `faces`. Named ASCII meshes keep
their individual names and materials. Pass `"input_format": "ascii"` for the same
behavior through MCP.

To edit a decoded model in JSON, inspect the MDL next to its matching MDX and
then build the edited document in a new directory:

```sh
kq cat ./spark.mdl --format json > spark.json
kq model-build --game k1 --input-format model-json --input spark.json --output spark-assets --dry-run
```

The input accepts the JSON from `cat` or just its `content` object. Pass
`"input_format": "model-json"` to `kq_model_build`. This compiles the supported
model geometry and animation through the same PC writer as ASCII input.
The writer regenerates details such as node IDs and bounding volumes.
A decoded packed animation track includes `packed_orientation_words` in row
order. An unchanged quaternion reuses its original word. If you edit a
quaternion, the writer quantizes that row again. Remove the words to author
the track as floating-point rotation keys. An unsupported static controller
fails the build before any files are created. Use a native binary editing
command when you need to
preserve the original layout. The default `json` format still takes the
single-mesh input shown above.

Pass `--preserve-bounds` or MCP `preserve_bounds: true` with decoded model JSON
to keep the model's `bmin`, `bmax` and `radius` and the bounds and radius of
each mesh that has bounds in the document. Without the flag, the writer
calculates these values from the geometry.

With decoded model JSON, pass `--preserve-mesh-statistics` or MCP
`preserve_mesh_statistics: true` to keep the stored centroid and surface area
of each mesh that supplies an `average`. Otherwise the writer computes both
from the rebuilt geometry.

For ASCII input, pass `--preserve-ascii-statistics` or MCP
`preserve_ascii_statistics: true` to keep explicit model and mesh bounds and
radii as well as mesh `average` (centroid) and `area` values. If you supply bounds
for the model or a mesh, include `bmin`, `bmax` and `radius` together. Fields
omitted from the source keep the generated values.

Pass `--controller-metadata-from original.mdl` or MCP
`controller_metadata_from: "original.mdl"` with ASCII or decoded model JSON
to retain the source MDL's controller metadata. The rebuild must have the same
edition, ordered nodes and clips, and unchanged controller data. If any of
those differ, KQ reports the mismatch before creating output. This option
preserves the controller record fields while still using KQ's rebuilt layout.

Pass `--node-numbering-from original.mdl` or MCP
`node_numbering_from: "original.mdl"` to retain the standalone original's node
IDs and name order. The source and rebuild need matching node and animation
trees. Use both options together when you need to preserve the controller
metadata and numbering. These options still write a rebuilt MDL layout.

Use `--controller-layout-from original.mdl` or MCP
`controller_layout_from: "original.mdl"` to apply controller edits at the
original offsets. Keep `original.mdx` next to the MDL. With decoded model
JSON, pass `--preserve-bounds` if the source bounds differ from the values
computed by a rebuild. KQ previews and validates the edited pair before
writing. Changes to model data outside the controller arrays are rejected.

Use `--mdx-layout-from original.mdl` or MCP `mdx_layout_from` to place
rebuilt vertex rows at their original MDX offsets and retain bytes between
the rows. Keep the companion `original.mdx` next to the MDL. Decoded
`model-json` input uses its stored vertex rows in this mode. The source
and rebuilt meshes must match in node paths, vertex counts, strides, and
channel layouts. The MDL is still rebuilt.

Pass `--face-metadata-from original.mdl` or MCP `face_metadata_from` to keep
source face planes and neighbor indices when the positions and ordered face
indices match. Surface IDs still come from the rebuilt model. This works
alongside MDX layout preservation.

To edit controllers in decoded model JSON for a stock room with zero-area
render faces or an empty render mesh, point `--controller-layout-from`, `--mdx-layout-from`, and
`--face-metadata-from` at the same original MDL with its companion MDX. KQ
checks the ordered faces, inline positions, and stored vertex rows before
preserving the original geometry. If you edit a vertex or use a different
donor, the build rejects the room before creating the output directory.

On a render mesh, use `alpha 0.625` for static opacity and
`selfillumcolor 0.25 0.5 0.75` for its static RGB self-illumination. These
become time-zero native controllers. The decoded JSON uses the corresponding
controller rows. Omit a row to leave that controller absent.

If the ASCII contains `setsupermodel child base`, supply the compiled
`base.mdl` from the same KotOR edition. kq uses it to bind the geometry and
animation nodes. Keep the parent in the game resources when you install the
new child model.

```sh
kq model-build --game k2 --input child-ascii.mdl --input-format ascii \
  --supermodel base.mdl --output child-assets --dry-run
```

Pass `"supermodel": "base.mdl"` to `kq_model_build` for the same build.
Models with `setsupermodel child NULL` can still be built by themselves.

For a linked binary model, provide the same parent to `cat`:

```sh
kq cat ./child.mdl --format mdl-ascii --supermodel base.mdl > child-ascii.mdl
```

This also works with `mdl-ascii-pykotor` and the read-only MCP tool `kq_cat`.
The export keeps `setsupermodel` and checks that rebuilding with the supplied
parent reproduces both the MDL and MDX exactly.

For static geometry, add named dummy nodes to group render meshes,
lights, and emitters. Give each dummy a parent, local XYZ `position`, and
`orientation`. The MDLOps form uses an axis followed by an angle in
radians. The brace-delimited PyKotor form uses an XYZW quaternion.
Use the group's name as the parent of its children. AABB collision stays
under the root. Statically grouped nodes can also be addressed by name in
animation clips.

Use `node reference NAME` with `refmodel MODEL` to attach another model
at a local position and orientation. The parent can be the root or a dummy
group. `reattachable` accepts an integer or `true` or `false`. Keep the
referenced MDL and MDX in scope when installing the parent model.

A tile can also have one static `node aabb` directly under the dummy
root. Supply its vertex positions, face surface IDs in the last column of
`faces`, and an explicit `aabb` tree. The tree starts with the root and
lists each left subtree before its right subtree. The importer accepts both
the inline first row used by MDLOps and the counted header in PyKotor’s brace-delimited output. Each row gives the
minimum and maximum XYZ bounds and a zero-based face ID, or `-1` for a
branch. An optional final column preserves a nondefault split plane.
`cat --format mdl-ascii` exports this layout for models that recompile
byte for byte. Use `cat --format mdl-ascii-pykotor` (or the corresponding
MCP `format`) to write the counted header so PyKotor loads the tree.
For an exact rebuild, keep the original KQ export. PyKotor’s ASCII
writer omits split-plane metadata. This node lives in the MDL. Area WOK files use the separate
walkmesh commands.

A tile can also include static `node light` children directly under
the root. Use `position`, `color`, `radius`, `shadowradius`,
`verticaldisplacement`, or `multiplier` for static controllers. Use
`orientationquat X Y Z W` for an explicit time-zero orientation. Native
`mdl-ascii` exports include `controllerorder` when a light's records use a
different order from the encoder default. Keep that line for an exact rebuild
and update it if you add or remove a controller. Use `restposition X Y Z`
to set the position stored in the node header separately from the time-zero
`position` controller. `mdl-ascii-pykotor` represents the two fields with
`position` and `positionkey`. Flare
textures, sizes, positions, and color shifts must have matching counts.
Light nodes can appear alongside render and AABB meshes. A light-only tile
has an empty MDX companion. KQ can import PyKotor's brace-delimited light
nodes and single-row, time-zero controller keys. Keep the original KQ
export for exact rebuilds. Use `mdl-ascii-pykotor` to keep radius and flare
radius distinct in PyKotor. PyKotor can still omit dynamic-light fields
when it rewrites ASCII.

Use `node danglymesh` for a flexible render mesh. Include `displacement`,
`tightness`, `period`, and a `constraints` table with one numeric value per
source vertex. If a UV seam splits a vertex, kq copies its constraint to each
encoded vertex. Export with `cat --format mdl-ascii` or the matching MCP
format. PyKotor's ASCII constraint table has a different layout.

Use `node skin` with a `weights` table to bind a render mesh to named bones
in the same model hierarchy. Give each source vertex one row of up to four
bone and weight pairs, such as `thigh 0.75 shin 0.25`. Weights must sum to 1.
kq copies each row to any vertices split at UV seams and derives inverse
bind poses from the bones' rest transforms. Use `cat --format mdl-ascii` for
supported binary models whose weights and bind poses can be rebuilt exactly.

For retail Lightsaber models, `cat --format json` and `kq_cat` expose the
dedicated geometry under each node's `saber` field. Its `vertices` are in
MDL storage order with normals and UVs, and its `triangles` index those
vertices in draw order. `sequence_counters` preserves the two native header
values that MDLOps ASCII calls `inv_count`. The `mesh` field describes the base
mesh. This inspection also works when the model's companion MDX is absent.

To author that node with `model-build --input-format ascii` or
`kq_model_build`, use `classification Lightsaber` and a braced
`node lightsaber NAME` block. Give it the base mesh's 176 indexed `verts`
with normals, its `faces`, and two unsigned integers on `inv_count`. The
separate `saber_verts 176` table contains one row of `x y z nx ny nz u v`
per vertex in native storage order. This keeps the stored normals and UVs
separate from the base mesh. Use `cat --format mdl-ascii` to recover that
source from a supported pair. KQ checks the rebuilt MDL and MDX for exact
equality before returning editable ASCII.

A render mesh can parent another render mesh, a dummy group, or an effect
node. Its `position` and `orientation` are local to the named parent. Flat
ASCII uses an axis and angle in radians for `orientation`. Native kq
export uses `orientationquat x y z w` to keep the stored quaternion exactly.
If the standard mesh projection cannot reproduce the stored normals,
`cat --format mdl-ascii` can use a braced mesh block with indexed positions,
normals and UVs. It returns the source only when both rebuilt files match
byte for byte. Keep those inline vertex rows when editing the native export.
Use `scale` for a uniform local scale. The writer leaves the vertices in
mesh space and computes model bounds from their positions in the full
hierarchy.

If a mesh stores different orientations in its node header and time-zero
controller, use `cat --format mdl-ascii` or decoded JSON to keep both. Native
ASCII writes the controller as `controllerorientationquat X Y Z W`. The
ordinary mesh transform describes the node header.

For lights, native ASCII writes the node-header orientation as
`restorientationquat X Y Z W`. The optional `orientationquat` row still
describes the time-zero controller. Decoded model JSON retains both.

Use `diffuse R G B`, `ambient R G B` and `transparencyhint N` on render
or AABB nodes to preserve their mesh-header appearance. Omitted values use the
usual mesh defaults.

An AABB node can also include `tverts` and face UV indices when the collision
mesh stores its first UV channel. Two face corners that reference the same
stored vertex must use the same UV. Omit `tverts` for collision meshes without
UVs. Collision meshes can also carry a native `render 1` flag and the same
`animateuv` fields as render meshes. Native export retains those fields.

Native ASCII can include a `normals` table with one MDX normal per collision
vertex. Omit it to derive normals from the faces. Native export writes the
table when the stored values differ from the face-derived values.

Use the ordinary `position`, `orientation`, `scale`, `alpha`, and
`selfillumcolor` fields for authored static AABB nodes. The position and
orientation describe the node. Vertices and AABB tree bounds stay in local
coordinates. Decoded-model JSON projection requires the static position and
orientation controllers to match the corresponding node header. If normal smoothing
cancels during a decoded-model build, kq retries using the document’s stored
render vertices where their normal and texture coordinates are complete.

Use `animateuv 1` on a mesh with `uvdirectionx` and `uvdirectiony` for
scrolling UVs. `uvjitter` and `uvjitterspeed` carry the additional native
settings. Native ASCII export preserves them so the editable source can
reproduce both files.

Use `node emitter` directly under the root for a static particle emitter.
The importer accepts MDLOps fields and PyKotor's brace-delimited nodes with
single, time-zero controller rows. Use `m_sDepthTextureName` for the resource
name and `depth_texture 1` to enable it. An emitter-only model has an empty
MDX companion. Use `mdl-ascii-pykotor` to keep position and orientation
controller rows when exchanging supported emitters with PyKotor. Keep the
checked `mdl-ascii` export for exact rebuilds.
It preserves nonzero reserved bytes and unknown flag bits that PyKotor or
MDLOps can drop when they rewrite ASCII.

Use `ignorefog 1` for a tile that should ignore fog, or `ignorefog 0` for
one that should receive it. `setanimationscale` sets the scale in the model
header. Omit the directives for the defaults of `ignorefog 0` and
`setanimationscale 1`. ASCII export writes both values so another editor
can preserve them.

Place `newanim` blocks between `endmodelgeom` and `donemodel` to add clips.
Give each clip a length in seconds. You can add timed events, a transition time,
and linear `positionkey`, `orientationkey`, and `scalekey` tracks. For
`positionbezierkey` and `scalebezierkey`, each row gives the time, the value,
and both handles in Odyssey file order. A position row has 10 numbers (time
and three XYZ tuples). A scale row has four numbers (time and three scalars).
Use a single track for each property on a node. For example, choose either
`scalekey` or `scalebezierkey` for the mesh scale. Orientation rows use an axis
and an angle in radians. Use `node dummy` in a clip and give it the exact
name of its geometry node and the same parent. An unkeyed dummy group
stays in the animation tree when its descendant has keys. Emitters
also accept linear and Bézier animation keys for particle properties,
including birth rate, size, opacity, velocity, and color. Render mesh nodes accept linear `alphakey`
rows with an opacity and `selfillumcolorkey` rows with RGB values. Their
`alphabezierkey` and `selfillumcolorbezierkey` forms store the key value
followed by its two control handles in file order.
The PyKotor ASCII importer also accepts its controller-100 spelling
`verticaldisplacementkey` and `verticaldisplacementbezierkey` on render meshes.
Light animation nodes accept linear and Bézier keys for color, radius,
shadow radius, vertical displacement, and multiplier. PyKotor ASCII
can call an emitter's birth-rate track `radiuskey`. Kq interprets
that spelling by node type. AABB collision stays static.
ASCII can specify Other, Effect, Tile, Character, Door, Lightsaber,
Placeable, or Flyer. These classifications preserve the header on the same
supported geometry and animation subset. An omitted classification
defaults to Tile. `classification_unk1` can set the separate header byte
explicitly. It defaults to 4 for Placeable and 0 for the other classes.

Set `compress_quaternions 1` to pack animation orientation keys in the
native PC format. Omit the directive to keep full-precision keys. When
`mdl-ascii` exports a packed track, it writes `orientationpackedkey`
rows with a time and a 32-bit hexadecimal word. This also preserves
models that mix packed and floating-point tracks. The exact
`mdl-ascii-pykotor` projection requires floating-point orientations.
Unsupported directives produce an error before the output directory is created.
For a door that uses the first open state, name the clips `opening1` and
`closing1` so the normal open and close actions can find them.

To export a supported PC tile as recompilable ASCII:

```sh
kq cat floor.mdl --from floor-assets/floor.mdl --format mdl-ascii > floor-ascii.mdl
```

Keep the loose MDX beside the MDL, or select the archive that contains both
resources. kq checks that rebuilding the exported text reproduces the
original MDL and MDX byte for byte before printing it. This also works for
supported tile clips. If the compiler cannot reproduce a model, kq returns
an error. MCP `kq_cat` accepts
`"format": "mdl-ascii"` and returns the full text in
`structuredContent.ascii`.

To inspect an exported tile in a PyKotor script, read the ASCII file with
`read_mdl("floor-ascii.mdl", file_format=ToolsetFormat.MDL_ASCII)`.
For an editable round trip, keep that ASCII file and pass it back to
`kq model-build --input-format ascii`. The same command accepts PyKotor's
flat tile export with indexed positions and diffuse UVs. If the export omits
normals, kq computes them from the faces and smoothing groups. If the mesh
has a lightmap, include a second UV pair on every vertex and name the
lightmap texture. Keep the original pair if you need to recover custom
normals or other data omitted by an external exporter.

### Edit an existing model header

Use `model-header-set` to edit fog or inherited animation scale in a binary
PC Odyssey MDL. You can use a loose file or a resource from a KotOR install,
including models with multiple meshes or extra node types.

```sh
kq -i ~/kotor model-header-set room.mdl --affected-by-fog false --output room-edited.mdl --dry-run
```

Remove `--dry-run` to write the MDL. If you install it under a new name,
keep the original MDX bytes in the companion file with that same basename.
MCP exposes the same operation as `kq_model_header_set`.

Use `model-material-set` to replace a texture or lightmap reference without
rebuilding the model. It updates every matching mesh in the selected slot.
The replacement is a resource name, so the texture file must also be
available in the game install.

```sh
kq -i ~/kotor model-material-set room.mdl old_wall new_wall --slot diffuse --output room-edited.mdl --dry-run
```

Select `--slot lightmap` to update only lightmaps. MCP exposes
`kq_model_material_set`.

To change the existing resource in a module, select the source and destination
explicitly. Both model editors accept `--to module:NAME` and `--to override`.
The MDL keeps its resource name and the write leaves its MDX companion alone.

```sh
kq -i ~/kotor model-material-set room.mdl old_wall new_wall --slot diffuse \
  --from study.mod --to module:study --dry-run
```

Remove `--dry-run` to apply the edit. kq backs up the module before replacing
it. MCP accepts the same install destinations in the `to` argument. When
writing a module copy, check `shadowed_by` in the result if you also have a
copy in Override.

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

To get editable JSON from a rebuildable walkmesh:

```bash
kq cat ./room.wok --format walkmesh-source > room.json
kq walkmesh-build room.json -o rebuilt.wok
```

Use the same output extension as the original. The JSON preserves indexed
geometry, surface materials, walkability, area transitions and object hooks.
The builder regenerates face planes, adjacency tables and the area AABB tree.
The export checks that the builder accepts the source before printing it.
In MCP, pass `"format": "walkmesh-source"` to `kq_cat` and use its
`structuredContent` as the builder input.

For MDLOps ASCII interchange, use `walkmesh-ascii` and select ASCII input
when rebuilding:

```bash
kq cat room.wok --from room.wok --format walkmesh-ascii > room.wok.ascii
kq walkmesh-build room.wok.ascii --input-format ascii -o rebuilt.wok
```

Area ASCII accepts a single WOK node, including counted MDLOps `roomlinks` and
PyKotor `node aabb` output. The builder derives its own AABB and adjacency
tables. For a placeable, run the same commands with a PWK and use
`use01` and `use02` dummy positions for the relative hooks. Use JSON for
absolute PWK hooks and custom area walkability. MCP `kq_cat`
returns ASCII in `structuredContent.ascii`, and `kq_walkmesh_build`
accepts `"input_format": "ascii"`.

To compile a combined MDLOps ASCII DWK, select each door state explicitly:

```bash
kq walkmesh-build door.dwk.ascii --input-format ascii --door-state closed -o door0.dwk
kq walkmesh-build door.dwk.ascii --input-format ascii --door-state open1 -o door1.dwk
kq walkmesh-build door.dwk.ascii --input-format ascii --door-state open2 -o door2.dwk
```

The combined file must provide three named meshes and the four door hook
dummies. The output uses the selected mesh and derives its hook slots
using the MDLOps conventions. Pass `"door_state"` to `kq_walkmesh_build`
for the same selection. To extract editable source from an individual
binary DWK, use `cat --format walkmesh-source`.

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

Compare two decoded resources with `delta`, `diff` or `compare`. Output is a
`kq-delta-1` document (JSON Patch
ops). `--text` prints `+`/`-` gron lines. Exit `5` when they differ.

```bash
kq delta n_bastila.utc --shadow
kq delta appearance.2da --from Override --against 'data/2da.bif'
kq delta a.json b.json
kq diff original.ncs rebuilt.ncs
kq diff -u before.nss after.nss -o changes.diff
kq diff -U5 --disasm original.ncs rebuilt.ncs
kq diff --hex original.ncs rebuilt.ncs
kq diff --stat appearance.2da --shadow
kq delta n_bastila.utc --other /path/to/vanilla -o change.json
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

For two NCS V1.0 resources, `delta` also compares the entire byte streams.
The `ncs` field reports `exact`, both SHA-256 hashes and zero-based offsets
of the first file and post-header differences with instruction context.
A byte difference sets `equal` to false and returns exit 5 even when the
decoded `ops` list is empty. The `changes` count and `kq patch` refer only
to decoded operations. The same checks run through the read-only MCP tool
`kq_delta` with `left` and `right`. See the
[corpus verification guide](docs/reconstruction/README.md) for batch analysis.
For a source proposal, use [`kq reconstruct`](docs/reconstruction/strategy-comparison.md)
or the read-only `kq_reconstruct` MCP tool. The [combined recovery workflow](docs/reconstruction/recovery.md)
adds cross-script evidence and recompiles all changed consumers.
See [incremental reconstruction](docs/reconstruction/incremental.md) for caches, benchmarks and unresolved aliases.

Use `-R` to reverse a comparison, `--quiet` to return just the exit
status, and `--stat -p` for a summary and patch. Advanced modes such as
`--word-diff`, `--check`, `-w`, `-S`, `-G`, `-W` and filesystem tree
comparison with `--no-index` require Git on PATH. See
[Git-style comparisons](docs/user-guide.md#git-style-comparisons).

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

### Edit a position in an existing layout

Use `layout-position-set` or the MCP tool `kq_layout_position_set` for a
zero-based room, track, obstacle or door-hook row. Canonical LYT output is the
default. Add `--preserve-source` to change only the selected coordinate tokens,
and `--compatible` when the input has retail text after `donelayout`.

```bash
kq -i ROOT layout-position-set area.lyt --from area.mod --section door-hook \
  --index 0 --position=1.5,-2,0 --preserve-source --to module:area --dry-run
```

Inspect the destination and position in the preview before applying the edit.
Changing a LYT position leaves associated WOK and other resources in place.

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
| Validate the scene before play | `module-check study --all-areas --layout --blueprints --dialogues --scripts --links` | `kq_module_check` with `module: "study"` and the corresponding boolean options |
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
kq unpack modules/mymod.mod -o ./extracted --preserve-names
kq pack ./extracted -o ./repacked.mod --preserve-names
kq unpack modules/mymod.mod -o ./scripts --filter '*.nss' --dry-run
kq unpack ./chitin.key -o ./scripts --filter '*.nss'
kq unpack ./data/scripts.bif --key-file ./chitin.key -o ./scripts
kq rm custom.utc --from override
```

By default, `unpack` uses lowercase names and `pack` canonicalizes them.
When moving an ERF-family or RIM archive through a directory, pass
`--preserve-names` to both commands, or set `preserve_names: true` in
`kq_unpack` and `kq_pack`. This keeps the spelling of valid names,
including capital letters and internal spaces. Unrecognized resource types keep their numeric IDs through the numeric type filenames produced by unpack. If two inputs still resolve to
the same name and type, both modes of `pack` report the collision before
writing the archive.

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
kq dialogue build - --output ./study_chat.dlg --dry-run < study_chat.json
kq dialogue build - --output ./study_chat.dlg < study_chat.json
```

Use an entry ID for a start or reply link and a reply ID for an entry link.
Keep links in the order the game should consider them. Use a string for inline
English text or `{"strref": 42}` to look it up in the game's talk table. Set
`condition` on a link and `script` on a node to reference compiled NWScript
resources. KotOR II also supports `condition2` and `script2`.
Set an entry's `static_camera_id` to the positive camera ID from the
area's GIT. `dialogue build` writes the native static camera angle (6)
and camera ID together. Entries without that setting keep their normal
camera behavior. The referenced camera needs to be present in the area
where the conversation runs.
The MCP tool is `kq_dialogue_build`.

List DLG links and identify dangling targets. Use a link path from the graph
or a path such as `StartingList[0]` to retarget one link. Entry and reply
indices are zero-based.

```bash
kq dialogue graph conversation.dlg
kq dialogue redirect conversation.dlg 'StartingList[0]' 1 --dry-run
kq dialogue redirect ./conversation.dlg 'StartingList[0]' 1 --output ./edited.dlg
```

To check a dialogue's static camera IDs before playing it, pass the
area GIT and choose the source for each indexed resource independently.

```bash
kq --install ./sky-study dialogue graph study_chat.dlg --from study.mod \
  --camera-area atrium.git --camera-from study.mod
```

`static_cameras.check` reports references to missing or duplicate cameras
and invalid IDs. The MCP arguments are `camera_area` and `camera_from`.

Add `--scripts` to check compiled NCS references for dialogue actions,
link conditions, and the end and abort events. The `scripts.bindings` list
names the native field path and selected NCS source. A missing or unreadable
script makes `scripts.valid` false and returns exit 5. For a dialogue indexed
inside a module archive, lookup defaults to that module and shared sources.
For a loose or shared dialogue in an installation, specify the intended module
with `--script-module`. For a standalone capsule or folder, the audit uses that
container alone. The MCP arguments are `scripts` and `script_module`.

```bash
kq --install ./sky-study dialogue graph study_chat.dlg --from study.mod --scripts
kq --install ./sky-study dialogue graph ./edited.dlg --scripts --script-module study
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

To create a DLG from a Twine JSON story exported by kq or PyKotor, use
`twine-import`. Give each passage a unique name and ID, tag it `entry` or
`reply`, and point `startnode` at an entry ID. Links go after the text and
alternate between entries and replies. Link captions are only used in Twine.

```sh
kq dialogue twine-import ./story.json conversation --dry-run
kq dialogue twine-import ./story.json conversation --output ./conversation.dlg
```

Import carries over the passage text, start and link order, and supported
`metadata.custom` fields (`strref`, `speaker`, `sound`, and `vo_resref`).
It reads `kq-startnodes` when present. Use `twine-apply` on the original DLG
when you need to retain its scripts, conditions, and other translations.
The MCP write tool is `kq_dialogue_twine_import`.

### `kq faction`

Inspect the faction list and directional standings in a KotOR save.
The target can be a save folder, `SAVEGAME.sav`, or a loose `REPUTE.FAC`:

```sh
kq faction show ./save-copy
kq faction set-reputation ./save-copy Friendly_1 Hostile_1 73 --dry-run
kq faction set-reputation ./save-copy Friendly_1 Hostile_1 73 -o ./edited.sav
```

The first faction observes the second. Use a faction ID or name. The game
ignores rows with faction ID 0 in the subject slot. The command preserves
those stored rows and refuses to write another one. It keeps the reverse
standing and other capsule resources intact. Use `--in-place` to replace
the selected file with an automatic backup. The MCP tools are
`kq_faction_show` and `kq_faction_set_reputation`.

### `kq journal`

Inspect module journal quests and set the completion flag on an existing
entry. This edits quest definitions in a JRL resource.

```sh
kq journal show global.jrl
kq journal set-end global.jrl example_quest 10 completed --dry-run
```

The MCP equivalents are `kq_journal_show` and `kq_journal_set_end`.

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

### `kq save`

List and edit named boolean, number, string, and location globals in a KotOR
save. Pass a save folder, a loose `GLOBALVARS.res`, or a `SAVEGAME.sav` that
contains that resource. A loose global variable table takes precedence when
both files are present.

```bash
kq save globals ./saves/slot1
kq save set-global ./saves/slot1 SAMPLE_FLAG true --dry-run
kq save set-global ./saves/slot1 SAMPLE_FLAG true --in-place
```

The new value uses JSON. Quote strings and use an object with three-number
`position` and `orientation` arrays for locations. For instance,
`'{"position":[1,2,3],"orientation":[0,1,0]}'` describes one location.
An edit writes to an explicit output file or updates the input atomically
with an automatic backup. The MCP equivalents are `kq_save_globals` and
`kq_save_set_global`.

Use `kq save metadata ./saves/slot1` to inspect the display title, area,
last module, and any recorded play time or cheat flag. A save with no
`SAVEGAMENAME` field reports a null title. To preview a display rename, run
`kq save rename ./saves/slot1 "Study arrival" --dry-run`. Use `--in-place`
to update the native metadata with a backup, or `--output FILE` to write a
copy. The command leaves the slot directory name alone. The MCP equivalents
are `kq_save_metadata` and `kq_save_rename`.

Use `kq save party` to inspect party credits, experience, roster, and
companion slots in `PARTYTABLE.res`. KotOR II saves can also carry components,
chemicals, and companion influence. Pass a save folder, a loose party table,
or a capsule containing the table.

```bash
kq save party ./saves/slot1
kq save set-party ./saves/slot1 credits 1200 --dry-run
kq save set-party ./saves/slot1 influence 60 --npc-slot 2 --in-place
```

The MCP equivalents are `kq_save_party` and `kq_save_set_party`.

```sh
kq save inventory ./saves/slot1
kq save set-inventory ./saves/slot1 2.0 stack-size 12 --dry-run
kq save set-inventory ./saves/slot1 2.0 charges 4 --in-place
```

Item paths use zero-based indices. `2.0` selects the first item inside the third
top-level item. The MCP equivalents are `kq_save_inventory` and
`kq_save_set_inventory`.

Use `kq save journal ./saves/slot1` to find a saved quest's plot ID and state.
To preview a change to an existing entry:

```sh
kq save set-journal-state ./saves/slot1 study_quest 2 --dry-run
```

Use a state defined for that plot in the game's journal. This updates the saved
state and retains the entry's original timestamps. Use `--output` for a separate
copy or `--in-place` to update the selected party table or capsule with a backup.
MCP exposes the same operations as `kq_save_journal` and
`kq_save_set_journal_state`.

Save edits rebuild the selected GFF resource by default. Use
`--preserve-gff-layout` (`preserve_gff_layout` in MCP) to keep its original table
layout and change only the selected same-size field values. Preview also checks
whether the change fits the original layout. If it does not fit, the edit stops
before writing. For an edit inside `SAVEGAME.sav`, the option applies to the
embedded GFF, and KQ still uses the normal capsule replacement and backup path.

### `kq generate-patch`

Generate a package for selected differences between two installations of the
same game. Select loose GFF, 2DA or SSF resources already present in both
Override directories, new Override files (including ones that shadow stock
resources), or appended entries in the root `dialog.tlk`. Use `--scan` to
discover indexed Override resources and root talk tables in both installations.
Use `--module study.mod` to compare GFF changes inside that archive in both
installations. Pass explicit resources or scan the archive. Other copies of
those resources do not affect the comparison. The generated GFF sections
target that archive through `!Destination`. New resources go into the target
archive through `InstallList` and preserve any conflicting copy already
installed there. Changed MDL, MDX, TGA, TPC and TXI assets use whole-file
replacement in the selected archive or in Override. Select the changed
model and any companion files or textures it needs.
Repeat `--module` to include more
archives in the same package. Scan mode discovers changes in each archive,
while explicit resource names must exist in every selected archive. The
command reports unsupported changes, including removals, before writing.

```bash
kq generate-patch ./clean ./modified --resource camerastyle.2da \
  --resource dialog.tlk --output ./my-patch --dry-run
kq generate-patch ./clean ./modified --scan --output ./my-patch --dry-run
kq generate-patch ./clean ./modified --module study.mod --resource module.ifo \
  --output ./module-patch --dry-run
kq generate-patch ./clean ./modified --module study.mod --resource room.mdl \
  --resource new_wall.tga --output ./material-patch --dry-run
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

To edit an LTR, pass a loose file path or select an indexed resource by name.
For example, this previews an edit to the LTR named `names` in a game install.

```sh
kq -i ./game ltr-edit names.ltr '[{"position":"start","letter":"a","chance":0.75}]' -o ./names.ltr --dry-run
```

Use `--from` to select a specific indexed container. Use `-o` for a loose
file or `--to override` or `--to module:<name>` to write into an install.
To edit the copy inside a module even when an Override copy exists, select the
same module explicitly on both sides.

```sh
kq -i ./game ltr-edit names.ltr '[{"position":"start","letter":"a","chance":0.75}]' --from study.mod --to module:study --dry-run
```

Remove `--dry-run` to apply the edit. Updating an existing module creates a
backup unless you pass `--no-backup`. The MCP tool `kq_ltr_edit` accepts
`install`, `input`, `from`, and either `output` or `to`.

To bring in an entire LTR you authored in PyKotor, import the native file.
Use an explicit destination and preview first.

```sh
kq -i ./game import ./names.ltr --format native --to module:study --dry-run
```

Use `export` and `import --format typed` or their `kq_export` and `kq_import`
MCP tools to carry the complete table in `kq-typed-1` JSON. The typed document
stores the validated native bytes as base64, including trailing bytes. For
individual probability edits, use `ltr-edit`.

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
without door hooks, room transitions, animation parents, or attached models. Texture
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
commands require a new output directory. Models named by reference nodes travel
with the kit, together with their own model and material dependencies.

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
| List or extract an archive | `kq --install ARCHIVE ls` lists members. `kq unpack ARCHIVE -o DIRECTORY` extracts them. Add `--filter '*.utc'` to extract only creature templates, or filter by ResRef with a pattern such as `--filter 'p_cand??'`. |
| Repack a module or RIM archive | Use `unpack --preserve-names` followed by `pack --preserve-names` to keep valid name spellings and unknown numeric resource IDs. |
| Find the copy a game loads | `kq --install ROOT which NAME.EXT`, followed by `cat` or `get`. |
| Inspect an area's room references | `kq --install ROOT layout-check --area AREA --module MODULE`. Existing LYT/VIS paths also work. |
| Verify a module's entry area | `kq --install ROOT module-check MODULE` or `kq --install MODULE.mod module-check`. Checks the IFO and the entry area's ARE and GIT within the selected module or capsule. Add `--all-areas` to check the IFO area list and the ARE/GIT pair for every declared area. Exit 5 reports invalid relationships or resources. |
| Convert a texture | `kq texture-convert INPUT --to tga -o OUTPUT.tga`. Choose the destination explicitly. |
| Compare a module or installation | `kq --install ROOT module-diff OLD.mod NEW.mod` compares archive member payloads. `kq --install OLD install-diff NEW` compares indexed copies across installations. |
| Generate a module patch | See [`kq generate-patch`](#kq-generate-patch). |

Use these examples to translate existing workflows. kq uses its own command
arguments and JSON output. PyKotor package projects defined in
`pykotorcli.cfg` still use PyKotor for their existing build sequence.

### Pack resources from a PyKotor project

If your target already has converted resources and compiled scripts, copy
the files you want in the module into a clean staging directory. Apply the
target's file filters first. For example, if the target filters out
`scratch.*`, leave `scratch.nss` out of `staged/`. Keep your
`pykotorcli.cfg` for the steps that prepare those resources.

```sh
kq pack staged/ -o review.mod --dry-run
kq pack staged/ -o review.mod
kq --install review.mod ls
```

In MCP, call `kq_pack` with `dir: "staged/"`, `output: "review.mod"`,
and `dry_run: true` to preview. Call it again without `dry_run` to write
the archive. The pack step archives the files in the staging directory.
Run conversion and compilation as separate steps before staging.

### Round-trip a typed archive

Exports from `kq export ARCHIVE --format typed` set
`ordered_directory: true`. When you import that JSON, KQ keeps directory
entries in their original order, including repeated names and names that
differ only by case. Each entry keeps its own payload and numeric resource
type. Keep the marker when editing the export. Older exports can opt in
by adding it if every resource has a numeric `res_type`.
Ordered imports also preserve native Latin-1 member names that fit in the
16-byte native name field.
In ordered mode, optional numeric metadata defaults to zero when omitted.
An invalid value, such as `reserved_erf: 65536`, causes the import to fail
before writing the archive.

Typed ERF, MOD, HAK, and SAV exports include the original header's
`build_stamp` when present. Keep its `year` and `day` to preserve those
raw unsigned 32-bit values on ordered import. Omit the stamp to use the
current build date. Imports without `ordered_directory: true` use the
current build date for these archive kinds. RIM has no build stamp and
rejects one on ordered import.

### Bring an edited GFF into a module

Save the resource as native GFF in PyKotor or Holocron Toolset. For example,
save an edited IFO from Sky Study as `edited.ifo`, then preview and apply it
to the `study` module in an expendable game root.

```sh
kq -i ROOT import edited.ifo --format native --as module.ifo --to module:study --dry-run
kq -i ROOT import edited.ifo --format native --as module.ifo --to module:study
kq -i ROOT module-check study
```

Native GFF import rebuilds the resource from its decoded fields and backs up
the destination archive. To continue editing in KQ's typed JSON format, run
`kq export edited.ifo --format typed -o module.json`. Use that export with
`kq import module.json --format typed -o rebuilt.ifo` to write a loose IFO.

If you need to keep the supplied IFO payload byte for byte, use the archive
`add` command with the file as its source.

```sh
kq add ROOT/modules/study.mod module.ifo '{"source":"edited.ifo"}' --in-place --dry-run
```

Remove `--dry-run` to replace the member and back up the module.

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

- `cat` shows TPC metadata and embedded TXI. For native flipbooks it also
  shows the frame grid, playback rate and mip levels per frame.
- `texture-convert` handles TGA, TPC and DDS. `sound-convert` handles WAVE,
  MP3 and BMU.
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

After importing placed objects, run `kq -i ROOT module-check MODULE --all-areas --blueprints`. Use `blueprints: true` and `all_areas: true` with the read-only `kq_module_check` tool. The report identifies each source area, placement list, zero-based row, expected blueprint, and resolved source. Missing or malformed blueprints cause exit 5. In an installation, the check searches the selected module and shared sources such as Override and chitin. In a standalone capsule, it checks the capsule alone. Inline waypoints with no assigned blueprint are skipped.

When a module also has event scripts, run `kq -i ROOT module-check MODULE --all-areas --blueprints --scripts` or add `scripts: true` to `kq_module_check`. This checks declared event bindings in the module IFO, area AREs, GIT placements and their resolved blueprints. The report identifies the owner, field and resolved compiled NCS. A loose NSS source alone won't satisfy an event binding. Blank event slots are skipped. Use `--blueprints` alongside `--scripts` to report missing blueprint files. Combine `--scripts` with `--dialogues` to check scripts in conversations reached through placements. Use `dialogue graph --scripts` to check a particular DLG. Calls made from inside bytecode are outside these checks.

Run `kq -i ROOT module-check MODULE --all-areas --blueprints --dialogues` to check conversations named by placed creatures, doors and placeables. The read-only MCP argument is `dialogues: true`. Each finding gives the placement, the resource that supplied the conversation field, the resolved DLG source, and any missing dialogue or dangling links. An inline GIT conversation takes precedence over the blueprint. The check searches the named module and the installation’s shared resources, or only the supplied capsule when checking a standalone module.

Add `--dialogue-cameras` or MCP `dialogue_cameras: true` to check the static camera IDs in those conversations. Each placement uses the camera list in its own area GIT. A dialogue used in two areas may resolve in one area and report a missing camera in the other. The report includes the DLG entry and camera ID for each reference, plus duplicate IDs and malformed camera rows.

Run `kq -i ROOT module-check MODULE --all-areas --audio` after assigning area
music or ambience. The read-only MCP option is `audio: true`. The report gives
the GIT field, the zero-based row in `ambientmusic.2da` or `ambientsound.2da`,
and where the track resolved. An explicit blank resource slot is valid.
Default zero slots don't require a table in an otherwise silent starter
template. Missing tracks or malformed references return exit 5.

Use `module-check --sound-emitters` or the read-only MCP option
`sound_emitters: true` to check audio clips on placed sound emitters. The
report names the GIT or UTS that supplied each clip and the resolved resource.
Missing templates, missing clips and malformed references return exit 5.

Add `--layout` (MCP `layout: true`) to include the same room and WOK checks as
`layout-check --walkmeshes` for the selected areas. Each area reports where its
LYT and VIS resolved, missing room references and any out-of-range WOK
transitions. Missing or unreadable layout data and invalid references return
exit 5. Rooms without WOK files and transitions without a matching reverse
edge are also listed for inspection.

Add `--layout-models` to `module-check --layout` (MCP `layout_models: true`)
to check the MDL and MDX resources used by LYT rooms, tracks and obstacles.
The audit also reports direct textures, lightmaps, supermodels and attached
models named by reference nodes. It flags an MDX shorter than its MDL declares. To check one area on its own, use
`layout-check --area AREA --models` or `kq_layout_check` with `models: true`.

For stock layouts with text after `donelayout` or an inaccurate VIS observer
count, add `--layout-compatible` to `module-check --layout`, or
`--compatible` to `layout-check`. The corresponding MCP options are
`layout_compatible` and `compatible`. The report keeps source line diagnostics
separate from missing rooms and invalid transitions, so recovering the input
doesn't hide broken references. The original files are left intact.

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

Use `--pass-through-if-exact` to allow the unchanged input as a fallback. kq
tries every recovery proposal first. If none matches, it compiles a temporary
copy of the original source with the same compiler, game, selected declaration
profile and include directory. It prints the original source bytes only when
the complete compiled NCS equals `--reference`. This preserves line endings and
source encoding; it does not establish the source's historical provenance.
The flag cannot be combined with `--counterpart` or any `--emit-*-include` mode.

A fallback that fails compilation or differs leaves the normal recovery exit
status in place: 3 with no proposals, 5 if any proposal compiled, or 1 if all
proposals failed compilation. Empty source is never emitted as a successful
fallback. Python, process-launch and file I/O errors still fail the command.
Keep the output separate from the input, as in the example above.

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
