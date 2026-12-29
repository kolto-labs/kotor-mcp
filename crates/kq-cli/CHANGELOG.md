# Changelog

## Unreleased

### Changed

* `kq graph` is the live inventory (used / unused / overshadowed). `kq unused`, `kq leftovers`, and `kq export` are gone. `--format` is `lists` | `tree` | `summary`.
* `kq graph` leftover list is one unused ResRef per type: packing copies of a reached script are not unused. NCS mentions come from decompiled NSS (and includes), not opcode names.
* `kq cat` of `.ncs` prints decompiled NSS unless `--disasm` / JSON.
* `kq ls --loaded` and `kq grep --loaded` keep only the copy the game loads. `kq which` marks that copy with `*` and the rest `(overshadowed)`.

### Bug Fixes

* accept `--json` and `--text` before or after every subcommand
* accept `find` as an idiomatic alias for resource discovery with `ls`
* decode padded and unpadded NUL-separated V2.b column headers
* accept `cat --module ROOT` and resolve the module's highest-precedence copy
* accept `cat --module ROOT --tag TAG --type EXT` for typed placed GIT objects
* accept standalone resource/archive paths in `cat --from` without installation discovery

## [0.6.0](https://github.com/kolto-labs/kotor-mcp/compare/v0.5.0...v0.6.0) (2026-12-29)


### Features

