//! KotOR / Neverwinter Nights MDL — ASCII, JSON, and binary (with MDX).
//!
//! The interchange IR is [`Model`]. ASCII is the mdlops / NWN text dialect
//! (`newmodel`, `node trimesh`, `newanim`). JSON is a 1:1 serde of that tree.
//! Binary files are decoded into the same IR so `kq cat` / `kq export` no
//! longer stop at an inventory of names.
//!
//! This crate implements the published formats in original Rust. It is not a
//! port of [mdlops](https://github.com/ndixUR/mdlops) (GPL-3.0).

mod ascii;
mod binary;
mod model;

pub use model::*;

use std::path::Path;

use crate::error::{FormatError, Result};

pub fn sniff(data: &[u8]) -> bool {
    sniff_ascii(data) || sniff_binary(data)
}

pub fn sniff_ascii(data: &[u8]) -> bool {
    ascii::sniff(data)
}

pub fn sniff_binary(data: &[u8]) -> bool {
    binary::sniff(data)
}

/// Material assets and direct model dependencies named by an Odyssey MDL.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ModelReferences {
    pub textures: Vec<String>,
    pub lightmaps: Vec<String>,
    pub supermodels: Vec<String>,
    pub attached_models: Vec<String>,
}

impl ModelReferences {
    fn normalize(&mut self) {
        for names in [
            &mut self.textures,
            &mut self.lightmaps,
            &mut self.supermodels,
            &mut self.attached_models,
        ] {
            names.sort_unstable();
            names.dedup();
        }
    }
}

fn push_reference(names: &mut Vec<String>, name: &str) {
    if !name.is_empty() && !name.eq_ignore_ascii_case("null") {
        names.push(name.to_ascii_lowercase());
    }
}

/// Collect named dependencies without decoding geometry or reading MDX.
pub fn model_references(bytes: &[u8]) -> ModelReferences {
    let mut references = if sniff_ascii(bytes) {
        let mut references = ModelReferences::default();
        let input = String::from_utf8_lossy(bytes);
        for line in input.lines() {
            let mut tokens = line.split_ascii_whitespace();
            let Some(directive) = tokens.next() else {
                continue;
            };
            let (names, name) = match directive.to_ascii_lowercase().as_str() {
                "setsupermodel" => (&mut references.supermodels, tokens.last()),
                "bitmap" | "texture0" | "texture1" | "texture2" => {
                    (&mut references.textures, tokens.next())
                }
                "lightmap" => (&mut references.lightmaps, tokens.next()),
                "refmodel" => (&mut references.attached_models, tokens.next()),
                _ => continue,
            };
            if let Some(name) = name {
                push_reference(names, name);
            }
        }
        references
    } else if sniff_binary(bytes) {
        binary::model_references(bytes).unwrap_or_default()
    } else {
        ModelReferences::default()
    };
    references.normalize();
    references
}

/// Read the declared MDX byte count and direct dependencies of a native PC MDL.
pub fn read_binary_dependencies(bytes: &[u8], path: &Path) -> Result<(u32, ModelReferences)> {
    if !sniff_binary(bytes) {
        return Err(FormatError::Malformed {
            path: path.to_path_buf(),
            message: "expected a binary PC Odyssey MDL".into(),
        });
    }
    // The 12-byte preamble is followed by a geometry header and its root pointer.
    // sniff_binary has already checked that these preamble bytes exist.
    let mdx_size = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let mut references = binary::model_references_at(bytes, path)?;
    references.normalize();
    Ok((mdx_size, references))
}

/// Collect all names for the existing resource graph.
pub fn texture_refs(bytes: &[u8]) -> Vec<String> {
    let ModelReferences {
        mut textures,
        lightmaps,
        supermodels,
        ..
    } = model_references(bytes);
    textures.extend(lightmaps);
    textures.extend(supermodels);
    textures.sort_unstable();
    textures.dedup();
    textures
}

/// Read ASCII or binary MDL. Binary meshes that store verts in MDX will
/// record a warning unless [`read_with_mdx`] is used.
pub fn read(data: &[u8], path: &Path) -> Result<Model> {
    if sniff_ascii(data) {
        ascii::read(data, path)
    } else {
        binary::read(data, None, path)
    }
}

/// Read a binary MDL together with its companion MDX vertex buffer.
pub fn read_with_mdx(mdl: &[u8], mdx: &[u8], path: &Path) -> Result<Model> {
    if sniff_ascii(mdl) {
        ascii::read(mdl, path)
    } else {
        binary::read(mdl, Some(mdx), path)
    }
}

/// Raw compressed orientation rows keyed by clip index and node ID.
pub type PackedAnimationOrientations =
    std::collections::BTreeMap<(usize, i32), Vec<odyssey_formats::mdl::PackedOrientationKey>>;

