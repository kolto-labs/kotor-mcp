use kq_format::mdl::read_with_mdx;
use std::path::Path;

#[test]
fn resolves_pc_skin_weights_in_geometry_order() {
    for (mdl, mdx) in [
        (
            include_bytes!("fixtures/skin/k1.mdl").as_slice(),
            include_bytes!("fixtures/skin/k1.mdx").as_slice(),
        ),
        (
            include_bytes!("fixtures/skin/k2.mdl").as_slice(),
            include_bytes!("fixtures/skin/k2.mdx").as_slice(),
        ),
    ] {
        let model = read_with_mdx(mdl, mdx, Path::new("skin_bind.mdl")).unwrap();
        let root = model.root.unwrap();
        assert_eq!(root.children[0].children[0].name, "bone_b");
        let cloth = &root.children[1];
        assert_eq!(cloth.name, "cloth");
        let mesh = cloth.mesh.as_ref().unwrap();
        let actual: Vec<_> = mesh
            .weights
            .iter()
            .map(|weight| {
                weight
                    .influences
                    .iter()
                    .map(|(name, factor)| (name.as_str(), *factor))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            actual,
            [
                vec![("bone_a", 1.)],
                vec![("bone_b", 1.)],
                vec![("bone_a", 0.25), ("bone_b", 0.75)],
                vec![("bone_a", 1.)],
                vec![("bone_a", 0.625), ("bone_b", 0.375)],
            ]
        );
        let bone_b = &mesh.bones[2];
        assert_eq!(bone_b.index, 2);
        assert_eq!(bone_b.bone, 3);
        assert!((bone_b.orientation.w + 0.9238795).abs() < 1e-6);
        assert!((bone_b.orientation.z - 0.38268343).abs() < 1e-6);
    }
}
