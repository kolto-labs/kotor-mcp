//! Typed authoring input for Odyssey area and object walkmeshes.

use odyssey_formats::walkmesh::{
    encode_area, encode_object, ObjectPlacement, ObjectTriangle, Surface, Triangle,
};
use serde::Deserialize;

use crate::{EditError, Result};

/// Room-local vertices, indexed triangles, and a position for the WOK header.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkmeshSource {
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<WalkmeshTriangle>,
    #[serde(default)]
    pub position: [f32; 3],
}

/// One consistently wound face and its surface material.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkmeshTriangle {
    pub vertices: [u32; 3],
    pub material: u32,
    /// Override the stock walkability for a custom surfacemat.2da row.
    pub walkable: Option<bool>,
    /// Adjacent room indices in edge order: 0 to 1, 1 to 2, 2 to 0.
    #[serde(default)]
    pub transitions: [Option<u32>; 3],
}

impl WalkmeshSource {
    /// Validate and encode a native BWM V1.0 area walkmesh (.wok).
    pub fn encode(&self) -> Result<Vec<u8>> {
        let triangles: Vec<_> = self
            .triangles
            .iter()
            .map(|face| {
                let mut surface = Surface::standard(face.material);
                if let Some(walkable) = face.walkable {
                    surface.walkable = walkable;
                }
                Triangle {
                    vertices: face.vertices,
                    surface,
                    transitions: face.transitions,
                }
            })
            .collect();
        encode_area(&self.vertices, &triangles, self.position)
            .map_err(|err| EditError::Format(err.to_string()))
    }
}

/// Model-local collision vertices and native use hooks for a DWK or PWK.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectWalkmeshSource {
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<ObjectWalkmeshTriangle>,
    #[serde(default)]
    pub relative_hooks: [[f32; 3]; 2],
    #[serde(default)]
    pub absolute_hooks: [[f32; 3]; 2],
    #[serde(default)]
    pub position: [f32; 3],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectWalkmeshTriangle {
    pub vertices: [u32; 3],
    pub material: u32,
}

impl ObjectWalkmeshSource {
    /// Encode a type 0 walkmesh with no area navigation tables.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let triangles: Vec<_> = self
            .triangles
            .iter()
            .map(|face| ObjectTriangle {
                vertices: face.vertices,
                material: face.material,
            })
            .collect();
        encode_object(
            &self.vertices,
            &triangles,
            ObjectPlacement {
                relative_hooks: self.relative_hooks,
                absolute_hooks: self.absolute_hooks,
                position: self.position,
            },
        )
        .map_err(|err| EditError::Format(err.to_string()))
    }
}
