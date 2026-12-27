//! Indexed mesh deformation and channel interpolation.
use glam::{Mat4, Vec3};
use lyoka_assets::Assets;
use std::path::Path;

#[test]
fn indexed_morphs_respect_defaults_tracks_and_overrides() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let mut assets = Assets::new(&dir).unwrap();
    let model = assets.model(&dir, "Gem.gltf").unwrap();
    let sample = |clip, time, weights| {
        model
            .sample_with_weights(Mat4::IDENTITY, clip, time, weights)
            .map(|mut v| v.remove(0).vertices)
    };
    let default = sample(None, 0., None).unwrap();
    assert_eq!(default[0][1], 1.25);
    assert_eq!(default, model.meshes(Mat4::IDENTITY)[0].vertices);
    let linear = sample(Some("Linear"), 0.5, None).unwrap();
    assert_eq!(linear[0][1], 1.25);
    assert!((linear[1][0] - 1.45).abs() < 0.00001);
    assert_ne!(&linear[0][3..6], &default[0][3..6]);
    assert!(
        linear
            .iter()
            .all(|v| Vec3::from_slice(&v[3..]).is_normalized())
    );
    assert_eq!(sample(Some("Steps"), 1.9, None).unwrap()[0][1], 1.);
    assert_eq!(sample(Some("Steps"), 2., None).unwrap()[0][1], 2.);
    let cubic = sample(Some("Pulse"), 0.5, None).unwrap();
    assert_eq!(cubic[0][1], 1.15625);
    assert_eq!(cubic, sample(Some("0"), 4.5, None).unwrap());
    assert_eq!(
        sample(Some("Pulse"), 1., Some(&[-0.25, 1.])).unwrap()[0][1],
        0.75
    );
    assert!(sample(None, 0., Some(&[1.])).is_err());
    assert!(sample(None, 0., Some(&[f32::NAN, 0.])).is_err());
    assert_eq!(default, sample(None, 0., None).unwrap());
}

#[test]
fn skin_scales_morphed_positions_and_transforms_their_normals() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut bytes = Vec::new();
    for stream in [
        [0., 0., 0., 1., 0., 0., 0., 1., 0.],
        [0., 0., 1.].repeat(3).try_into().unwrap(),
        [1., 0., 0.].repeat(3).try_into().unwrap(),
    ] {
        for v in stream {
            bytes.extend(f32::to_le_bytes(v));
        }
    }
    bytes.extend([0u8; 12]);
    bytes.extend([255u8, 0, 0, 0].repeat(3));
    let json=r#"{
        "asset":{"version":"2.0"},"scenes":[{"nodes":[0,1]}],
        "nodes":[{"mesh":0,"skin":0},{"scale":[2,1,1]}],
        "skins":[{"joints":[1]}],
        "meshes":[{"weights":[0.5],"primitives":[{
            "attributes":{"POSITION":0,"NORMAL":1,"JOINTS_0":3,"WEIGHTS_0":4},
            "targets":[{"POSITION":2,"NORMAL":2}]
        }]}],
        "buffers":[{"byteLength":132,"uri":"data:application/octet-stream;base64,DATA"}],
        "bufferViews":[{"buffer":0,"byteLength":132}],
        "accessors":[
            {"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
            {"bufferView":0,"byteOffset":36,"componentType":5126,"count":3,"type":"VEC3"},
            {"bufferView":0,"byteOffset":72,"componentType":5126,"count":3,"type":"VEC3","min":[1,0,0],"max":[1,0,0]},
            {"bufferView":0,"byteOffset":108,"componentType":5121,"count":3,"type":"VEC4"},
            {"bufferView":0,"byteOffset":120,"componentType":5121,"normalized":true,"count":3,"type":"VEC4"}
        ]
    }"#.replace("DATA",&STANDARD.encode(bytes));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("skin.gltf"), json).unwrap();
    let mut assets = Assets::new(dir).unwrap();
    let model = assets.model(dir, "skin.gltf").unwrap();
    let v = model.sample(Mat4::IDENTITY, None, 0.).unwrap()[0].vertices[0];
    assert_eq!(v[0], 1.);
    assert!(Vec3::from_slice(&v[3..]).abs_diff_eq(Vec3::new(0.25, 0., 1.).normalize(), 1e-6));
}

#[test]
fn weight_overrides_are_per_node_and_reject_ambiguous_names() {
    use lyoka_assets::BlendShapeOverride;
    let dir = tempfile::tempdir().unwrap();
    let mut scene: gltf::json::Value =
        gltf::json::deserialize::from_str(include_str!("../../../examples/Models/Gem.gltf"))
            .unwrap();
    let duplicate = scene["nodes"][0].clone();
    scene["nodes"].as_array_mut().unwrap().push(duplicate);
    scene["scenes"][0]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(1.into());
    scene["meshes"][0]["extras"]["targetNames"][1] = "Height".into();
    std::fs::write(dir.path().join("Two.gltf"), scene.to_string()).unwrap();
    let mut assets = Assets::new(dir.path()).unwrap();
    let model = assets.model(dir.path(), "Two.gltf").unwrap();
    let control = |node: &str, target: &str, weight| BlendShapeOverride {
        node: node.into(),
        target: target.into(),
        weight,
    };
    let apply = |controls: &[_]| {
        model.sample_with_controls(Mat4::IDENTITY, &[], Some(&[0.75, 0.]), controls)
    };
    assert_eq!(model.blend_shape_sets().len(), 2);
    let mut heights = apply(&[control("#0", "#0", -0.25)])
        .unwrap()
        .iter()
        .map(|m| m.vertices[0][1])
        .collect::<Vec<_>>();
    heights.sort_by(f32::total_cmp);
    assert_eq!(heights, [0.75, 1.75]);
    assert!(apply(&[control("Crystal", "#0", 0.)]).is_err());
    assert!(apply(&[control("#1", "Height", 0.)]).is_err());
    assert!(apply(&[control("#1", "#2", 0.)]).is_err());
    assert!(apply(&[control("#0", "#0", f32::NAN)]).is_err());
    assert!(apply(&[control("#0", "#0", 0.), control("#0", "#0", 1.)]).is_err());
    scene["meshes"][0]["extras"] = gltf::json::Value::Null;
    std::fs::write(dir.path().join("Unnamed.gltf"), scene.to_string()).unwrap();
    let unnamed = assets.model(dir.path(), "Unnamed.gltf").unwrap();
    assert_eq!(&*unnamed.blend_shape_sets()[0].targets, &[None, None]);
    assert!(
        unnamed
            .sample_with_controls(Mat4::IDENTITY, &[], None, &[control("#0", "#1", 1.25)])
            .is_ok()
    );
}
