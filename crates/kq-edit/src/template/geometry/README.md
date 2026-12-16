# Sky Study geometry

These seven files encode two original meshes. Both editions share vertex streams and collision data. Each edition has its own model headers.

| Mesh | Vertices (XYZ) | Triangles |
| --- | --- | --- |
| platform | (-12,-12,0), (12,-12,0), (12,12,0), (-12,12,0) | (0,1,2), (0,2,3) |
| explorer | (-0.5,-0.4,0), (0.5,-0.4,0), (0,0.5,0), (0,0,2) | (0,1,3), (1,2,3), (2,0,3), (2,1,0) |

Each model has a root named after the mesh and one child named `mesh`. All vertices have the normal (0,0,1). UVs follow (0,0), (1,0), (1,1), (0,1). Both meshes use the procedural `studytex` texture. The platform collision mesh uses the same vertex positions and triangles, with surface material 1.

The authored probe script `generate_original_probe.py` (SHA-256 `011cc586513dacb532aac728e3e4c1d27693341d93b83fdfda785ad92eba5e79`) constructed these inputs numerically and serialized them with PyKotor revision `ca61ce8d53f5442f73c109e8518cd9a838b2f37c`. Its in-memory TSL serialization adjustment omitted two extra trailing 32-bit trimesh fields to produce the expected 340-byte header. Only the named MDL, MDX and WOK resources were read from the probe's generated MOD files. The package builds the original GFFs, texture, cursor and tables from source in Rust.

Independent binary inspection found four 32-byte vertex records with the listed positions, normals and UVs, followed by the encoder's guard record in each MDX. Each MDL declares a 160-byte MDX and names `studytex`. The BWM V1.0 header gives four vertices at offset 136, two triangles at 184 and the two material indices at 208.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| explorer.mdx | 160 | fdc7f8836f2551fe83a8066a1706772a28382e2e2232b715edf818e187366208 |
| k1-explorer.mdl | 926 | 5ce8a64555af6bfe0305e6e82f03598e0e210a9caebba89c9a5eeffa0a181201 |
| k1-platform.mdl | 850 | d0cb324c5436aba85fa1ba62e528416bb29bdbe4a8416c71bd2eeb103841f743 |
| k2-explorer.mdl | 934 | 33e27d0d588951a6742df837669f80e3cd67af58ed4d677b6f84bc5106f2b404 |
| k2-platform.mdl | 858 | 0ffc48b4efa2a667ba1fc452e3eff071df880d2ae876d75542c9102d228aa224 |
| platform.mdx | 160 | 076a8cff3a732340c86a01b0e5295301a5fbdb680a9181bffc46cc67037ea084 |
| platform.wok | 436 | 7440a198fae874aa4a1d753a452dd7461706fba506674e1197157127119a8b58 |
