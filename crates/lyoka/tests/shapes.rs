//! Animated and authored morph weights in Veka scenes.
use lyoka::{assets::Assets, runtime, scene};
use std::path::Path;

#[test]
fn veka_poses_do_not_mutate_shared_animated_meshes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&root).unwrap();
    let source = include_str!("../../../examples/BlendShapes.vk");
    let mut sample = |src: &str, t| runtime::load(src, &root, &mut assets, t);
    let start = sample(source, 0.).unwrap();
    let peak = sample(source, 2.).unwrap();
    assert_eq!(start.meshes.len(), 2);
    assert_eq!(start.meshes[0].vertices[0][1], 1.);
    assert_eq!(peak.meshes[0].vertices[0][1], 2.);
    assert_eq!(start.meshes[1].vertices[0][1], 1.5);
    assert_eq!(start.meshes[1].vertices, peak.meshes[1].vertices);
    assert_eq!(peak.visual_bounds().unwrap().max.y, 2.);
    for invalid in ["[]", "[true,0]", "1"] {
        assert!(scene::parse(&source.replace("[0.5, 0.25]", invalid)).is_err());
    }
    assert!(sample(&source.replace("[0.5, 0.25]", "[0.5]"), 0.).is_err());
}
