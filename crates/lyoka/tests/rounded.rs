//! Rounded box geometry, material, picking and collision integration.
use lyoka::{Vec3, assets::Assets, runtime::Playback, scene};
use std::{path::Path, sync::Arc};

#[test]
fn rounded_geometry_is_shared_and_queries_see_the_cut_corners() {
    let source = include_str!("../../../examples/Rounded.vk");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&dir).unwrap();
    let mut player = Playback::default();
    let mut sample = |src: &str, t| {
        let scene = scene::parse(src).unwrap().remove(0);
        player.sample(scene, &dir, &mut assets, t).unwrap()
    };
    let (frame, scene) = sample(source, 0.);
    assert_eq!(frame.meshes.len(), 3);
    assert_eq!(frame.meshes[1].material.metallic, 0.25);
    assert!(Arc::ptr_eq(
        &frame.meshes[1].vertices,
        &frame.meshes[2].vertices
    ));
    let hit = frame
        .raycast(Vec3::new(0.8, 0., 2.), Vec3::NEG_Z, 4.)
        .unwrap()[0];
    assert_eq!(
        lyoka::vk::name(&scene.owner(hit.geometry).unwrap().declaration).unwrap(),
        "Amber"
    );
    let corner = Vec3::new(1.29, 0.49, 2.);
    assert!(frame.raycast(corner, Vec3::NEG_Z, 4.).unwrap().is_empty());
    let next = sample(source, 0.5).0;
    assert!(Arc::ptr_eq(
        &frame.meshes[1].vertices,
        &next.meshes[1].vertices
    ));
    assert!(next.meshes[1].world.w_axis.y.abs() < 0.03);
    let sharp = sample(&source.replace("cornerRadius: 0.2", "cornerRadius: 0"), 0.).0;
    assert_eq!(sharp.objects.len(), 2);
    assert!(!sharp.raycast(corner, Vec3::NEG_Z, 4.).unwrap().is_empty());
    for r in ["-0.1", "0.51"] {
        assert!(
            scene::parse(&source.replace("cornerRadius: 0.2", &format!("cornerRadius: {r}")))
                .is_err()
        );
    }
}
