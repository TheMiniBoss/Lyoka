//! Material declarations reach the sampled frame without a GPU.
use lyoka::{Vec3, assets::Assets, runtime, scene};
use std::path::Path;

#[test]
fn surfaces_keep_parameters_while_the_light_rotates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&root).unwrap();
    let mut sample = |time| {
        runtime::load(
            include_str!("../../../examples/Surfaces.vk"),
            &root,
            &mut assets,
            time,
        )
        .unwrap()
    };
    let first = sample(0.);
    let second = sample(2.);
    assert_ne!(first.toward_light, second.toward_light);
    for frame in [first, second] {
        assert_eq!(frame.materials[&1].color, frame.materials[&2].color);
        assert!(!frame.materials[&1].unlit);
        assert!(frame.materials[&2].unlit);
        assert_eq!(frame.materials[&3].emissive.x, 1.);
        assert_eq!(frame.materials[&3].emissive_intensity, 3.);
    }
}

#[test]
fn overrides_preserve_model_color_and_share_maps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let src = r#"use lyoka
view Demo {
    Scene {
        Camera("Eye")
        Model("Vase",source:"Models/Vase.glb"){
            Material("Finish", opacityThreshold:0.3, opacity:0.75, normalScale:0.25, occlusionTexture:"Models/Vase.png", occlusionStrength:0.5, emissiveTexture:"Models/Vase.png")
        }
    }
}"#;
    let frame = runtime::load(src, &root, &mut Assets::new(&root).unwrap(), 0.).unwrap();
    let mat = &frame.meshes[0].material;
    assert!(mat.albedo.is_some());
    assert_eq!(mat.emissive, Vec3::ONE);
    assert_eq!(mat.opacity, 0.75);
    assert_eq!(mat.opacity_threshold, 0.3);
    assert_eq!(mat.normal_scale, 0.25);
    assert_eq!(mat.occlusion_strength, 0.5);
    assert!(std::sync::Arc::ptr_eq(
        mat.occlusion.as_ref().unwrap(),
        mat.emissive_map.as_ref().unwrap()
    ));
    for (from, to) in [
        ("opacityThreshold:0.3", "opacityThreshold:-0.1"),
        ("opacity:0.75", "opacity:1.2"),
    ] {
        assert!(scene::parse(&src.replace(from, to)).is_err());
    }
    for invalid in [
        "occlusionStrength:1.5",
        "unlit:1",
        "emissiveIntensity:-1",
        "emissiveColor:\"red\"",
        "normalScale:-2",
    ] {
        assert!(
            scene::parse(&src.replace("normalScale:0.25", invalid)).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn layers_keep_their_tint_while_moving() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&root).unwrap();
    let source = include_str!("../../../examples/Layers.vk");
    let mut sample = |t| runtime::load(source, &root, &mut assets, t).unwrap();
    let first = sample(0.);
    let last = sample(3.);
    assert_ne!(first.objects[1].world, last.objects[1].world);
    for f in [first, last] {
        assert_eq!(f.draw_count(), 3);
        assert!(!f.materials[&0].transparent);
        assert!(f.materials[&1].transparent && f.materials[&2].transparent);
        assert_eq!(f.materials[&1].opacity, 0.55);
        assert_eq!(f.materials[&2].opacity, 0.65);
    }
    assert!(scene::parse(&source.replace("transparent: true", "transparent: 1")).is_err());
}