* **3d:** add glTF/GLB export and Wavefront OBJ import ([#306](https://github.com/kolto-labs/kotor-mcp/issues/306)) ([0852e35](https://github.com/kolto-labs/kotor-mcp/commit/0852e35c897ce24c3ac8c0360cd3abd770d232f0))
* **3d:** add glTF/GLB import for models, walkmeshes, and odyssey-sdk ([#313](https://github.com/kolto-labs/kotor-mcp/issues/313)) ([c930557](https://github.com/kolto-labs/kotor-mcp/commit/c930557e12759306d5a08d6f6ec9f68f5c99d4f1))
* **edit:** add area-build and broader blueprint fields with round-trip extractors ([#311](https://github.com/kolto-labs/kotor-mcp/issues/311)) ([9752ad2](https://github.com/kolto-labs/kotor-mcp/commit/9752ad2287b1e2edbdc4ab4acecd179fef759888))
* **kit:** add door-hook snapping and missing-asset diagnostics ([#312](https://github.com/kolto-labs/kotor-mcp/issues/312)) ([02a7919](https://github.com/kolto-labs/kotor-mcp/commit/02a791999951cb2eb31091a7cb697b661f3a384b))
* **kit:** add kit-build Z rotation and kit-export missing-model diagnostics ([#309](https://github.com/kolto-labs/kotor-mcp/issues/309)) ([e9b94e0](https://github.com/kolto-labs/kotor-mcp/commit/e9b94e0949f511cd1696a862bde4da71767d510e))
* **module:** add kq module-build and kq_module_build scaffolding ([#307](https://github.com/kolto-labs/kotor-mcp/issues/307)) ([26def22](https://github.com/kolto-labs/kotor-mcp/commit/26def2262a5d4c8fed5ccc0741d94ce71bfc284a))
* **obj:** export Odyssey models and walkmeshes to Wavefront OBJ ([#303](https://github.com/kolto-labs/kotor-mcp/issues/303)) ([0b96b1d](https://github.com/kolto-labs/kotor-mcp/commit/0b96b1d4fa886c8f5cdae9582ded77bbd7d358e6))
* preserve ERF build stamps in ordered typed JSON ([#298](https://github.com/kolto-labs/kotor-mcp/issues/298)) ([6bfbb25](https://github.com/kolto-labs/kotor-mcp/commit/6bfbb25e9721174c9ef86a222197cf076db25c16))
* **scene:** list, transform, and remove placed GIT entities ([#301](https://github.com/kolto-labs/kotor-mcp/issues/301)) ([7819176](https://github.com/kolto-labs/kotor-mcp/commit/781917683d6422179e90b24817c3a4457360a7a9))


### Bug Fixes

* validate Windows archive extraction names ([#297](https://github.com/kolto-labs/kotor-mcp/issues/297)) ([7e635d2](https://github.com/kolto-labs/kotor-mcp/commit/7e635d2f52f18dd872a4a3e32c562f434c093751))

## [0.5.0](https://github.com/kolto-labs/kotor-mcp/compare/v0.4.0...v0.5.0) (2026-12-29)


### Features

* add kq MCP server and restructure AI plugin, skills, and agent docs ([#9](https://github.com/kolto-labs/kotor-mcp/issues/9)) ([83848dd](https://github.com/kolto-labs/kotor-mcp/commit/83848dd43a260a0856140b3800bffdce72935b2a))
* author Odyssey LIP tracks through typed import and export ([#21](https://github.com/kolto-labs/kotor-mcp/issues/21)) ([43432d6](https://github.com/kolto-labs/kotor-mcp/commit/43432d69c34aa88120cc471f093d771e8c8d6fab))
* build Odyssey path graphs from CLI and MCP ([#25](https://github.com/kolto-labs/kotor-mcp/issues/25)) ([d0f4ab3](https://github.com/kolto-labs/kotor-mcp/commit/d0f4ab325e07da9b703a01853f305cc25ef554e8))
* check room layouts directly from indexed modules ([#48](https://github.com/kolto-labs/kotor-mcp/issues/48)) ([8275d37](https://github.com/kolto-labs/kotor-mcp/commit/8275d37af4e89069719d32fbfd4c80ae104f723d))
* **cli:** embed KQ license and dependency inventory ([05cfe02](https://github.com/kolto-labs/kotor-mcp/commit/05cfe0231971176dec37094fbce2a0702d8dcd04))
* convert WAVE, MP3 and BMU audio through CLI and MCP ([#27](https://github.com/kolto-labs/kotor-mcp/issues/27)) ([eb37be4](https://github.com/kolto-labs/kotor-mcp/commit/eb37be45d3427fe203cc8b318c648467761bd31b))
* generate original playable K1 and K2 template roots ([39d420d](https://github.com/kolto-labs/kotor-mcp/commit/39d420dda0864d3a8ede638bfa0b118175574dff))
* generate TSLPatcher packages from installation edits ([e24dfda](https://github.com/kolto-labs/kotor-mcp/commit/e24dfda74a4b328ddf23c64c5c256da21ff8021d))
* inspect, redirect, and export Odyssey dialogue ([#34](https://github.com/kolto-labs/kotor-mcp/issues/34)) ([462aefe](https://github.com/kolto-labs/kotor-mcp/commit/462aefeca748246339ae7715f040e89094560497))
* integrate standalone NWScript compiler and mod installer ([800fde1](https://github.com/kolto-labs/kotor-mcp/commit/800fde1a42bb7d8eebcac17f0fdd76dc86252ed8))
* **ltr:** read indexed inputs for probability edits ([#273](https://github.com/kolto-labs/kotor-mcp/issues/273)) ([f75df82](https://github.com/kolto-labs/kotor-mcp/commit/f75df82a9ceec49e5f541b1c07b31da4b83ded9d))
* **ltr:** round-trip native and typed LTR resources ([4766c0d](https://github.com/kolto-labs/kotor-mcp/commit/4766c0db3d28951c290aea64c340d91371b71131))
* **ltr:** write edits to explicit install destinations ([97480bd](https://github.com/kolto-labs/kotor-mcp/commit/97480bd505aae5768e8e7dcb9e7c9e7f0c4f0c60))
* **mcp,site:** add Streamable HTTP/tunnel bridge, fix .mcpb and connector launchpad ([e6a5a83](https://github.com/kolto-labs/kotor-mcp/commit/e6a5a83b64b9d30af65e3be8d89b5f994a1c2aac))
* **model:** edit Odyssey controllers in the original MDL layout ([2950d42](https://github.com/kolto-labs/kotor-mcp/commit/2950d426ec83907a6db40bcc9b5a95f37bc9e8ac))
* **model:** export exact ASCII for linked Odyssey models ([#171](https://github.com/kolto-labs/kotor-mcp/issues/171)) ([1e3c05a](https://github.com/kolto-labs/kotor-mcp/commit/1e3c05a7a73378133460fe446f230c94f03b5e67))
* **model:** preserve explicit Odyssey bounds from decoded JSON ([6558876](https://github.com/kolto-labs/kotor-mcp/commit/6558876005855bbb83d4678ef40a190d54f06852))
* **model:** preserve Odyssey model classifications in ASCII ([#168](https://github.com/kolto-labs/kotor-mcp/issues/168)) ([63bd433](https://github.com/kolto-labs/kotor-mcp/commit/63bd433961784ef73217a48ca953e2d713d87ba8))
* **model:** preserve original Odyssey node numbering in rebuilds ([86d1073](https://github.com/kolto-labs/kotor-mcp/commit/86d10738e29f8b443f4091a1b5c3167edbf3df21))
* **model:** preserve source MDX layout in Odyssey model builds ([e867e60](https://github.com/kolto-labs/kotor-mcp/commit/e867e6087e2d323a3072bc0e3c98e427f61c8f6e))
* **model:** restore native controller metadata from an original MDL ([746db26](https://github.com/kolto-labs/kotor-mcp/commit/746db2651b338523c812c67993e8b63ec2069bb3))
* **module:** check dialogue cameras in placement areas ([f77a013](https://github.com/kolto-labs/kotor-mcp/commit/f77a0134cdd6b3fa04d9437c338bfa4bc03601de))
* **nwscript:** reconstruct shared includes and verify bytecode across script corpora ([#121](https://github.com/kolto-labs/kotor-mcp/issues/121)) ([a922a5a](https://github.com/kolto-labs/kotor-mcp/commit/a922a5a4bd7de0cbeb313fc563d557990ba1a308))
* **odyssey:** apply Twine passage edits to the original dialogue ([#38](https://github.com/kolto-labs/kotor-mcp/issues/38)) ([37aaf17](https://github.com/kolto-labs/kotor-mcp/commit/37aaf175b1d3a9c67bb5c51e1bc9abe80f25e9ed))
* **odyssey:** audit compiled dialogue scripts ([#159](https://github.com/kolto-labs/kotor-mcp/issues/159)) ([34c2988](https://github.com/kolto-labs/kotor-mcp/commit/34c29882e2685861aac9a65c917e53957774650d))
* **odyssey:** audit compiled module event scripts ([#157](https://github.com/kolto-labs/kotor-mcp/issues/157)) ([0006007](https://github.com/kolto-labs/kotor-mcp/commit/00060070e031a4f4ca3dac8d01ccc22ff4eb47aa))
* **odyssey:** audit dialogue camera references ([#150](https://github.com/kolto-labs/kotor-mcp/issues/150)) ([9611ceb](https://github.com/kolto-labs/kotor-mcp/commit/9611cebef85ba416ed4df8a2533e136b68f9388e))
* **odyssey:** audit layout model dependencies ([#196](https://github.com/kolto-labs/kotor-mcp/issues/196)) ([cf66939](https://github.com/kolto-labs/kotor-mcp/commit/cf66939acf6fbf8328dc73cb0033956b22e6f00c))
* **odyssey:** audit linked module destinations ([#71](https://github.com/kolto-labs/kotor-mcp/issues/71)) ([553a303](https://github.com/kolto-labs/kotor-mcp/commit/553a303098806ee9f8d036a1689fc4518abe5a60))
* **odyssey:** audit placed blueprint references ([#155](https://github.com/kolto-labs/kotor-mcp/issues/155)) ([ebe1e9e](https://github.com/kolto-labs/kotor-mcp/commit/ebe1e9e3cc7a29ba797fe9256550b816ecc35b52))
* **odyssey:** audit placed sound emitter references ([#193](https://github.com/kolto-labs/kotor-mcp/issues/193)) ([0dcf802](https://github.com/kolto-labs/kotor-mcp/commit/0dcf80261d9d538cf0c2cd1c66eaf09abc06302b))
* **odyssey:** audit placed-object conversations ([#161](https://github.com/kolto-labs/kotor-mcp/issues/161)) ([3a4fce6](https://github.com/kolto-labs/kotor-mcp/commit/3a4fce61b0174ec316d5811e51c7b14d4153fc9d))
* **odyssey:** author and round-trip animated PC tile models ([#125](https://github.com/kolto-labs/kotor-mcp/issues/125)) ([be53bce](https://github.com/kolto-labs/kotor-mcp/commit/be53bcea34ad9053c219140dc4814421f71e88f8))
* **odyssey:** author area audio properties ([#183](https://github.com/kolto-labs/kotor-mcp/issues/183)) ([e6bfce3](https://github.com/kolto-labs/kotor-mcp/commit/e6bfce3cf051690cfb467c0cc5b7c3015ce25dae))
* **odyssey:** author area lighting and fog ([#181](https://github.com/kolto-labs/kotor-mcp/issues/181)) ([6f76495](https://github.com/kolto-labs/kotor-mcp/commit/6f764955423196c1fbf3a314a9330428b765fed0))
* **odyssey:** author area walkmeshes in the CLI and MCP ([#20](https://github.com/kolto-labs/kotor-mcp/issues/20)) ([2d4be18](https://github.com/kolto-labs/kotor-mcp/commit/2d4be184182932164c25c5ae0683dc06ac72cee9))
* **odyssey:** author item blueprints and placeable inventories ([#75](https://github.com/kolto-labs/kotor-mcp/issues/75)) ([1939200](https://github.com/kolto-labs/kotor-mcp/commit/1939200e02273550ddc70bf36ef08339baeb8f33))
* **odyssey:** author static MDL and MDX models through CLI and MCP ([#29](https://github.com/kolto-labs/kotor-mcp/issues/29)) ([6181794](https://github.com/kolto-labs/kotor-mcp/commit/6181794c8916d094ae0375b9af7db7be383179ff))
* **odyssey:** author waypoint-linked trigger transitions ([#70](https://github.com/kolto-labs/kotor-mcp/issues/70)) ([d47488a](https://github.com/kolto-labs/kotor-mcp/commit/d47488afe42f563221ddaf6275f18282d0f093d4))
* **odyssey:** build and place native encounters ([#81](https://github.com/kolto-labs/kotor-mcp/issues/81)) ([26cdc1f](https://github.com/kolto-labs/kotor-mcp/commit/26cdc1f9b254bed615ec7292b638651fd45ca7b8))
* **odyssey:** build and place native merchant stores ([#76](https://github.com/kolto-labs/kotor-mcp/issues/76)) ([fa0b538](https://github.com/kolto-labs/kotor-mcp/commit/fa0b538e2bfba3d5f2ff60ff71f05360aae08e88))
* **odyssey:** build and place native NPC creatures ([#78](https://github.com/kolto-labs/kotor-mcp/issues/78)) ([a439532](https://github.com/kolto-labs/kotor-mcp/commit/a43953275fac441c64e49a7feaf8947906eaf8d5))
* **odyssey:** build and place native sound emitters ([#82](https://github.com/kolto-labs/kotor-mcp/issues/82)) ([3b98f8e](https://github.com/kolto-labs/kotor-mcp/commit/3b98f8e76a1e39a0305c80c12960d3ddf950cbb4))
* **odyssey:** build and reuse native waypoint templates ([#83](https://github.com/kolto-labs/kotor-mcp/issues/83)) ([b196979](https://github.com/kolto-labs/kotor-mcp/commit/b196979109087743a3df4163a09124600f4001b2))
* **odyssey:** build door and placeable walkmeshes in kq ([#79](https://github.com/kolto-labs/kotor-mcp/issues/79)) ([a943dd0](https://github.com/kolto-labs/kotor-mcp/commit/a943dd0f1a385c7d3090a7a73ebe61223b781c0b))
* **odyssey:** build generic door blueprints ([#73](https://github.com/kolto-labs/kotor-mcp/issues/73)) ([3d49c9b](https://github.com/kolto-labs/kotor-mcp/commit/3d49c9bea1a580a804047ae1442aa3b986cb8115))
* **odyssey:** build native dialogue from Twine JSON ([#88](https://github.com/kolto-labs/kotor-mcp/issues/88)) ([20c38fc](https://github.com/kolto-labs/kotor-mcp/commit/20c38fc40cd10228180d966b2c1fd07eac48cee7))
* **odyssey:** build native dialogue graphs from blueprints ([#77](https://github.com/kolto-labs/kotor-mcp/issues/77)) ([e13bf35](https://github.com/kolto-labs/kotor-mcp/commit/e13bf3535df96984155f52f0aa9ea1a4c0927937))
* **odyssey:** build native layout and visibility resources ([#36](https://github.com/kolto-labs/kotor-mcp/issues/36)) ([ef6be5b](https://github.com/kolto-labs/kotor-mcp/commit/ef6be5b9980f39e106b550aa3625b89b96741133))
* **odyssey:** build native placeable blueprints through CLI and MCP ([#62](https://github.com/kolto-labs/kotor-mcp/issues/62)) ([0ced632](https://github.com/kolto-labs/kotor-mcp/commit/0ced63285cfea1a1f03b167dcdb8b4f50e2469b5))
* **odyssey:** build native trigger blueprints ([#67](https://github.com/kolto-labs/kotor-mcp/issues/67)) ([c6e1192](https://github.com/kolto-labs/kotor-mcp/commit/c6e11927ebae576e9cf01117aad547fd9aef53c0))
* **odyssey:** build standalone KEY and BIF archives ([39ca99f](https://github.com/kolto-labs/kotor-mcp/commit/39ca99f40c3d494eee4f6af4c4300dc005f71e10))
* **odyssey:** calibrate native area maps ([#86](https://github.com/kolto-labs/kotor-mcp/issues/86)) ([7435a0b](https://github.com/kolto-labs/kotor-mcp/commit/7435a0b78498590ae8ea1cc52296c23fa0d8cf76))
* **odyssey:** check module audio references ([#188](https://github.com/kolto-labs/kotor-mcp/issues/188)) ([67e08ab](https://github.com/kolto-labs/kotor-mcp/commit/67e08ab5133859b6658d2a151d4a312344a65fd2))
* **odyssey:** check module entry resources through CLI and MCP ([#52](https://github.com/kolto-labs/kotor-mcp/issues/52)) ([428830c](https://github.com/kolto-labs/kotor-mcp/commit/428830c7b39923e06b5cc0dafae1901b201134cf))
* **odyssey:** check room walkmesh links from indexed layouts ([#58](https://github.com/kolto-labs/kotor-mcp/issues/58)) ([41c53e1](https://github.com/kolto-labs/kotor-mcp/commit/41c53e13e0e2ba12351b14c122012c25874095b8))
* **odyssey:** compare resource payloads in module archives ([#69](https://github.com/kolto-labs/kotor-mcp/issues/69)) ([1716f05](https://github.com/kolto-labs/kotor-mcp/commit/1716f0579bd86c2634944cc5a3b36f13ab5d585b))
* **odyssey:** compare resources across KotOR installations ([#72](https://github.com/kolto-labs/kotor-mcp/issues/72)) ([74e99f7](https://github.com/kolto-labs/kotor-mcp/commit/74e99f787afccebe0386bc0a0a99beb1e548127e))
* **odyssey:** convert compressed TPC and DDS textures ([#44](https://github.com/kolto-labs/kotor-mcp/issues/44)) ([1395ef6](https://github.com/kolto-labs/kotor-mcp/commit/1395ef67897ea04a46472e186940212c405ccd98))
* **odyssey:** convert TGA and TPC textures ([#28](https://github.com/kolto-labs/kotor-mcp/issues/28)) ([9b19f15](https://github.com/kolto-labs/kotor-mcp/commit/9b19f15ad4b465547a67fe3931fbf7c0adf8e3e3))
* **odyssey:** discover loose changes for patch generation ([#41](https://github.com/kolto-labs/kotor-mcp/issues/41)) ([e3902c2](https://github.com/kolto-labs/kotor-mcp/commit/e3902c21ea234b71de6853a87fddcbbd4c6def78))
* **odyssey:** edit existing PC model headers through CLI and MCP ([#133](https://github.com/kolto-labs/kotor-mcp/issues/133)) ([506c157](https://github.com/kolto-labs/kotor-mcp/commit/506c1577627b5cdfc438f271d82c29a234020846))
* **odyssey:** edit KotOR LTR probabilities through CLI and MCP ([#45](https://github.com/kolto-labs/kotor-mcp/issues/45)) ([f9263db](https://github.com/kolto-labs/kotor-mcp/commit/f9263dbc35de0bfa79a8b84e8a877cc2fd20a6ad))
* **odyssey:** edit LYT positions through CLI and MCP ([#169](https://github.com/kolto-labs/kotor-mcp/issues/169)) ([487a969](https://github.com/kolto-labs/kotor-mcp/commit/487a969add68e27b83a63a58200473e707b96551))
* **odyssey:** edit native module entry points through CLI and MCP ([3d4ef54](https://github.com/kolto-labs/kotor-mcp/commit/3d4ef54057364760d4ee2966bcfb4d2ecf7a0c79))
* **odyssey:** edit saved globals party state and inventory ([#137](https://github.com/kolto-labs/kotor-mcp/issues/137)) ([23eff00](https://github.com/kolto-labs/kotor-mcp/commit/23eff00702e2857291e3f68cc2f2457b62105df2))
* **odyssey:** edit TXI metadata through CLI and MCP ([#50](https://github.com/kolto-labs/kotor-mcp/issues/50)) ([96bd1e3](https://github.com/kolto-labs/kotor-mcp/commit/96bd1e3b3fe0b0c53c64a2778e5710fd4986f7dc))
* **odyssey:** export and rebuild connected room kits ([#60](https://github.com/kolto-labs/kotor-mcp/issues/60)) ([6aa4599](https://github.com/kolto-labs/kotor-mcp/commit/6aa4599c100615e85d3e178b881860ae15f0a611))
* **odyssey:** export editable walkmesh builder source ([#99](https://github.com/kolto-labs/kotor-mcp/issues/99)) ([266166d](https://github.com/kolto-labs/kotor-mcp/commit/266166d615b3dd494470ada5d9845e4a8c8a4223))
* **odyssey:** export standalone room kits through CLI and MCP ([#57](https://github.com/kolto-labs/kotor-mcp/issues/57)) ([a4196c1](https://github.com/kolto-labs/kotor-mcp/commit/a4196c16054307c7c0af7e1f2198867f810cdd79))
* **odyssey:** export static tile models as recompilable ASCII ([#94](https://github.com/kolto-labs/kotor-mcp/issues/94)) ([ed8372e](https://github.com/kolto-labs/kotor-mcp/commit/ed8372e74c1acd849988c63ea05c6f6c19ba5ba5))
* **odyssey:** expose retail layout compatibility in preflight ([#166](https://github.com/kolto-labs/kotor-mcp/issues/166)) ([65304d9](https://github.com/kolto-labs/kotor-mcp/commit/65304d9faada3b2c59a05a212dc2d2ff2ab47311))
* **odyssey:** generate a playable Sky Study title screen ([a1e521d](https://github.com/kolto-labs/kotor-mcp/commit/a1e521d91fd3dc3d7ecfbfe791b8c158b66853c9))
* **odyssey:** generate patches for multiple module archives ([#53](https://github.com/kolto-labs/kotor-mcp/issues/53)) ([ac21512](https://github.com/kolto-labs/kotor-mcp/commit/ac21512c8b4a3357283b1fea4e6ce058e0abd0df))
* **odyssey:** generate TSLPatcher edits for a module archive ([#46](https://github.com/kolto-labs/kotor-mcp/issues/46)) ([43448e8](https://github.com/kolto-labs/kotor-mcp/commit/43448e8bf8900631442d83181de39eb491532784))
* **odyssey:** import and export static tile dummy groups ([#154](https://github.com/kolto-labs/kotor-mcp/issues/154)) ([fdaae9d](https://github.com/kolto-labs/kotor-mcp/commit/fdaae9da3b0136c23c6207759ade5de0d8e00659))
* **odyssey:** import compiled NWScript without re-encoding it ([#68](https://github.com/kolto-labs/kotor-mcp/issues/68)) ([127edae](https://github.com/kolto-labs/kotor-mcp/commit/127edaec7de23b93b7d15a742341e23b9c71cecf))
* **odyssey:** include room layout checks in module preflight ([#163](https://github.com/kolto-labs/kotor-mcp/issues/163)) ([c38e2db](https://github.com/kolto-labs/kotor-mcp/commit/c38e2dbf8c09b4cd62b6463a24aaa9ecb7a0319d))
* **odyssey:** inspect and edit saved faction reputations ([#87](https://github.com/kolto-labs/kotor-mcp/issues/87)) ([a70a4a9](https://github.com/kolto-labs/kotor-mcp/commit/a70a4a9e7a6e9df37a1f24476108c18304152e59))
* **odyssey:** package new resources inside module archives ([#84](https://github.com/kolto-labs/kotor-mcp/issues/84)) ([c2d6b3f](https://github.com/kolto-labs/kotor-mcp/commit/c2d6b3feca405deb4a398a69651673c3ca74a4b1))
* **odyssey:** place and link doors in area GITs ([#74](https://github.com/kolto-labs/kotor-mcp/issues/74)) ([596dd2e](https://github.com/kolto-labs/kotor-mcp/commit/596dd2e7c865e5a33142546d3884c28119debee3))
* **odyssey:** place area waypoints through CLI and MCP ([c0d4a0a](https://github.com/kolto-labs/kotor-mcp/commit/c0d4a0ac416cd7a4b9a218912533b925b53222af))
* **odyssey:** place native area cameras through CLI and MCP ([#148](https://github.com/kolto-labs/kotor-mcp/issues/148)) ([022c7e0](https://github.com/kolto-labs/kotor-mcp/commit/022c7e070a127e224d9ee0fd6c9165459a8426d3))
* **odyssey:** place native GIT instances through CLI and MCP ([#59](https://github.com/kolto-labs/kotor-mcp/issues/59)) ([88baaa0](https://github.com/kolto-labs/kotor-mcp/commit/88baaa0ce594c5143f8f88c6379ce2061e32f0ad))
* **odyssey:** place UTT-backed polygon triggers through CLI and MCP ([a02f76c](https://github.com/kolto-labs/kotor-mcp/commit/a02f76c1464c8cde19e6d289f5b7299e72d51f7c))
* **odyssey:** preserve native TPC materials in connected kits ([#65](https://github.com/kolto-labs/kotor-mcp/issues/65)) ([ad46a51](https://github.com/kolto-labs/kotor-mcp/commit/ad46a51395be8a920be11ca5e2ca2b7ce564f865))
* **odyssey:** preserve placed doors in connected room kits ([#61](https://github.com/kolto-labs/kotor-mcp/issues/61)) ([52ff943](https://github.com/kolto-labs/kotor-mcp/commit/52ff943ee0b76f15c43ee38d940b2a3e290c9506))
* **odyssey:** preserve track and obstacle layouts in connected kits ([#63](https://github.com/kolto-labs/kotor-mcp/issues/63)) ([c23205c](https://github.com/kolto-labs/kotor-mcp/commit/c23205c7530e299d704c4a6e78af3041bb8af87f))
* **odyssey:** prune stale visibility when exporting connected kits ([#66](https://github.com/kolto-labs/kotor-mcp/issues/66)) ([e4f0df4](https://github.com/kolto-labs/kotor-mcp/commit/e4f0df491c65091beebcc2c58a814e3bb68102e3))
* **odyssey:** reference static area cameras in dialogue blueprints ([#149](https://github.com/kolto-labs/kotor-mcp/issues/149)) ([b84c7fd](https://github.com/kolto-labs/kotor-mcp/commit/b84c7fd944cc228a0a158bc8f10c9e84874d5af1))
* **odyssey:** replace existing PC model materials through CLI and MCP ([#134](https://github.com/kolto-labs/kotor-mcp/issues/134)) ([af3c701](https://github.com/kolto-labs/kotor-mcp/commit/af3c70135498db7fa8b8ecb74f3f92b9e911ecc1))
* **odyssey:** resize GUI layouts in batches ([#54](https://github.com/kolto-labs/kotor-mcp/issues/54)) ([e7c52a0](https://github.com/kolto-labs/kotor-mcp/commit/e7c52a0901ddfa75942fbcc2f2fe66bcc1b9be27))
* **odyssey:** resize native GUI layouts through CLI and MCP ([#51](https://github.com/kolto-labs/kotor-mcp/issues/51)) ([f6eb8c2](https://github.com/kolto-labs/kotor-mcp/commit/f6eb8c2e62c7dc6e516371963c4fc3873dc2a132))
* **odyssey:** round-trip Bézier curves and PyKotor tile ASCII ([#131](https://github.com/kolto-labs/kotor-mcp/issues/131)) ([edc4447](https://github.com/kolto-labs/kotor-mcp/commit/edc4447ce54d23d8c3449e9e1ea27d5a8996decc))
* **odyssey:** round-trip nested tile animation and birth-rate keys ([#156](https://github.com/kolto-labs/kotor-mcp/issues/156)) ([5e9c8c3](https://github.com/kolto-labs/kotor-mcp/commit/5e9c8c3e15fea914366929b57c6e0760c9e3026d))
* **odyssey:** round-trip static particle emitters in tile ASCII ([#145](https://github.com/kolto-labs/kotor-mcp/issues/145)) ([21cfeb1](https://github.com/kolto-labs/kotor-mcp/commit/21cfeb100e3aeb275d81bf8e77cab67352890763))
* **odyssey:** support ASCII area walkmesh interchange ([#101](https://github.com/kolto-labs/kotor-mcp/issues/101)) ([53c1f70](https://github.com/kolto-labs/kotor-mcp/commit/53c1f703e141dca91eab214c9b78f6e59001dfca))
* **odyssey:** support ASCII placeable walkmesh interchange ([#107](https://github.com/kolto-labs/kotor-mcp/issues/107)) ([9662ed0](https://github.com/kolto-labs/kotor-mcp/commit/9662ed0b602b1839fe827bb39cd542cca4ccc79e))
* **odyssey:** validate all declared module areas ([5952afa](https://github.com/kolto-labs/kotor-mcp/commit/5952afa2623384c264f89702d608a9f7b4da36ac))
* **odyssey:** validate layout room references ([#19](https://github.com/kolto-labs/kotor-mcp/issues/19)) ([46d0b9a](https://github.com/kolto-labs/kotor-mcp/commit/46d0b9aef04da6b5b08edbcbcdfed3380d93828e))
* **odyssey:** write model edits to modules or Override ([#136](https://github.com/kolto-labs/kotor-mcp/issues/136)) ([a87f618](https://github.com/kolto-labs/kotor-mcp/commit/a87f618af19397d7b82272a363b3560f282a7937))
* **pack:** select the Odyssey archive header explicitly ([292cfcd](https://github.com/kolto-labs/kotor-mcp/commit/292cfcd4a0b74df1f5d76c10da93fcdf2a7bbb5b))
* **save:** inspect and edit stored quest journal state ([0be923e](https://github.com/kolto-labs/kotor-mcp/commit/0be923eb33b6113a922aee7c952d7aba63a2dff4))
* **save:** inspect and rename native Odyssey save titles ([5436b74](https://github.com/kolto-labs/kotor-mcp/commit/5436b74c9e83bebe41677b7ef4fe1666b1c72aee))
* **save:** preserve native GFF layout on request ([db27564](https://github.com/kolto-labs/kotor-mcp/commit/db27564d895755e78ff9abd627ddd4ddc53d8fa8))
* **template:** export indexed installation layouts ([#127](https://github.com/kolto-labs/kotor-mcp/issues/127)) ([c2763c6](https://github.com/kolto-labs/kotor-mcp/commit/c2763c655791d68fc45c0228db5c7a5682b497a3))
* **template:** export native talk table entry counts ([#232](https://github.com/kolto-labs/kotor-mcp/issues/232)) ([8934ca7](https://github.com/kolto-labs/kotor-mcp/commit/8934ca76c06da0a93216220203dcd8ebba4f0c80))
* **template:** export room inventories from an install ([#226](https://github.com/kolto-labs/kotor-mcp/issues/226)) ([212d096](https://github.com/kolto-labs/kotor-mcp/commit/212d09601e9436b94fc1b6c51aa9f0ccf23d9863))
* **template:** export unindexed installation file paths ([#228](https://github.com/kolto-labs/kotor-mcp/issues/228)) ([5493615](https://github.com/kolto-labs/kotor-mcp/commit/5493615d74ec3a2714c7877da948dbc6f9f79b5d))
* **template:** generate original model pairs for populated BIF layouts ([#103](https://github.com/kolto-labs/kotor-mcp/issues/103)) ([129de09](https://github.com/kolto-labs/kotor-mcp/commit/129de093b7e6b812f0afba2ec7443c20fdac5cca))
* **template:** preserve RIFF containers on listed MP3 paths ([#245](https://github.com/kolto-labs/kotor-mcp/issues/245)) ([0b212a1](https://github.com/kolto-labs/kotor-mcp/commit/0b212a19b272087462fd327687323c8c7ea77575))
* **template:** regenerate module-local room layouts and visibility ([#231](https://github.com/kolto-labs/kotor-mcp/issues/231)) ([19eef7c](https://github.com/kolto-labs/kotor-mcp/commit/19eef7c920a6c1e9086819ac4686e1a110f710a3))
* **texture:** build a native TPC flipbook from DDS frames ([#176](https://github.com/kolto-labs/kotor-mcp/issues/176)) ([e26f711](https://github.com/kolto-labs/kotor-mcp/commit/e26f71159bb407c78ca8adc612ea8c4c8ce900ac))
* **texture:** build native TPC cubemaps from DDS faces ([#177](https://github.com/kolto-labs/kotor-mcp/issues/177)) ([5af6fc9](https://github.com/kolto-labs/kotor-mcp/commit/5af6fc989e9bb59ce9922c38fb9d27cd6de4788d))
* **texture:** build Odyssey flipbooks from ordered TGA frames ([1ec7c85](https://github.com/kolto-labs/kotor-mcp/commit/1ec7c85cf5b16e7a1a59c70b8a4392aab74f33c5))
* **texture:** compress TGA artwork and generate mipmaps ([#182](https://github.com/kolto-labs/kotor-mcp/issues/182)) ([6b68f99](https://github.com/kolto-labs/kotor-mcp/commit/6b68f99c9916c3fc1df7d0ea88b38a85861ffb17))
* **texture:** edit embedded TXI without rewriting native pixels ([#197](https://github.com/kolto-labs/kotor-mcp/issues/197)) ([f54e03d](https://github.com/kolto-labs/kotor-mcp/commit/f54e03dedaef72304e5ca8687788bb485f9ac63e))
* **texture:** embed and extract native TXI sidecars ([#187](https://github.com/kolto-labs/kotor-mcp/issues/187)) ([ae4bcfd](https://github.com/kolto-labs/kotor-mcp/commit/ae4bcfd1f309dff71036bdaa3b4a7b11d4dce466))
* **texture:** export a native TPC cubemap face ([#172](https://github.com/kolto-labs/kotor-mcp/issues/172)) ([e766191](https://github.com/kolto-labs/kotor-mcp/commit/e766191a3c2f802690c3cadbb8bf1bc645c62ddf))
* **texture:** export an Odyssey flipbook frame ([#173](https://github.com/kolto-labs/kotor-mcp/issues/173)) ([06b0c10](https://github.com/kolto-labs/kotor-mcp/commit/06b0c1033d7823c6d5a9530ccdba1830465542f9))
* **texture:** export native flipbooks as TGA sheets ([#179](https://github.com/kolto-labs/kotor-mcp/issues/179)) ([b0a6b32](https://github.com/kolto-labs/kotor-mcp/commit/b0a6b3203237b43df46a2f76e64471ee69174b64))
* **texture:** import DX10 DDS and preserve DDS metadata ([81b4dcb](https://github.com/kolto-labs/kotor-mcp/commit/81b4dcbfabcf15dbee8ebf7bdb3f9525f8da40fe))
* **texture:** import rectangular DDS flipbook frames ([#184](https://github.com/kolto-labs/kotor-mcp/issues/184)) ([ed6c345](https://github.com/kolto-labs/kotor-mcp/commit/ed6c345ecf956931212b024779ab3cd10cd4869f))
* **texture:** opt in to legacy TPC frame rates ([#175](https://github.com/kolto-labs/kotor-mcp/issues/175)) ([be77be3](https://github.com/kolto-labs/kotor-mcp/commit/be77be384c44f7925c22a1c80f86ed1625e3926d))
* validate Odyssey texture metadata through CLI and MCP ([#24](https://github.com/kolto-labs/kotor-mcp/issues/24)) ([6f3fec5](https://github.com/kolto-labs/kotor-mcp/commit/6f3fec51f9ec760dd81bf95b7d20e6dcfc1d5624))
* write support, editing verbs, and MCP server ([#15](https://github.com/kolto-labs/kotor-mcp/issues/15)) ([7a9d30a](https://github.com/kolto-labs/kotor-mcp/commit/7a9d30aca9f7fb4616d7f496147194851b2d3ee4))


### Bug Fixes

* **cli:** read explicit loose resource paths with cat ([#112](https://github.com/kolto-labs/kotor-mcp/issues/112)) ([5735834](https://github.com/kolto-labs/kotor-mcp/commit/573583496675128e0e085c84d849052822292680))
* **kit:** carry Odyssey model reference dependencies ([878cf39](https://github.com/kolto-labs/kotor-mcp/commit/878cf39f4abdd834dae43a90c8c78eebf3812271))
* **odyssey:** read the companion of loose MDL files ([#97](https://github.com/kolto-labs/kotor-mcp/issues/97)) ([97b0434](https://github.com/kolto-labs/kotor-mcp/commit/97b04343d9f70690ea9399834bc38cd52dcd1223))
* preserve GFF Double values through JSON ([#190](https://github.com/kolto-labs/kotor-mcp/issues/190)) ([1bb4744](https://github.com/kolto-labs/kotor-mcp/commit/1bb47449bc74fe972115ac2ba82743b7d53e8c00))
* round-trip Latin-1 archive member names ([#295](https://github.com/kolto-labs/kotor-mcp/issues/295)) ([cb5db7f](https://github.com/kolto-labs/kotor-mcp/commit/cb5db7f411d805f8063bff81f32e925b149cb382))
* **save:** preserve faction capsule member names ([543505e](https://github.com/kolto-labs/kotor-mcp/commit/543505e8e3b18220b35f027361440951ec1514db))
* **save:** read MOD-header save capsules ([#254](https://github.com/kolto-labs/kotor-mcp/issues/254)) ([34e23ff](https://github.com/kolto-labs/kotor-mcp/commit/34e23ff3cefa56b6097f6be7e8656d8aedb0257b))

## [0.4.0](https://github.com/kolto-labs/kq/compare/v0.3.0...v0.4.0) (2026-10-24)


### ⚠ BREAKING CHANGES

* **cli:** Engine function signatures are read from an optional `--nwscript` file or the selected installation. Without a script, NCS output retains numeric routine IDs and unavailable decompilation falls back to disassembly. kq no longer bundles the game script.

### Bug Fixes

* **cli:** make nwscript.nss optional for NCS output ([#6](https://github.com/kolto-labs/kq/issues/6)) ([8e14365](https://github.com/kolto-labs/kq/commit/8e14365c0ffd7b5c035aa4f34dd2178d07537fdb))

## [0.3.0](https://github.com/kolto-labs/kq/compare/v0.2.0...v0.3.0) (2026-09-28)


### Features

* **cli:** default NCS projection to DeNCS NSS with --disasm ([0835a7f](https://github.com/kolto-labs/kq/commit/0835a7f76d50f8e5be4139967c15a847cfb283ad))
* **cli:** ls --loaded and which overshadowed labels ([004dde1](https://github.com/kolto-labs/kq/commit/004dde11a0201231b8a445a735c801f651d3d69a))
* **graph:** record missing ResRefs and accept kq graph NAME ([8071d23](https://github.com/kolto-labs/kq/commit/8071d235547ae57f9faf9ac8dc1796372cf83865))
* **graph:** used unused overshadowed inventory; drop unused leftovers export ([b839871](https://github.com/kolto-labs/kq/commit/b839871a3f376adbd8190a8dcfd40cadc8ce11d2))
* **live:** add module Scope and scoped_winners ([dd3e867](https://github.com/kolto-labs/kq/commit/dd3e867f2ca6fd26200728825d14659f6e09b1a6))
* read formats through the shared kotor-formats crate, and generate changes.ini ([#1](https://github.com/kolto-labs/kq/issues/1)) ([b8adecb](https://github.com/kolto-labs/kq/commit/b8adecb9aa41842c6842f5fd2d2ea0f45c086969))


### Bug Fixes

* **cli:** default unused to scoped winners; add --shadowed ([6e4a7a9](https://github.com/kolto-labs/kq/commit/6e4a7a99f86f17f6163959478e1ad2d28d9483a7))
* **cli:** exclude override-shadowed copies from default candidates ([3d98df0](https://github.com/kolto-labs/kq/commit/3d98df06617e6d155b198d0bde554d9049aff3a9))
* **cli:** resolve Aspyr K2 installs via steamassets/ ([de41564](https://github.com/kolto-labs/kq/commit/de41564933526d7a1db7faf9f2c081728df68da5))
* **graph:** default inventory text unless --json ([8369beb](https://github.com/kolto-labs/kq/commit/8369beb803d76c57ef8407596447e1482e53bba8))
* **graph:** use inventory helpers in production builds ([3812c12](https://github.com/kolto-labs/kq/commit/3812c12875a31f42f3936823b1f5f196f26cae85))
* **live:** build module_entries from scoped winners ([701ccf6](https://github.com/kolto-labs/kq/commit/701ccf6d5fd48d9b0691187daa3b3d43b1c829b4))
* **live:** classify mentions against the referrer's scope ([279eefd](https://github.com/kolto-labs/kq/commit/279eefd98070680a46e181d3c17a95ac0e56572c))
* **live:** resolve BFS mentions in module scope ([24a24c6](https://github.com/kolto-labs/kq/commit/24a24c6c050ed1dd05f0aa6ef5c3f6bbf0d9f087))
* **live:** seed hen dialogue/retreat and CONSTS-only NCS mentions ([4b12a18](https://github.com/kolto-labs/kq/commit/4b12a18aa3115ed9e02163947ba2a7f23170b7a6))
* **live:** stop key/nss/numeric false-positive mentions ([26e3eb0](https://github.com/kolto-labs/kq/commit/26e3eb01fe7a0c593ab35aaaba39e3a90af15365))
* **live:** synthetic ARE→lyt/vis/pth edges ([0c4f601](https://github.com/kolto-labs/kq/commit/0c4f6018e6890a16c981e0f1dd1c2f6bb654cf3a))
* make release-please able to run at all ([81e1756](https://github.com/kolto-labs/kq/commit/81e1756c8ed5876ed7fa49c14765f495de75189b))
* make release-please able to run at all ([#2](https://github.com/kolto-labs/kq/issues/2)) ([16d0f78](https://github.com/kolto-labs/kq/commit/16d0f78d9867e33b3dc8dc00ab03b403f0ccd48a))


### Performance Improvements

* **live:** extract MDL texture names without MDX/JSON ([222c67e](https://github.com/kolto-labs/kq/commit/222c67ef40b5343ae87ed3ab5b7c457361f9f9b6))
* **live:** scan archives sequentially via mmap by file ([224aa98](https://github.com/kolto-labs/kq/commit/224aa989a42d55c1e4505d957ba3d1455b113562))

## [0.2.0](https://github.com/kolto-labs/kq/compare/v0.1.0...v0.2.0) (2026-09-28)


### Features

* **cli:** default NCS projection to DeNCS NSS with --disasm ([0835a7f](https://github.com/kolto-labs/kq/commit/0835a7f76d50f8e5be4139967c15a847cfb283ad))
* **cli:** ls --loaded and which overshadowed labels ([004dde1](https://github.com/kolto-labs/kq/commit/004dde11a0201231b8a445a735c801f651d3d69a))
* **graph:** record missing ResRefs and accept kq graph NAME ([8071d23](https://github.com/kolto-labs/kq/commit/8071d235547ae57f9faf9ac8dc1796372cf83865))
* **graph:** used unused overshadowed inventory; drop unused leftovers export ([b839871](https://github.com/kolto-labs/kq/commit/b839871a3f376adbd8190a8dcfd40cadc8ce11d2))
* **live:** add module Scope and scoped_winners ([dd3e867](https://github.com/kolto-labs/kq/commit/dd3e867f2ca6fd26200728825d14659f6e09b1a6))


### Bug Fixes

* **cli:** default unused to scoped winners; add --shadowed ([6e4a7a9](https://github.com/kolto-labs/kq/commit/6e4a7a99f86f17f6163959478e1ad2d28d9483a7))
* **cli:** exclude override-shadowed copies from default candidates ([3d98df0](https://github.com/kolto-labs/kq/commit/3d98df06617e6d155b198d0bde554d9049aff3a9))
* **cli:** resolve Aspyr K2 installs via steamassets/ ([de41564](https://github.com/kolto-labs/kq/commit/de41564933526d7a1db7faf9f2c081728df68da5))
* **graph:** default inventory text unless --json ([8369beb](https://github.com/kolto-labs/kq/commit/8369beb803d76c57ef8407596447e1482e53bba8))
* **graph:** use inventory helpers in production builds ([3812c12](https://github.com/kolto-labs/kq/commit/3812c12875a31f42f3936823b1f5f196f26cae85))
* **live:** build module_entries from scoped winners ([701ccf6](https://github.com/kolto-labs/kq/commit/701ccf6d5fd48d9b0691187daa3b3d43b1c829b4))
* **live:** classify mentions against the referrer's scope ([279eefd](https://github.com/kolto-labs/kq/commit/279eefd98070680a46e181d3c17a95ac0e56572c))
* **live:** resolve BFS mentions in module scope ([24a24c6](https://github.com/kolto-labs/kq/commit/24a24c6c050ed1dd05f0aa6ef5c3f6bbf0d9f087))
* **live:** seed hen dialogue/retreat and CONSTS-only NCS mentions ([4b12a18](https://github.com/kolto-labs/kq/commit/4b12a18aa3115ed9e02163947ba2a7f23170b7a6))
* **live:** stop key/nss/numeric false-positive mentions ([26e3eb0](https://github.com/kolto-labs/kq/commit/26e3eb01fe7a0c593ab35aaaba39e3a90af15365))
* **live:** synthetic ARE→lyt/vis/pth edges ([0c4f601](https://github.com/kolto-labs/kq/commit/0c4f6018e6890a16c981e0f1dd1c2f6bb654cf3a))


### Performance Improvements

* **live:** extract MDL texture names without MDX/JSON ([222c67e](https://github.com/kolto-labs/kq/commit/222c67ef40b5343ae87ed3ab5b7c457361f9f9b6))
* **live:** scan archives sequentially via mmap by file ([224aa98](https://github.com/kolto-labs/kq/commit/224aa989a42d55c1e4505d957ba3d1455b113562))

## [0.5.0](https://github.com/kolto-labs/kq/compare/v0.4.0...v0.5.0) (2026-08-31)


### Features

* read formats through the shared kotor-formats crate, and generate changes.ini ([#1](https://github.com/kolto-labs/kq/issues/1)) ([6e65f67](https://github.com/kolto-labs/kq/commit/6e65f67bfdee992e9c78f0687b32a46a215b43e4))


### Bug Fixes

* make release-please able to run at all ([#2](https://github.com/kolto-labs/kq/issues/2)) ([8cdf88d](https://github.com/kolto-labs/kq/commit/8cdf88d930a8f9bf8754f182a6394e70f1f82729))

## 0.3.5

Full MDL/MDX model IR (ASCII + Odyssey binary + JSON) replaces the names-only
decoder. Binary MDL pairs companion MDX for vertex data. `kq export` dumps an
install as a JSON tree. 2DA salvage reads NUL-separated shadowed copies
(`rims/global.rim`). `kq delta` / `kq patch` / `kq merge` compare and combine
decoded resources (JSON out; game files stay untouched). Exit 5 means a
delta found changes or a merge still has conflicts.

## 0.3.4

JSON is the default output format (`--text` for human-readable views). No
truncation in graph/leftover reports: full reachability tree, complete
`catalog` with `status`/`mentions`/`parent_path` on every resource, all
talk-table rows, and all resource types included unless `--no-assets`.
Overshadowed copies are included unless you ask only for the copy the game loads. `kq cat` defaults to
nested JSON with a resource envelope and full GFF content.

## 0.3.3

`kq graph` — live mention hierarchy and leftovers in one report. Text mode
shows seeds, an ASCII tree of reachable resources (with ResRef edges), then
every leftover path and talk-table string. JSON mode returns a nested `tree`,
`used_by_module`, and `leftovers` arrays.

Structured JSON improvements: `kq cat --json` wraps decoded content in a
resource envelope (`path`, `source`, `module`, `content`). GFF JSON includes
`_file_type` and `_version` (PyKotor-style metadata on nested trees).

## 0.3.2

Install-relative paths everywhere: archives (`.mod` / `.rim` / `.erf` /
`.bif` / …) display as folders (`modules/end_m01aa.mod/m01aa.git`).

Live-graph fixes: nodes are resource ids (not shared ResRef strings),
modules are entered via `module.ifo` / area GIT (not a fake
`end_m01aa` ResRef), and composite rim/erf trios share one module root.

`kq unused -q` prints every leftover path, one per line — the pipe-friendly
list of resources the live graph never reaches.

## 0.3.1

Standalone installer one-liners (`curl | sh`, `wget`, `irm | iex`), matching
the uv-style quickstart. Linux x86_64 downloads a release binary; other
platforms fall back to `cargo install --git`.

## 0.3.0

Live mention graph and its inverse. `kq unused` lists leftover resources
reachable from engine-hardcoded seeds (not every module folder, not
`rims/`). `kq leftovers` catalogs every ResRef and `dialog.tlk` row, then
prints what that graph never reaches — unused talk-table strings by
default.

Isolated A↔B pairs stay unused. NCS `CONSTS` strings count. Texture and
audio files stay out of resource leftovers unless `--assets`.

## 0.2.0

Agent integration for Cursor, Claude Code, GitHub Copilot, Gemini CLI,
OpenCode, and Windsurf: `AGENTS.md`, host adapters, and a dual
`.claude-plugin` / `.cursor-plugin` under `plugin/`. Skills (`kq-query`,
`kq-formats`), `kq-explorer` subagent, `/kq` command, session hooks, and
`docs/ai-agents.md` install notes.

## 0.1.0

First public release: KEY/BIF/ERF/RIM index, GFF/2DA/TLK plus additional
text projections, `info`/`ls`/`which`/`cat`/`grep`/`cache`, and the
end-user manual.
