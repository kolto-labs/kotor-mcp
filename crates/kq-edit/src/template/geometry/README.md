# Sky Study geometry

The template builds both original model pairs in [`scene.rs`](../scene.rs) using the shared Odyssey MDL/MDX writer. Both editions use the same vertices and triangles with edition-specific binary headers. The `platform` has a diffuse texture and a generated lightmap. The `explorer` uses the diffuse texture.

The remaining `platform.wok` is the original area collision mesh. It uses the platform's four vertices and two triangles on walkable surface material 1. It was serialized from numeric inputs with PyKotor at `ca61ce8d53f5442f73c109e8518cd9a838b2f37c`. The 436-byte file has SHA-256 `7440a198fae874aa4a1d753a452dd7461706fba506674e1197157127119a8b58`.
