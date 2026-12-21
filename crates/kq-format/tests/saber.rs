use std::path::Path;

use kq_format::mdl::{read, read_with_mdx, NodeKind, Vec2, Vec3};
use odyssey_formats::mdl::{encode_static_mesh, Edition, ModelBytes, Vertex};

const FILE_HEADER: usize = 12;
const BLADE_VERTICES: usize = 176;

fn read_offset(bytes: &[u8], position: usize) -> usize {
    FILE_HEADER + u32::from_le_bytes(bytes[position..position + 4].try_into().unwrap()) as usize
}

fn synthetic_saber(edition: Edition) -> (ModelBytes, usize) {
    let vertices: Vec<_> = (0..BLADE_VERTICES)
        .map(|index| Vertex {
            position: [index as f32, (index % 4) as f32, 0.],
            normal: [0., 0., 1.],
            uv: [0.25, 0.75],
        })
        .collect();
    let mut pair =
        encode_static_mesh(edition, "fixture", "texture", &vertices, &[[0, 1, 4]]).unwrap();
    let root = read_offset(&pair.mdl, FILE_HEADER + 40);
    let children = read_offset(&pair.mdl, root + 44);
    let mesh = read_offset(&pair.mdl, children);
    let header_size = 80 + if edition == Edition::K1 { 332 } else { 340 };
    let new_mesh = pair.mdl.len() - FILE_HEADER;
    pair.mdl.extend_from_within(mesh..mesh + header_size);
    pair.mdl[children..children + 4].copy_from_slice(&(new_mesh as u32).to_le_bytes());
    let start = FILE_HEADER + new_mesh;
    pair.mdl[start..start + 2].copy_from_slice(&0x0821_u16.to_le_bytes());
    let saber_header = pair.mdl.len();
    pair.mdl.extend_from_slice(&[0; 12]);
    for counter in [97u32, 94] {
        pair.mdl.extend_from_slice(&counter.to_le_bytes());
    }

    for (slot, width) in [3, 2, 3].into_iter().enumerate() {
        let offset = (pair.mdl.len() - FILE_HEADER) as u32;
        pair.mdl[saber_header + slot * 4..saber_header + (slot + 1) * 4]
            .copy_from_slice(&offset.to_le_bytes());
        for index in 0..BLADE_VERTICES {
            let row = match slot {
                0 => [index as f32, 2., 3.],
                1 => [0.125, index as f32 / BLADE_VERTICES as f32, 0.],
                _ => [0., 1., 0.],
            };
            for value in &row[..width] {
                pair.mdl.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    let model_size = (pair.mdl.len() - FILE_HEADER) as u32;
    pair.mdl[4..8].copy_from_slice(&model_size.to_le_bytes());
    (pair, saber_header)
}

#[test]
fn reads_dedicated_lightsaber_geometry_without_replacing_the_base_mesh() {
    let path = Path::new("fixture.mdl");
    for edition in [Edition::K1, Edition::K2] {
        let (mut pair, header) = synthetic_saber(edition);
        let model = read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
        let root = model.root.unwrap();
        let node = &root.children[0];
        assert_eq!(node.kind, NodeKind::Lightsaber);
        let legacy = node.mesh.as_ref().unwrap();
        assert_eq!(
            legacy.verts[0].position,
            Vec3 {
                x: 0.,
                y: 0.,
                z: 0.
            }
        );
        assert_eq!(legacy.faces.len(), 1);

        let saber = node.saber.as_ref().unwrap();
        assert_eq!(saber.sequence_counters, Some([97, 94]));
        assert_eq!(saber.vertices.len(), BLADE_VERTICES);
        assert_eq!(
            saber.vertices[44].position,
            Vec3 {
                x: 44.,
                y: 2.,
                z: 3.
            }
        );
        assert_eq!(
            saber.vertices[44].normal,
            Some(Vec3 {
                x: 0.,
                y: 1.,
                z: 0.
            })
        );
        assert_eq!(saber.vertices[44].uv, Some(Vec2 { x: 0.125, y: 0.25 }));
        assert_eq!(saber.triangles.len(), 252);
        assert_eq!(saber.triangles[0], [12, 13, 8]);
        assert_eq!(saber.triangles[126], [96, 101, 100]);
        assert_eq!(saber.triangles[251], [90, 91, 95]);

        let without_mdx = read(&pair.mdl, path).unwrap();
        let root = without_mdx.root.unwrap();
        assert_eq!(root.children[0].saber.as_ref(), Some(saber));

        pair.mdl[header + 4..header + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        let invalid = read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
        assert!(invalid
            .warnings
            .iter()
            .any(|s| s.contains("outside the MDL")));
        let root = invalid.root.unwrap();
        assert!(root.children[0].saber.is_none());
        assert_eq!(root.children[0].mesh.as_ref(), Some(legacy));
    }
}
