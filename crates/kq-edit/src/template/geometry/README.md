# Sky Study geometry

The template builds both original model pairs in [`scene.rs`](../scene.rs) using the shared Odyssey MDL/MDX writer. Both editions use the same vertices and triangles with edition-specific binary headers. The platform has a diffuse texture and a generated lightmap. The explorer uses the diffuse texture.

The platform model and its area walkmesh use the same positions and triangle indices. The walkmesh uses walkable surface material 1.
