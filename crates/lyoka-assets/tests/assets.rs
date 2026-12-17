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
