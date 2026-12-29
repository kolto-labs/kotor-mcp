# Play the Sky Study template with reone

Sky Study uses Odyssey data formats for both KotOR editions. Generate each game root in a new directory. The original scenario starts on a textured platform with a controllable character, a walkmesh, and a scripted threshold.

```sh
cargo install --git https://github.com/kolto-labs/kotor-mcp \
  --rev 46018b2a28939e70eaa23a53035911f6660a5684 --locked kq-cli
kq init-game --game k1 --output "$PWD/sky-study-k1"
kq init-game --game k2 --output "$PWD/sky-study-k2"
```

## Asset and tool licenses

The clean-room Sky Study and template assets that we authored from scratch and
track as generated outputs are dedicated under
[CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/). Retail game
assets, user-supplied content, and third-party components retain their
respective terms. See the [recorded distribution decision](https://github.com/kolto-labs/kotor-mcp/issues/122#issuecomment-7977761697).

The KQ workspace and `kq-cli` are [MIT](../LICENSE). KQ ships its MIT
notice, [dependency license inventory](../crates/kq-cli/DEPENDENCY-LICENSES.txt),
and [third-party notices](../crates/kq-cli/THIRD-PARTY-NOTICES.txt).
Provide reone and its platform libraries on the host. Install `odynsscomp` and
`OdyPatcher` separately under AGPL-3.0. KQ links neither tool. The runtime,
platform libraries, and external tools ship separately from KQ. Runtime and
patcher notices come with their respective packages.

## Mirror the names in a retail layout

For installation testing, pass `kq init-game` a names-only JSON file
with the game edition and root-relative paths from a clean installation.
The layout contains no source file contents or hashes.

```json
{
  "game": "k2",
  "files": ["chitin.key", "data/templates.bif", "modules/example.rim", "streamvoice/example.wav"]
}
```

```sh
kq init-game --game k2 --layout k2-paths.json --output "$PWD/k2-fixture" --dry-run
kq init-game --game k2 --layout k2-paths.json --output "$PWD/k2-fixture"
```

The generator keeps the original Sky Study assets and adds format-valid
stand-ins at supported paths. Extra BIFs are listed in the generated KEY.
An empty module archive can exercise archive handling. Patches that
expect stock module members or table rows need fixtures with those
structures. The JSON report separates `starter_files`, `generated_files`,
and `unsupported_files`. It leaves unsupported executable and codec
paths absent. Empty starter directories use the spelling from the layout
when its file paths agree. In K2, the starter module and menu sounds
follow the stock Windows `Modules` and `StreamSounds` spelling if
the layout uses one spelling consistently for that directory.

To start from an existing install's indexed file and resource names, export
the layout and use it as the input for a separate generated root.

```sh
kq -i /path/to/kotor install-layout --all-files --room-shapes --table-shapes --talk-table-shape --output k1-layout.json
kq init-game --game k1 --layout k1-layout.json --output sky-study-k1 --menu
```

`kq_install_layout` accepts the same install and output paths. Use `dry_run`
to preview counts and the destination. The layout preserves physical copies
in different archives and includes root-level capsules such as `patch.erf`.
It contains relative paths and resource names, with
no source bytes or absolute paths. The generator keeps its original starter
archives when their paths occur in the layout. Capsule member names keep
their original case and embedded spaces. Pass `--table-shapes`,
or `table_shapes: true` through MCP, to add the ordered column names and row
labels from physical KEY/BIF tables. Override copies do not affect the captured
shapes. The exported layout contains no table cells. Pass `--room-shapes`, or
`room_shapes: true` through MCP, to add ordered LYT room names, VIS observers,
and the room names in each physical module ARE. The export keeps capsule LYT
and VIS shapes under their physical archive paths. It records missing
indexed MDL, MDX, and WOK dependencies. The generated layouts supply original
room positions and visibility. Use `--all-files`, or `all_files: true` through
MCP, to include regular files outside the resource index. The export records
their paths without opening their contents. `init-game` reports any listed
path for which it has no original writer. Add original table cell values and
dialogue shapes explicitly.

Use `bif_members` to populate a generated BIF listed in `files`.
For example, `"bif_members": {"data/templates.bif": ["example.uti"]}`
writes an original item record and adds its resource key to
`chitin.key`. Group names from `kq ls --source chitin --no-cache` by
BIF path when building this inventory. kq rejects duplicate resource
keys across BIFs. The report lists supported and unsupported members
for each archive.

If the layout places `globalcat.2da` in its BIF or in K1's global RIMs,
Sky Study uses the catalog from those archives. KQ adds the original threshold variable in an empty projected row
when one is available. This keeps the existing rows and the position at
which a patcher appends new rows. A starter root with no indexed catalog
uses a loose table in Override, as does a layout that requests that path.
If an installer recipe takes its input table from the patcher's own
data directory, that recipe still needs that input.

When the BIF inventory lists both halves of an MDL/MDX pair, kq builds
edition-specific files from one original static triangle and uses the
requested resource name. The pair can span BIFs. These stand-ins
exercise lookup, export, and replacement of paired model files. They
carry no retail geometry, animations, or collision. A half with no
listed companion remains unsupported.

When a patch expects a specific 2DA layout, add `bif_table_shapes`
keyed by the 2DA filename already listed in `bif_members`. Each shape
contains `columns` and `row_labels` arrays in their original order.
For example, `"bif_table_shapes": {"example.2da": {"columns": ["label", "icon"], "row_labels": ["0", "3"]}}`
creates a native table with empty cells at those coordinates. Use a
names-only projection of the source table. To seed original data for a
value-based selector or a cross-table reference, add a `cells` array
to the table shape. Each entry has a zero-based `row`, a `column` name,
and a string `value`. For example, `{"row": 1, "column": "label", "value": "fixture_item"}`
sets the label cell on the second row. Other cells remain empty.
K1 also uses these shapes for matching table names in `rims/global.rim`
and `rims/miniglobal.rim`, where the stock tables share the indexed
coordinate layout. This preserves the rows when the RIM supplies the
effective copy.

The fixture also writes WOK area walkmeshes and DWK/PWK object
walkmeshes using the same original triangle. WOK stands in for a
walkable surface with no area transitions. DWK and PWK use a
nonwalkable surface and neutral use hooks. These files exercise
collision resource lookup and replacement. Geometry, transitions,
and use positions for a specific room or object still need authoring.

Listed LTR name tables use original cumulative letter probabilities that
alternate consonants and vowels. The generated tables share this name
pattern across resource names and game editions.

Listed BMPs use an original uncompressed 24-bit pattern. Set
`"bmp_sizes": {"launcher/example.bmp": [182, 52]}` to preserve the
width and height for a listed path. BMPs without dimensions are 8×8.
Listed DDS files use the compact BioWare header and original 8×8 BC3
artwork with a complete mip chain.

Listed MP3 paths use an original fade-in and fade-out tone, encoded as mono
MPEG Layer III audio at 22,050 Hz. kq embeds the 731-byte clip so generating
the root needs no audio encoder. Reproduce it with FFmpeg 8.0.1 and libmp3lame:

```sh
ffmpeg -hide_banner -loglevel error -nostdin -f lavfi \
  -i 'sine=frequency=440:sample_rate=22050:duration=0.125,afade=t=in:d=0.02,afade=t=out:st=0.095:d=0.03' \
  -map_metadata -1 -c:a libmp3lame -b:a 32k -write_xing 0 -id3v2_version 0 \
  -f mp3 study_tone.mp3
```

Use `install-layout --audio-shapes` or MCP `audio_shapes: true` to record
listed MP3 files that contain MPEG Layer III audio inside RIFF/WAVE.
Use `--all-files` as well when the MP3 paths are outside the index.
The exported `riff_mp3_files` list contains paths only. These paths receive
an original 48,000 Hz stereo MPEG Layer III clip inside the RIFF/WAVE
container. Other MP3 paths continue to receive the raw mono fixture.
Reproduce the wrapped clip with FFmpeg 8.0.1 and libmp3lame:

```sh
ffmpeg -hide_banner -loglevel error -nostdin -f lavfi \
  -i 'sine=frequency=440:sample_rate=48000:duration=0.125,afade=t=in:d=0.02,afade=t=out:st=0.095:d=0.03' \
  -map_metadata -1 -fflags +bitexact -ac 2 -c:a libmp3lame -b:a 64k \
  -f wav study_riff_mp3.wav
```

Listed PDF and RTF paths contain original fixture documentation.
An app-ID `*_install.vdf` contains an empty Steam install script.
A listed [Steam Auto-Cloud marker](https://partner.steamgames.com/doc/features/cloud#steam_auto-cloud)
(`steam_autocloud.vdf`) uses an anonymous fixture account value of zero.
The retail launcher, executables and native libraries stay outside
the generated root.

Listed BIC paths contain an original level-one player character. It uses
typed creature stats and class and skill records, with empty equipment
and inventory lists. The filenames come from the layout. The character
data comes from the generator.

Listed BIK movie paths use the same original silent Bink 1 clip. It is
one second long, with a solid background for six frames followed by
six frames with a colored square. The generator includes the 1,460-byte
clip and needs no video encoder or retail footage at runtime.

To reproduce the clip, use FFmpeg 8.0.1 to make the source frames and
[mobipeg v5.0](https://github.com/quatric/mobipeg/releases/tag/v5.0) for
the Bink 1 encode. The commands use separate executables named
`ffmpeg` and `mobipeg`.

```sh
ffmpeg -hide_banner -loglevel error -nostdin -f lavfi \
  -i 'color=c=0x0f2740:s=64x64:r=12:d=1,drawbox=x=16:y=16:w=32:h=32:color=0xe9b44c:t=fill:enable=gte(n\,6)' \
  -pix_fmt yuv420p -f rawvideo study.yuv
mobipeg -hide_banner -loglevel error -nostdin -f rawvideo \
  -pixel_format yuv420p -video_size 64x64 -framerate 12 -i study.yuv \
  -c:v binkvideo -threads 1 -an -f bink study.bik
```

The resulting `BIKi` clip has SHA-256
`a0ea8fbe4f248d41ea9fe4d0361eaa25830e798c4dce971b976728256acc5cd6`.
FFmpeg 8.0.1 decodes all 12 frames.

Listed loose MDL and MDX files in `override` use the same original
model geometry as the generated BIF model of the same name. A loose
file is generated if the layout lists its companion in `override` or
both halves in `bif_members`. When the companion is in a BIF, the
generator writes only the listed loose file. It reports unpaired
models without indexed companions as unsupported.
For `kq cat --format mdl-ascii`, select the BIF copy with `--from` so
the exporter reads both model files from the same source.

To generate a named BIF layout, list its `.lyt` in `bif_members` and add
that layout's ordered room names under `bif_room_layouts`. For example,
`"bif_room_layouts": {"sample": ["room_a", "room_b", "room_a"]}` preserves
all three slots. An empty list writes a layout with zero rooms. kq places
the rooms four units apart along the X axis.

List each room's MDL, MDX, and WOK in `bif_members` to supply original
models and walkmeshes. If the inventory itself lacks a dependency, list
its exact resource name in `bif_missing_room_resources`, for example
`"bif_missing_room_resources": ["room_b.wok"]`. kq preserves the room
reference, leaves the dependency absent, and reports the gap.
The literal `****` placeholder is kept as a slot without a model dependency.

Loose LYT and VIS files in Override are exported under `loose_room_shapes`
using their file paths as keys. The export keeps the room names and ordering
from each LYT and the observer names from each VIS. kq regenerates those
files at the listed paths with original room spacing and empty visibility
edges. List any loose room models and walkmeshes separately when the test
needs to resolve them.

To generate a named visibility file, list its `.vis` in `bif_members`.
`bif_visibility_rooms` can name the observers independently of the LYT.
For example, `"bif_visibility_rooms": {"sample": ["room_a"]}` writes only
that observer, with no edges. A VIS can have observers without a
companion LYT. When no explicit list is supplied, a listed VIS uses the
distinct room names from `bif_room_layouts`. Door hooks, room transitions,
and retail area behavior require separate authoring.

For a module-local layout or visibility resource, list it in the archive's
`capsule_members` and supply its shape under `capsule_room_layouts` or
`capsule_visibility_rooms`. Each map keys by archive path and then member
filename. For example, `"capsule_room_layouts": {"modules/sample.mod":
{"sample.lyt": ["room_a", "****"]}}` generates two ordered room slots inside
that MOD. The separate VIS observer list can differ from the LYT rooms.

Pass `--camera-model-shapes`, or `camera_model_shapes` through MCP, to capture
clip names from standalone camera models directly in Override. A recognized
model has one camerahook dummy, no supermodel, and no MDX companion. The
layout records the path and clip names in `loose_camera_models`. Generation
writes a camera MDL with original one-second motion under those clip names.
It leaves geometry-bearing models to the paired model generator.

Use `install-layout --talk-table-shape`, or `talk_table_shape: true` in MCP,
to record the entry count of the source installation's `dialog.tlk`.
The export omits text, voice references, and other entry payloads.
Set `dialog_tlk` directly to pad a fixture to an authored count.
For example, `"dialog_tlk": {"entry_count": 100, "entries": [{"strref": 42, "text": "Original caption"}]}`
leaves entries 0 and 1 intact for the playable study and gives index 42
original text. Other padded entries are blank. The first appended entry
can then use index 100. Use only the entry count from a retail talk
table and supply original text for any string references that the
fixture's patch needs. Authored text uses non-NUL Latin-1.

To populate a generated RIM or ERF-family archive, add a
`capsule_members` object keyed by a path also present in `files`.
For example, `"capsule_members": {"modules/example.rim": ["room.are", "room.git"]}`
adds original ARE and GIT records at those resource names. The report
lists written and unsupported entries per archive. Only names come from
the inventory. Capsule ARE records include typed area settings, map
coordinates, and edition-specific fields. Capsule GIT records include
typed audio properties and empty instance lists. Patches can update
an audio index or append an instance to those lists. A capsule's
`module.ifo` lists its generated ARE members and points to that area
as the entry when there is exactly one. The entry remains unset for
capsules with zero or multiple areas. Patches that
modify a particular existing instance, table row, or script need
authored fixtures for those targets. Starter archives keep their original
contents.

Generated capsule models use the same original triangle as the BIF models
and keep each listed MDL or MDX in its own archive. This also covers layouts
that store the two halves in different RIMs. Generated LIP tracks hold a
neutral mouth shape for the duration of the fixture's silent WAV.

Names ending in `.ncs` resolve to valid bytecode containing a single return
instruction. Names ending in `.nss` resolve to a comment-only source
placeholder. Use these entries to exercise script lookup and replacement.
A mod that calls a retail script or compiles against its declarations
needs an authored implementation. The playable study scripts keep their
original behavior.

Use `capsule_area_rooms` to populate the ordered `Rooms` list of an
ARE. It is keyed by archive path and ARE filename, for example
`"capsule_area_rooms": {"modules/example.rim": {"room.are": ["room_b", "room_a"]}}`.
The ARE order is independent of the LYT order. Supply the order from
the ARE inventory if a patch addresses a room by index. The generator
preserves each room name and writes neutral ambient and audio defaults
with the native field types for each edition. Room-specific audio and
weather behavior need authored values.

Use `capsule_git_instances` to supply the original template resource names
at the indices a patch expects. For example,
`"capsule_git_instances": {"modules/example.rim": {"room.git": {"placeables": ["crate_a", "crate_a"]}}}`
adds two separate instance records. The supported lists are `creatures`,
`doors`, and `placeables`. Each list preserves order and repeated template
names, with neutral positions and no door destinations. A template
reference does not create its target blueprint. Include that resource in
the inventory if a patch needs to resolve it.

Use `capsule_dialogues` to add original dialogue content at resource names
that a patch targets. Key it by archive path and DLG filename. Each shape
lists `starts` as entry indices and `entries` and `replies` as ordered lists
of outgoing links. A link has an `index` in the opposite node list and an
optional `is_child` flag. For example, a conversation with one entry and
one terminal reply has `{"starts":[0],"entries":[[{"index":0}]],"replies":[[]]}`.
Use the same shape in `bif_dialogues` keyed by the DLG filename for resources
in `bif_members`. The original fixture lines and blank script references
let a patch target the same nodes and links. Retail dialogue logic, speech,
conditions, and actions need separate authoring.

When building the module inventory, use
`kq ls --install /path/to/retail --no-cache --source module-rim`. Group
the emitted member names by their root-relative archive paths. The
`--loaded` filter hides repeated resource names across modules and
would omit many physical archive members, including most `module.ifo`
records. Keep archive members scoped to their individual archives.

Use `--menu` with `--layout` to include the original title screen. When
the layout includes save/load or loading panels in a BIF or in Override,
kq writes the controls that reone binds while starting up and opening
a module. Other generated GUI placeholders carry the
`KQ_FIXTURE_PLACEHOLDER` tag so they remain addressable in the fixture
without supplying a working screen. For these fixtures, apply the
[placeholder panel patch](reone-fixture-panels.patch) after the project
menu patch. This lets reone treat marked screens as unavailable.
The patch is available under reone's GPL-3.0-or-later terms.

The Sky Study replay covers entering
the scene and crossing its scripted threshold. Saving, loading, and
stock campaign behavior need separate verification.

## Compile the original study script

The template supplies its own small `nwscript.nss` interface. It declares
`PrintString`, `GetGlobalBoolean`, and `SetGlobalBoolean` at their shared
Odyssey action indices. Reserved declarations occupy the unused indices.
Use the three declared study functions when authoring against this fixture.
If code calls a reserved slot, kq reports the name and stops before writing an
NCS. A script that uses other engine functions needs a matching interface.

Install `odynsscomp` from the pinned compiler source, extract the original
study source, then compile it against the generated root:

```sh
cargo install --git https://github.com/kolto-labs/odynsscomp \
  --rev d265fd68f0fbccbee241881ff9c8aa1841bf8d44 --locked odynsscomp-cli
kq cat --from sky-study-k1/modules/study.mod --raw study_cross.nss > study_cross.nss
kq --install sky-study-k1 compile study_cross.nss --output study_cross.ncs
```

The plain template supplies a loose header. If a names-only layout lists
`nwscript.nss` in a BIF, kq writes the same interface there for indexed
lookup and compilation.

## Build the runtime

Both editions were playtested on Linux using public reone commit `020b32fd9eee169c51fb9540a66ad2c1c96e44b7` and the supplied [edition detection patch](reone-original-root.patch). The patch lets reone recognize a generated root from its KEY and one edition-specific INI. Apply it in a disposable reone checkout. It is available under reone's GPL-3.0-or-later terms.

Set `KQ_SOURCE` to the absolute path of your kotor-mcp checkout. The build requires CMake, Ninja, a C++17 compiler, Boost (program_options, exception and json), SDL3, OpenGL, OpenAL and libmad development files.

```sh
git clone https://github.com/OpenKotOR/reone.git sky-study-reone
git -C sky-study-reone checkout --detach 020b32fd9eee169c51fb9540a66ad2c1c96e44b7
git -C sky-study-reone apply "$KQ_SOURCE/docs/reone-original-root.patch"
cmake -S sky-study-reone -B sky-study-reone/build -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DENABLE_MOVIE=OFF -DBUILD_TESTS=OFF \
  -DBUILD_LAUNCHER=OFF -DBUILD_TOOLKIT=OFF -DBUILD_DATAMINER=OFF \
  -DBUILD_GFF2JSON=OFF -DBUILD_UNERF=OFF
cmake --build sky-study-reone/build --target engine create_shaderpack
```

## Start from the title screen

Install kq from this checkout and add the original title screen when generating the root.

```sh
cargo install --path "$KQ_SOURCE/crates/kq-cli" --locked
kq init-game --game k1 --output "$PWD/sky-study-menu-k1" --menu
kq init-game --game k2 --output "$PWD/sky-study-menu-k2" --menu
```

Apply the [project menu patch](reone-project-menu.patch) to the reone checkout after the edition detection patch. The project menu patch is available under reone's GPL-3.0-or-later terms. Rebuild the engine and start it from the directory containing `shaderpack.erf`. Set `study_root` to the absolute path of either generated root.

```sh
git -C sky-study-reone apply "$KQ_SOURCE/docs/reone-project-menu.patch"
cmake --build sky-study-reone/build --target engine
(
  cd sky-study-reone/build/bin
  ./engine --game "$study_root" --start-module study \
    --width 800 --height 600 --pbr false --ssao false --ssr false --fxaa false
)
```

Select **Start** to play as the module's original character or **Exit** to quit from the title screen. The generated menu uses original artwork and synthesized hover and click sounds. Both Start and Exit were exercised in the patched Linux runtime for each edition.

## Enter the room

The direct-entry command runs the original `study` module. Keep the runtime working directory beside the generated `shaderpack.erf`. Set `study_root` to the absolute path of either generated game directory.

```sh
commands=$(mktemp)
printf 'warp study\n' > "$commands"
(
  cd sky-study-reone/build/bin
  ./engine --game "$study_root" --commands-file "$commands" \
    --width 800 --height 600 --pbr false --ssao false --ssr false --fxaa false \
    --logsev 0 --logch -1
)
rm -f "$commands"
```

Hold **W** until you pass the threshold, then cross it again with **S**. The runtime log shows a first crossing and a repeat crossing. These messages are emitted by the compiled original script included in the module. This launch route covers movement, collision and an in-session global state change. It enters the room directly and does not exercise the retail menus or save/reload.

[Public reone source](https://github.com/OpenKotOR/reone/tree/020b32fd9eee169c51fb9540a66ad2c1c96e44b7)

## Replay both editions on Linux

Build the patched runtime and place `shaderpack.erf` beside its `engine`
binary. The replay script needs Xvfb with software EGL, xdotool, Python 3,
libX11, and ffmpeg. Give it a fresh output directory. It copies the runtime
into the output and uses a virtual display.

```sh
bash "$KQ_SOURCE/scripts/verify-sky-study.sh" \
  "$(command -v kq)" "$PWD/sky-study-reone/build/bin/engine" \
  "$PWD/sky-study-replay"
```

For each edition, the script checks that two generated roots have identical
file hashes, clicks Start on the 800x600 title screen, enters `study`, crosses
the threshold in both directions, and requests a normal exit. It checks the
two script messages and compares the complete game file manifest before and
after play. The output includes the input hashes, engine log, and a validated
`gameplay.mp4` recording for each edition. The optional fourth and fifth
arguments are names-only layout JSON files for expanded roots.

## Play authored sound emitters

If you're testing an original sound emitter with several clips, apply the
[sound audibility patch](reone-sound-audibility.patch) before rebuilding reone.
The pinned runtime resets all emitters' audibility each frame. This can stop a
clip early even when the emitter stays in range. The patch keeps eligible
emitters audible across frames and uses the existing distance and priority
rules. It is available under reone's GPL-3.0-or-later terms.

```sh
git -C sky-study-reone apply "$KQ_SOURCE/docs/reone-sound-audibility.patch"
cmake --build sky-study-reone/build --target engine
```

Build the emitter with `kq sound-build` from a checkout that includes the
sound authoring tools. Use `kq sound-add` to place it in the module. Supply
its original audio files and the priority table row the blueprint references.
Both game editions played a repeated two-tone list after applying this patch.
[Sound authoring PR](https://github.com/kolto-labs/kotor-mcp/pull/82)

## Read vector returns from NWScript

If an authored script reads components from a vector returned by a native
routine such as `GetPosition`, apply the [vector return patch](reone-vector-return.patch)
to the reone checkout before rebuilding the engine.

```sh
git -C sky-study-reone apply "$KQ_SOURCE/docs/reone-vector-return.patch"
cmake --build sky-study-reone/build --target engine create_shaderpack
```

The documented reone revision puts vector return values on the stack in Z, Y,
X order, but its vector reader and the compiler use X, Y, Z order. A script
reading `GetPosition(object).x` can pick up Z. The patch changes the return
order. In both original editions, a script looked up two placeables with the
same tag and checked their X and Y positions after a mod moved the
second instance. Both checks passed in the patched runtime. This patch is available
under reone's GPL-3.0-or-later terms.

## Inspect and edit the study module

Use a fresh Sky Study root for this exercise. Set `study_root` to its absolute
path. Use either edition. Find the area instance list in `study.mod`, then
preview and save an original waypoint in that module.

```sh
kq -i "$study_root" module-check study
kq -i "$study_root" ls --module study --type git
waypoint='{"tag":"study_arrival","position":[1.25,-2.5,0],"bearing_degrees":90,"name":"Arrival","map_note":"Arrival point"}'
kq -i "$study_root" waypoint-add atrium.git "$waypoint" --to module:study --dry-run
kq -i "$study_root" waypoint-add atrium.git "$waypoint" --to module:study
kq -i "$study_root" get atrium.git 'WaypointList[0].Tag'
```

The final command returns `study_arrival`. The write report includes the path
to the backup of `study.mod`.

To follow the same steps from an MCP client, pass the absolute root as
`install` to each tool.

| Tool | Other arguments |
| --- | --- |
| `kq_module_check` | `module: "study"` |
| `kq_ls` | `module: ["study"]`, `type: ["git"]` |
| `kq_waypoint_add` | `target: "atrium.git"`, `waypoint: {…}` using the object above, `to: "module:study"`, `dry_run: true` |
| `kq_waypoint_add` | The same arguments with `dry_run: false` |
| `kq_get` | `target: "atrium.git"`, `path: "WaypointList[0].Tag"` |

To check the authored object in reone, use the direct-entry launch above with
both commands in the same commands file.

```text
warp study
selectobjectbytag study_arrival
```

Both editions loaded and resolved the waypoint by tag in reone. PyKotor also
read the resulting GIT resources and recovered the coordinates, bearing, and
map-note flags. See [waypoint placement](https://github.com/kolto-labs/kotor-mcp/pull/31).

## Change the module entry point

Use a disposable Sky Study root. Select `study.mod` explicitly because
multiple modules can contain a resource called `module.ifo`.

```sh
entry='{"area":"atrium","position":[0,0.5,0],"facing_degrees":90}'
kq -i "$study_root" module-entry module.ifo "$entry" --from study.mod --to module:study --dry-run
kq -i "$study_root" module-entry module.ifo "$entry" --from study.mod --to module:study
```

Pass the same values to `kq_module_entry` using `install`, `target`, `entry`,
`from`, and `to`. Omit any entry property you want to keep. When supplied,
`area` must already appear in the IFO's area list. Facing is in degrees from
+X toward +Y. Set `dry_run: true` to preview before writing.

## Build a layout and visibility pair

`kq layout-build @layout.json -o ./new-layout --dry-run` validates a JSON
layout description and reports encoded sizes. Remove `--dry-run` to create
`new-layout/atrium.lyt` and `new-layout/atrium.vis`. The destination must not
exist, even during preview. The parent directory must exist. JSON text and
`-` for stdin are also accepted instead of `@layout.json`.

```json
{
  "resref": "atrium",
  "rooms": [
    {"model": "floor", "position": [0, 0, 0]},
    {"model": "hall", "position": [8, 0, 0]}
  ],
  "tracks": [{"model": "track", "position": [0, 0, 1]}],
  "obstacles": [{"model": "pillar", "position": [2, 2, 0]}],
  "door_hooks": [{"room": "floor", "door": "exit", "reserved": 0,
    "position": [4, 0, 0], "orientation": [0, 0, 0, 1]}],
  "visibility": {"floor": ["hall"], "hall": []}
}
```

`rooms` is required; the other lists and visibility map default to empty.
An optional `file_dependency` writes the LYT preamble. The resref contains
1-16 ASCII letters, digits or underscores and determines both lowercase
output filenames. LYT placement and door-hook order is preserved. VIS edges
are directed, normalized to lowercase, deduplicated, and sorted. All VIS
observers, targets, and door-hook rooms must match a placed room, ignoring
ASCII case. Duplicate room names and case-colliding observers are rejected.
The operation creates neither models nor walkmeshes.

The MCP write tool `kq_layout_build` accepts `source` as this JSON object,
`output` as the destination directory, and optional `dry_run` and `no_backup`.
It works without a game installation; `no_backup` never permits replacement.

## Check room references

Run `kq layout-check new-layout/atrium.lyt new-layout/atrium.vis` after building the pair, or pass two existing files. The
read-only MCP tool `kq_layout_check` accepts the same paths as `lyt` and
`vis`. Both check each visibility observer, visibility target and door-hook
room against the LYT room placements, ignoring ASCII case. The JSON report
counts every missing reference and includes the first 100 diagnostics, with
identifiers limited to 128 characters for display.
Exit 0 means all references resolve. Exit 5 indicates missing references.
Exit 1 indicates an unreadable or malformed input.
