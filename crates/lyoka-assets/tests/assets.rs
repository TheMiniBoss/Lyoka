//! Both encodings of the same original textured asset.
use glam::Mat4;
use lyoka_assets::Assets;
use std::{fs, path::Path, sync::Arc};

#[test]
fn formats_cache_and_confinement() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/Models")
        .canonicalize()
        .unwrap();
    let mut assets = Assets::new(&base).unwrap();
    let gltf = assets.model(&base, "Vase.gltf").unwrap();
    let glb = assets.model(&base, "Vase.glb").unwrap();
    assert_eq!(glb.clip_names(), ["Bend"]);
    let pose = |t| {
        glb.sample(Mat4::IDENTITY, Some("Bend"), t)
            .unwrap()
            .remove(0)
            .vertices
    };
    assert_ne!(pose(0.), pose(1.));
    assert_eq!(pose(0.), pose(2.));
    assert!(Arc::ptr_eq(&glb, &assets.model(&base, "Vase.glb").unwrap()));
    let a = gltf.meshes(Mat4::IDENTITY);
    let b = glb.meshes(Mat4::IDENTITY);
    assert_eq!(a[0].vertices, b[0].vertices);
    assert_eq!(a[0].vertices.len(), 228);
    assert_eq!(a[0].material.albedo, b[0].material.albedo);
    assert!(assets.texture(&base, "../Primitives.png").is_err());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for ext in ["gltf", "png", "bin"] {
        let name = format!("Vase.{ext}");
        fs::copy(base.join(&name), dir.join(name)).unwrap();
    }
    let mut local = Assets::new(dir).unwrap();
    local.model(dir, "Vase.gltf").unwrap();
    fs::write(dir.join("Vase.bin"), [0]).unwrap();
    assert!(local.model(dir, "Vase.gltf").is_err());
}

#[test]
fn radiance_preserves_highlights_and_reuses_data() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n".to_vec();
    bytes.extend([128, 64, 32, 130, 128, 64, 32, 129]);
    fs::write(dir.path().join("sky.hdr"), bytes).unwrap();
    let mut assets = Assets::new(dir.path()).unwrap();
    let sky = assets.environment(dir.path(), "sky.hdr").unwrap();
    assert_eq!(sky.dimensions(), (2, 1));
    assert!(sky[(0, 0)][0] > 1.);
    assert!(Arc::ptr_eq(
        &sky,
        &assets.environment(dir.path(), "sky.hdr").unwrap()
    ));
}

#[test]
fn import_emission_occlusion_normal_scale_and_unlit() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for file in ["Vase.bin", "Vase.png"] {
        fs::copy(source.join(file), root.join(file)).unwrap();
    }
    let template = fs::read_to_string(source.join("Vase.gltf")).unwrap();
    let fixture = template
        .replacen(
            '{',
            r#"{"extensionsUsed":["KHR_materials_emissive_strength","KHR_materials_unlit"],"#,
            1,
        )
        .replace(
            r#""pbrMetallicRoughness":"#,
            r#"
        "emissiveFactor":[0.5,0.25,0.0],
        "emissiveTexture":{"index":0},
        "normalTexture":{"index":0,"scale":0.2},
        "occlusionTexture":{"index":0,"strength":0.75},
        "extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":3.0}},
        "pbrMetallicRoughness":"#,
        );
    fs::write(root.join("lit.gltf"), &fixture).unwrap();
    fs::write(
        root.join("flat.gltf"),
        fixture.replace(
            r#""extensions":{"#,
            r#""extensions":{"KHR_materials_unlit":{},"#,
        ),
    )
    .unwrap();
    let mut assets = Assets::new(root).unwrap();
    let mut load = |path| {
        assets
            .model(root, path)
            .unwrap()
            .meshes(Mat4::IDENTITY)
            .remove(0)
            .material
    };
    let lit = load("lit.gltf");
    assert_eq!(lit.emissive.to_array(), [0.5, 0.25, 0.]);
    assert_eq!(lit.emissive_intensity, 3.);
    assert_eq!(lit.normal_scale, 0.2);
    assert_eq!(lit.occlusion_strength, 0.75);
    assert!(Arc::ptr_eq(
        lit.emissive_map.as_ref().unwrap(),
        lit.occlusion.as_ref().unwrap()
    ));
    assert!(!lit.unlit);
    assert!(load("flat.gltf").unlit);
}

#[test]
fn gltf_masks_preserve_alpha_and_respect_mode() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for file in ["Vase.bin", "Vase.png"] {
        fs::copy(source.join(file), root.join(file)).unwrap();
    }
    let template = fs::read_to_string(source.join("Vase.gltf")).unwrap();
    let mut assets = Assets::new(root).unwrap();
    for (mode, cutoff, expected) in [
        ("MASK", "", Some(0.5)),
        ("MASK", r#""alphaCutoff":0.2,"#, Some(0.2)),
        ("OPAQUE", r#""alphaCutoff":0.9,"#, Some(0.)),
        ("BLEND", "", None),
    ] {
        let path = format!("{mode}{}.gltf", cutoff.len());
        let src=template.replace(r#""pbrMetallicRoughness": {"#,&format!(r#""alphaMode":"{mode}",{cutoff}"pbrMetallicRoughness": {{"baseColorFactor":[1,1,1,0.4],"#));
        fs::write(root.join(&path), src).unwrap();
        let model = assets.model(root, &path);
        if let Some(threshold) = expected {
            let mat = model.unwrap().meshes(Mat4::IDENTITY).remove(0).material;
            assert_eq!(mat.opacity, 0.4);
            assert_eq!(mat.opacity_threshold, threshold);
        } else {
            assert!(model.err().unwrap().contains("BLEND"))
        }
    }
}
