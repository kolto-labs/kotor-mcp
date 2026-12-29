# Odyssey SDK Layered Architecture

An Odyssey Development Kit (ODK) should not depend on the CLI or MCP server. Every user-facing surface (`kq` CLI, `kq mcp`, and a future desktop GUI SDK) should sit on top of one shared Rust core, while format codecs live underneath and copyleft companion tools stay out of process.

## Dependency Layers

```text
+-------------------------------------------------------------------+
| Peer surfaces (thin transport & UI adapters)                      |
|   kq-cli (CLI)    kq mcp (stdio / HTTP MCP)    Future GUI SDK     |
+-------------------------------------------------------------------+
                              |
                              v
+-------------------------------------------------------------------+
| Shared core (`odyssey-sdk` facade crate)                          |
|   odyssey-sdk       Public project, export, scene & module API    |
|   kq-index          Install discovery, precedence, index cache    |
|   kq-edit           Typed docs, builders, scene ops, safe writes  |
|   kq-ncs            NCS decompilation & disassembly glue          |
|   kq-reconstruct    NWScript corpus/include (not in odyssey-sdk)  |
|   kq-format         Format decoders, OBJ & glTF/GLB interchange   |
+-------------------------------------------------------------------+
                              |
                              v
+-------------------------------------------------------------------+
| Canonical format codecs (`kolto-labs/bioware-formats`, MIT)       |
|   aurora-formats    odyssey-formats    kotor-ncs    kotor-diff    |
+-------------------------------------------------------------------+

Out-of-process companions (invoked as external executables, never linked):
  - odynsscomp (AGPL-3.0)  -> `kq compile` / `kq_compile`
  - OdyPatcher (AGPL-3.0)  -> `kq mod install` / `kq_mod_install`
  - reone      (GPL-3.0)   -> host-provided runtime for Sky Study playtests
```

### Why this separation matters

1. **Single source of truth.** Install precedence, validation rules, atomic writes, backups, and dry-run diffs (`kq-delta-1`) live once in `kq-index` and `kq-edit`. CLI, MCP, and a future GUI app produce byte-identical resources from the same inputs.
2. **Clean licensing boundaries.** As recorded in [issue #122](https://github.com/kolto-labs/kotor-mcp/issues/122), the `kotor-mcp` workspace and `bioware-formats` are MIT, generated Sky Study template assets are CC0-1.0, `odynsscomp` and `OdyPatcher` stay separately installed AGPL-3.0 tools, and `reone` stays host-provided GPL-3.0.
3. **Headless-first automation.** Anything a visual SDK editor can do maps to deterministic, JSON-addressable operations that CI (`ModSync.rs` `fullrun.yml`) and AI agents (`kq mcp`) can execute identically without a display server.

## Cross-Engine Workflow Mapping

`kq` bridges idiomatic workflows from Unity, Godot, Unreal, Blender, and Roblox onto Odyssey-supported resources:

| Engine / Tool Concept | Odyssey Equivalent | `kq` CLI | MCP Tool |
| --- | --- | --- | --- |
| Prefab / PackedScene authoring | Blueprint templates (`UTC`, `UTD`, `UTE`, `UTI`, `UTM`, `UTP`, `UTS`, `UTT`, `UTW`) | `kq creature-build`, `kq door-build`, `kq placeable-build`, ... | `kq_creature_build`, `kq_door_build`, `kq_placeable_build`, ... |
| Scene graph / hierarchy | Placed area `GIT` entity lists (all 9 kinds) | `kq scene list`, `kq scene transform`, `kq scene remove`, `kq <kind>-add` | `kq_scene_list`, `kq_scene_transform`, `kq_scene_remove`, `kq_<kind>_add` |
| 3D geometry interchange | `MDL`/`MDX` & `WOK`/`DWK`/`PWK` to ASCII, Wavefront OBJ (export/import), or glTF 2.0 / GLB v2 | `kq cat --format mdl-ascii`, `kq cat --format obj`, `kq cat --format gltf`, `kq cat --format glb`, `kq model-build`, `kq walkmesh-build` | `kq_cat`, `kq_model_build`, `kq_walkmesh_build` |
| Material & texture pipeline | `TPC`, `TGA`, `DDS`, flipbooks, cubemaps, `TXI` | `kq texture-convert`, `kq flipbook-build`, `kq cubemap-build`, `kq txi-set` | `kq_texture_convert`, `kq_flipbook_build`, `kq_cubemap_build`, `kq_txi_set` |
| Audio assets | `WAV`, `MP3`, `BMU`, area audio & sound emitters | `kq sound-convert`, `kq area-audio-set`, `kq sound-build` | `kq_sound_convert`, `kq_area_audio_set`, `kq_sound_build` |
| Dialogue & narrative graph | `DLG` trees, Twine JSON round trips, `JRL` journals, `LIP` | `kq dialogue build`, `kq dialogue twine-*`, `kq journal show/set-end` | `kq_dialogue_build`, `kq_dialogue_twine_*`, `kq_journal_*` |
| Level layout & room kits | `LYT`, `VIS`, `PTH`, `IFO`/`ARE`/`GIT` module scaffolding, Holocron room kits | `kq module-build`, `kq layout-build`, `kq layout-check`, `kq path-build`, `kq kit-export --allow-missing-models`, `kq kit-build --rotate` | `kq_module_build`, `kq_layout_build`, `kq_layout_check`, `kq_path_build`, `kq_kit_export`, `kq_kit_build` |
| Cooking / packaging | `KEY`/`BIF`, `ERF`/`MOD`/`RIM`/`SAV`, `tslpatchdata` | `kq key-pack`, `kq pack`, `kq unpack`, `kq generate-patch` | `kq_key_pack`, `kq_pack`, `kq_unpack`, `kq_generate_patch` |
| Clean-room template project | Original playable K1/K2 Sky Study root | `kq init-game`, `kq install-layout` | `kq_init_game`, `kq_install_layout` |
| Script compile & mod install | External `odynsscomp` & `OdyPatcher` | `kq compile`, `kq mod install` | `kq_compile`, `kq_mod_install` |

## Public `odyssey-sdk` Facade Crate

`crates/odyssey-sdk` now provides the thin, strictly inward public core facade over `kq-index`, `kq-format`, `kq-ncs`, `kq-edit`, `odyssey-formats`, and `aurora-formats`:

1. `OdysseyProject` exposes cohesive in-process APIs for project opening (`open`), clean-room initialization (`init_clean_room`), resource resolution and reading (`resolve`, `read_resource`), model/walkmesh export (`export_model_obj`, `export_model_gltf`, `export_model_glb`, `export_walkmesh_obj`, `export_walkmesh_gltf`, `export_walkmesh_glb`), scene editing (`list_scene`, `transform_entity`, `remove_entity`), and module scaffolding (`build_module`).
2. `odyssey-sdk` has zero dependency on `kq-cli` or MCP. CLI (`kq-cli`), `kq mcp`, and future GUI SDK apps remain peer consumers of the shared core and never shell out to `kq` for in-process data operations.
3. Preserve external process adapters strictly for out-of-process tools (`odynsscomp`, `OdyPatcher`, `reone`) with explicit executable configuration (`KQ_ODYNSSCOMP`, `KQ_ODYPATCHER`).
4. Keep every mutating SDK API preview-capable (`dry_run`) and non-destructive by default (atomic replace, Override-first targeting, automatic backups).

See [References for Odyssey authoring and validation](odyssey-sdk-references.md) for verification tools and [Play the Sky Study template with reone](sky-study-runtime.md) for clean-room runtime proof.
