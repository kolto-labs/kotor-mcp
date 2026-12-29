# References for Odyssey authoring and validation

The [PyKotor and Holocron parity tracker](https://github.com/kolto-labs/kotor-mcp/issues/14)
records which native workflows kq has implemented. For the layered crate
design shared by the CLI, MCP server, and future GUI SDK, see
[Odyssey SDK layered architecture](odyssey-sdk-architecture.md). Use the references below
to choose how to check the next change.

## Odyssey tools

| Project | What to check with it |
| --- | --- |
| [xoreos-tools](https://github.com/xoreos/xoreos-tools) | Independently list generated KEY, ERF/MOD, and RIM archives, then decode GFF, TLK, or SSF records. It also publishes texture conversion and NWScript disassembly tools. |
| [xoreos](https://github.com/xoreos/xoreos) | Consult its Aurora/Odyssey resource loading and format implementations when diagnosing an interoperability difference. |
| [reone](https://github.com/OpenKotOR/reone) | Run the original [Sky Study scene](sky-study-runtime.md) in both editions to exercise loading, rendering, collision, movement, and script execution together. |
| [PyKotor](https://github.com/OpenKotOR/PyKotor) and [Holocron Toolset](https://github.com/OpenKotOR/PyKotor/wiki/Holocron-Toolset-Getting-Started) | Check resource edits with an independent reader. Use Module Designer and Indoor Map Builder to verify that room kits can be used in the visual workflow. |
| [MDLOps](https://github.com/ndixUR/mdlops) | Independently compile or decompile Odyssey model and walkmesh ASCII. Compare native fields and geometry when checking an interchange change. |
| [KotorBlender](https://github.com/ndixUR/kotorblender) | Import and export the Odyssey MDL/MDX pair when verifying the handoff between editable Blender geometry and the native asset. |

xoreos-tools 0.0.6 listed the generated KEY and all 13 entries in
`modules/study.mod` for both editions. Its GFF reader decoded the entry area
and the threshold script reference. The same reader decoded the K2 save/load
panel's list control and item template from the
[expanded fixture](https://github.com/kolto-labs/kotor-mcp/pull/91).

[K12](https://github.com/shinyquagsire23/K12) reconstructs the Android
ports of KotOR I and II and also documents desktop builds that use the
original installed game data. Use its
[build guide](https://github.com/shinyquagsire23/K12/blob/main/BUILDING.md)
to choose a game, platform, and asset source. The
[kotor-sourceport fork](https://github.com/kotor-vendor/kotor-sourceport)
shares that lineage. It is useful when a format difference needs a second
runtime check alongside reone. The Linux K1 model viewer loaded Sky Study's
authored atrium and model pairs with the installed game assets available.
Its vertex positions and ordered triangle indices matched MDLOps. This
covers model loading and rendering. The standalone Sky Study root needs
a separate gameplay check in the full K12 runtime.

[kotor-recomp](https://github.com/sp00nznet/kotor-recomp) starts from the
shipping K1 executable. Its input requirement puts it outside qualification
for original K1 and K2 roots.

## Workflows that carry over from other editors

| Reference | Corresponding Odyssey workflow |
| --- | --- |
| [Unity prefabs](https://docs.unity.com/en-us/engine/6000.0/manual/working-with-gameobjects/prefabs) and [Godot PackedScene](https://docs.godotengine.org/en/stable/classes/class_packedscene.html) | Author an object blueprint once and place instances by reference. Check the blueprint and the instance in the GIT independently. |
| [Unreal cooking and packaging](https://dev.epicgames.com/documentation/unreal-engine/build-operations-cooking-packaging-deploying-and-running-projects-in-unreal-engine) | Compile editable input to the edition-specific asset, package it in the intended archive, and verify that the installer and engine resolve that copy. |
| [Roblox Studio with Rojo](https://create.roblox.com/docs/projects/rojo) and [Godot command-line builds](https://docs.godotengine.org/en/stable/tutorials/editor/command_line_tutorial.html) | Keep authoring inputs on disk so the editor, CLI, and CI can build from the same project. Compare CLI and MCP output using the same inputs and edition. |

## Choose the check that matches the edit

Start with the [KQ project and scene workflow](../README.md#project-and-scene-workflow).
The [Sky Study walkthrough](sky-study-runtime.md#inspect-and-edit-the-study-module)
shows the same inspect, preview, apply, and readback sequence in CLI and MCP.
If you already use PyKotor, see [Moving from PyKotor CLI](../README.md#moving-from-pykotor-cli)
for the corresponding commands.

| Change | What to verify |
| --- | --- |
| Place a blueprint or change a module entry point | Check the saved GIT or IFO with an independent GFF reader. Compare the CLI and MCP archive members, then enter the module in the runtime to check the placement. [K1 and K2 entry-point checks](https://github.com/kolto-labs/kotor-mcp/pull/49) |
| Edit model geometry, collision, or lights | Keep the original MDL/MDX pair. Use KQ's `mdl-ascii` for its checked exact-rebuild path and `mdl-ascii-pykotor` when sending a supported model to PyKotor. Compare model and collision data with MDLOps. For lights, check the light radius and flare radius separately. PyKotor's ASCII writer can omit dynamic-light fields. [K1 and K2 light-radius checks](https://github.com/kolto-labs/kotor-mcp/pull/144) |
| Convert a texture | Check dimensions, orientation, alpha, and the intended mip level with an independent decoder. Select `dds` for standard DDS interchange or `bioware-dds` for the native compact variant. [K1, K2, and NWN EE texture checks](https://github.com/kolto-labs/kotor-mcp/pull/44) |
| Edit saved state or a module journal | Read the changed values and native types with PyKotor. Compare the backup and untouched archive members with the original. [Save and inventory checks](https://github.com/kolto-labs/kotor-mcp/pull/137) · [Journal checks](https://github.com/kolto-labs/kotor-mcp/pull/138) |
| Ship an installer patch | Apply it to a clean copy and compare the resulting resource data with the edited source. For multi-module patches, include two modules that reuse a ResRef and check each destination independently. [Multi-module patch checks](https://github.com/kolto-labs/kotor-mcp/pull/53) |

The model writer's accepted ASCII subset is listed under
[model authoring](../README.md#build-a-static-odyssey-model). For a static
particle emitter, verify the depth texture name and its flag separately.
Keep the KQ export when the emitter uses unknown flag bits or a nonzero
reserved byte.

File paths and archive members call for separate checks. A file tree can
match expected retail paths while an empty archive is still missing the
member a patcher needs. Use a names-and-types inventory to identify the
candidate targets. Then verify the authored field types, table rows, and
resource references that the guide actually reads or patches. Use the
retail lane for steps that require the original executable or asset bytes.