/// Decode a binary MDL/MDX pair and retain the original packed orientation words.
pub fn read_with_packed_orientations(
    mdl: &[u8],
    mdx: &[u8],
    path: &Path,
) -> Result<(Model, PackedAnimationOrientations)> {
    let mut packed = PackedAnimationOrientations::new();
    let model = binary::read_capturing(mdl, Some(mdx), path, Some(&mut packed))?;
    Ok((model, packed))
}

pub fn read_ascii(data: &[u8], path: &Path) -> Result<Model> {
    ascii::read(data, path)
}

pub fn write_ascii(model: &Model) -> String {
    ascii::write(model)
}

pub fn read_json(data: &[u8], path: &Path) -> Result<Model> {
    serde_json::from_slice(data).map_err(|e| FormatError::Malformed {
        path: path.to_path_buf(),
        message: format!("MDL JSON: {e}"),
    })
}

pub fn write_json(model: &Model) -> Result<String> {
    serde_json::to_string_pretty(model).map_err(|e| FormatError::Malformed {
        path: Path::new("<mdl-json>").to_path_buf(),
        message: format!("MDL JSON: {e}"),
    })
}

pub fn to_json_value(model: &Model) -> serde_json::Value {
    serde_json::to_value(model).unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const ASCII: &str = r#"
filedependancy test NULL.mlk
newmodel test
setsupermodel test NULL
classification character
ignorefog 1
setanimationscale 1
beginmodelgeom test
  bmin -1 -1 -1
  bmax 1 1 1
  radius 1.732
  node dummy test
  {
    parent NULL
    position 0 0 0
    orientation 0 0 0 1
  }
  node trimesh mesh
  {
    parent test
    position 0 1 0
    orientation 0 0 0 1
    bitmap cm_baremetal
    render 1
    verts 3
      0 0 0 0
      1 1 0 0
      2 0 1 0
    faces 1
      0 1 2 1 0 1 2 0
  }
endmodelgeom test
newanim pause test
  length 1
  transtime 0.25
  animroot test
  event 0.5 blast
  node dummy test
  {
    parent NULL
    positionkey
      0 0 0 0
      1 0 1 0
    endlist
  }
doneanim pause test
donemodel test
"#;

    #[test]
    fn sniff_ascii_newmodel() {
        assert!(sniff_ascii(ASCII.as_bytes()));
        assert!(!sniff_binary(ASCII.as_bytes()));
    }

    #[test]
    fn sniff_binary_layout_token() {
        let mut buf = vec![0u8; 20];
        buf[12..16].copy_from_slice(&4_273_776u32.to_le_bytes());
        assert!(sniff_binary(&buf));
        buf[12..16].copy_from_slice(&1u32.to_le_bytes());
        assert!(!sniff_binary(&buf));
    }

    #[test]
    fn ascii_roundtrip_preserves_tree() {
        let path = Path::new("test.mdl");
        let first = read_ascii(ASCII.as_bytes(), path).unwrap();
        assert_eq!(first.name, "test");
        assert_eq!(first.classification, "character");
        assert_eq!(first.supermodel, "NULL");
        let root = first.root.as_deref().expect("root");
        assert_eq!(root.name, "test");
        assert_eq!(root.children.len(), 1);
        let mesh = root.children[0].mesh.as_ref().expect("trimesh");
        assert_eq!(mesh.verts.len(), 3);
        assert_eq!(mesh.faces.len(), 1);
        assert_eq!(mesh.bitmap, "cm_baremetal");
        assert_eq!(first.animations.len(), 1);
        assert_eq!(first.animations[0].name, "pause");
        assert_eq!(first.animations[0].events[0].name, "blast");
        assert_eq!(first.animations[0].nodes.len(), 1);
        assert_eq!(first.animations[0].nodes[0].controllers.len(), 1);
        assert_eq!(first.animations[0].nodes[0].controllers[0].name, "position");

        let written = write_ascii(&first);
        let second = read_ascii(written.as_bytes(), path).unwrap();
        assert_eq!(second.name, first.name);
        assert_eq!(second.node_names(), first.node_names());
        assert_eq!(second.animation_names(), first.animation_names());
        let mesh2 = second.root.as_ref().unwrap().children[0]
            .mesh
            .as_ref()
            .unwrap();
        assert_eq!(mesh2.verts.len(), 3);
        assert_eq!(mesh2.faces[0].v3, 2);
    }

    #[test]
    fn flat_odyssey_ascii_preserves_uvs_and_counted_animation_keys() {
        let ascii = br#"# Tool metadata
# Model name follows
filedependancy fixture NULL.mlk
newmodel fixture
beginmodelgeom fixture
node trimesh fixture
  parent NULL
  orientation 0 0 1 1.5707963
  tverts 1
    0.25 0.75 0
endnode
node light lamp
  parent fixture
endnode
radius 2
endmodelgeom fixture
newanim swing fixture
  length 1
  node dummy fixture
    parent NULL
    orientationkey 2
      0 0 0 1 0
      1 0 0 1 1.5707963
    positionkey 1
      0.5 2 3 5
  endnode
  node dummy lamp
    parent fixture
    radiuskey 1
      0.5 5
    controller_999key 1
      0.5 9
  endnode
doneanim swing fixture
donemodel fixture
"#;
        let model = read(ascii, Path::new("fixture.mdl")).unwrap();
        let root = model.root.unwrap();
        assert_eq!(model.radius, 2.0);
        assert_eq!(root.mesh.unwrap().tverts, [Vec2 { x: 0.25, y: 0.75 }]);
        assert!((root.orientation.z - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        let animated_root = &model.animations[0].nodes[0];
        let keys = &animated_root.controllers;
        assert_eq!(keys[0].controller_type, 20);
        assert_eq!(keys[1].controller_type, 8);
        let lamp = &animated_root.children[0];
        assert_eq!(lamp.kind, NodeKind::Dummy);
        assert_eq!(lamp.controllers[0].controller_type, 88);
        assert_eq!(lamp.controllers[1].controller_type, 999);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].rows.len(), 2);
        assert_eq!(keys[0].rows[1].time, 1.0);
        assert!((keys[0].rows[1].data[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert_eq!(keys[1].rows.len(), 1);
        assert_eq!(keys[1].rows[0].time, 0.5);
        assert_eq!(keys[1].rows[0].data, [2.0, 3.0, 5.0]);
    }

    #[test]
    fn binary_mesh_reads_first_mdx_buffer_in_both_editions() {
        use odyssey_formats::mdl::{encode_static_mesh, Edition, Vertex as NativeVertex};

        let vertices =
            [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 2.0, 0.0]].map(|position| NativeVertex {
                position,
                normal: [0.0, 0.0, 1.0],
                uv: [0.25, 0.75],
            });
        for edition in [Edition::K1, Edition::K2] {
            let pair =
                encode_static_mesh(edition, "fixture", "texture", &vertices, &[[0, 1, 2]]).unwrap();
            let path = Path::new("fixture.mdl");
            let model = read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            let root = model.root.unwrap();
            let mesh = root.children[0].mesh.as_ref().unwrap();
            assert_eq!(mesh.area, 3.0);
            assert_eq!(
                mesh.verts[1].position,
                Vec3 {
                    x: 3.0,
                    y: 0.0,
                    z: 0.0
                }
            );
            assert_eq!(mesh.verts[0].uv, Some(Vec2 { x: 0.25, y: 0.75 }));
            assert_eq!(mesh.tverts.len(), vertices.len());
            // The same trimesh still has inline positions when its MDX is absent.
            let model = read(&pair.mdl, path).unwrap();
            let root = model.root.unwrap();
            assert_eq!(
                root.children[0].mesh.as_ref().unwrap().verts[1].position.x,
                3.0
            );
        }
    }

    #[test]
    fn json_roundtrip() {
        let path = Path::new("test.mdl.json");
        let first = read_ascii(ASCII.as_bytes(), Path::new("test.mdl")).unwrap();
        let json = write_json(&first).unwrap();
        let second = read_json(json.as_bytes(), path).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn binary_dependencies_read_reference_nodes() {
        // Geometry header, dummy root, one child pointer, and a reference node.
        let mut mdl = vec![0; 12 + 168 + 80 + 4 + 116];
        mdl[12..16].copy_from_slice(&4_273_776u32.to_le_bytes());
        let geom = &mut mdl[12..];
        geom[40..44].copy_from_slice(&168u32.to_le_bytes());
        let root = &mut geom[168..248];
        root[0..2].copy_from_slice(&1u16.to_le_bytes());
        root[44..48].copy_from_slice(&248u32.to_le_bytes());
        root[48..52].copy_from_slice(&1u32.to_le_bytes());
        geom[248..252].copy_from_slice(&252u32.to_le_bytes());
        let reference = &mut geom[252..];
        reference[0..2].copy_from_slice(&0x11u16.to_le_bytes());
        reference[80..89].copy_from_slice(b"Accessory");

        let (_, dependencies) = read_binary_dependencies(&mdl, Path::new("test.mdl")).unwrap();
        assert_eq!(dependencies.attached_models, ["accessory"]);
        assert!(dependencies.supermodels.is_empty());
        assert!(dependencies.textures.is_empty());
    }

    #[test]
    fn texture_refs_ascii_reads_bitmap_without_mdx() {
        let ascii = br#"
newmodel test
setsupermodel test S_Male02
beginmodelgeom test
  node trimesh mesh
  {
    bitmap cm_baremetal
    texture0 CM_BAREMETAL
    texture1 NULL
    lightmap m01aa_lm
  }
  node reference model_attachment
  {
    RefModel	Accessory
  }
endmodelgeom test
"#;
        let references = model_references(ascii);
        assert_eq!(references.textures, ["cm_baremetal"]);
        assert_eq!(references.lightmaps, ["m01aa_lm"]);
        assert_eq!(references.supermodels, ["s_male02"]);
        assert_eq!(references.attached_models, ["accessory"]);
        assert_eq!(
            texture_refs(ascii),
            ["cm_baremetal", "m01aa_lm", "s_male02"]
        );
    }
}
