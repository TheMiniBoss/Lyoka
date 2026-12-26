//! End-to-end sparse decoding, primitive expansion and malformed range checks.
use glam::Mat4;
use lyoka_assets::{Assets, Mesh};
use std::fs;

// Four corners in strip order. Lift two corners using a sparse morph target.
// The first byte(s) in each replacement view are padding to exercise offsets.
const DOC: &str = r#"{
 "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
 "meshes":[{"weights":[0.5],"primitives":[{"mode":5,"attributes":{"POSITION":0},"targets":[{"POSITION":1}]}]}],
 "buffers":[{"byteLength":88,"uri":"quad.bin"}],
 "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":12},{"buffer":0,"byteOffset":60,"byteLength":28}],
 "accessors":[
   {"componentType":5126,"bufferView":0,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
   {"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[0,0,2],
    "sparse":{"count":2,"indices":{"bufferView":1,"byteOffset":4,"componentType":5121},"values":{"bufferView":2,"byteOffset":4}}}
 ]
}"#;

fn data(width: usize, ids: [u32; 2]) -> Vec<u8> {
    let mut buffer = Vec::new();
    for x in [0., 0., 0., 1., 0., 0., 0., 1., 0., 1., 1., 0.] {
        buffer.extend(f32::to_le_bytes(x));
    }
    buffer.resize(52, 0);
    for id in ids {
        buffer.extend(&id.to_le_bytes()[..width]);
    }
    buffer.resize(64, 0);
    for x in [0., 0., 1., 0., 0., 2.] {
        buffer.extend(f32::to_le_bytes(x));
    }
    buffer
}

fn load(doc: &str, bytes: &[u8], binary: bool) -> Result<Mesh, String> {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = if binary {
        let mut json = doc.replace(r#","uri":"quad.bin""#, "").into_bytes();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut glb = Vec::new();
        for n in [
            0x46546c67u32,
            2,
            (28 + json.len() + bytes.len()) as u32,
            json.len() as u32,
            0x4e4f534a,
        ] {
            glb.extend(n.to_le_bytes());
        }
        glb.extend(json);
        glb.extend((bytes.len() as u32).to_le_bytes());
        glb.extend(0x004e4942u32.to_le_bytes());
        glb.extend(bytes);
        fs::write(dir.join("quad.glb"), glb).unwrap();
        "quad.glb"
    } else {
        fs::write(dir.join("quad.bin"), bytes).unwrap();
        fs::write(dir.join("quad.gltf"), doc).unwrap();
        "quad.gltf"
    };
    Ok(Assets::new(dir)?
        .model(dir, path)?
        .sample(Mat4::IDENTITY, None, 0.)?
        .remove(0))
}

#[test]
fn sparse_strip_matches_explicit_triangles_for_all_index_widths() {
    let explicit = DOC
        .replace(r#""mode":5"#, r#""mode":4,"indices":2"#)
        .replace(r#""byteLength":88"#, r#""byteLength":96"#)
        .replace(
            r#""byteLength":28}"#,
            r#""byteLength":28},{"buffer":0,"byteOffset":88,"byteLength":6}"#,
        );
    let explicit = format!(
        r#"{},{{"bufferView":3,"componentType":5121,"count":6,"type":"SCALAR"}}]}}"#,
        explicit.rsplit_once(']').unwrap().0
    );
    let mut bytes = data(1, [1, 3]);
    bytes.extend([0, 1, 2, 2, 1, 3, 0, 0]);
    let expected = load(&explicit, &bytes, false).unwrap();
    assert_eq!(expected.vertices.len(), 6);
    for (width, kind) in [(1, "5121"), (2, "5123"), (4, "5125")] {
        for binary in [true, false] {
            let mesh = load(&DOC.replace("5121", kind), &data(width, [1, 3]), binary).unwrap();
            assert_eq!(mesh.vertices, expected.vertices);
            let z: Vec<_> = mesh.vertices.iter().map(|v| v[2]).collect();
            assert_eq!(z, [0., 0.5, 0., 0., 0.5, 1.]);
            assert!(mesh.vertices.iter().all(|v| v[5] > 0.));
        }
    }
}

#[test]
fn sparse_base_overlay_and_fan_keep_source_order() {
    let doc = DOC
        .replace(r#""mode":5"#, r#""mode":6"#)
        .replace(r#""sparse":"#, r#""bufferView":0,"sparse":"#);
    let mut buffer = data(1, [1, 3]);
    // Put the last two corners in perimeter order for the fan.
    buffer[24..48].rotate_left(12);
    let mesh = load(&doc, &buffer, true).unwrap();
    // The hub position repeats, but each triangle has its own face normal.
    assert_eq!(&mesh.vertices[0][..3], &mesh.vertices[3][..3]);
    assert!(mesh.vertices.iter().all(|v| v[5] > 0.));
    assert_eq!(&mesh.vertices[1][..3], &[1., 0., 0.5]);
    assert_eq!(&mesh.vertices[2][..3], &[1.5, 1.5, 0.]);
    assert_eq!(&mesh.vertices[5][..3], &[0., 1., 1.]);
}

#[test]
fn reject_invalid_sparse_overlays_before_sampling() {
    for ids in [[2, 2], [3, 1], [0, 4]] {
        assert!(load(DOC, &data(1, ids), false).is_err());
    }
    for (from, to) in [
        (r#""count":2"#, r#""count":0"#),
        (r#""count":2"#, r#""count":5"#),
        (r#""byteLength":28"#, r#""byteLength":27"#),
        (r#""byteLength":12"#, r#""byteLength":5"#),
        (r#""byteLength":12"#, r#""byteLength":12,"byteStride":4"#),
        (r#""byteLength":28"#, r#""byteLength":28,"target":34962"#),
        (
            r#""bufferView":2,"byteOffset":4"#,
            r#""bufferView":2,"byteOffset":1"#,
        ),
        (r#""mode":5"#, r#""mode":1"#),
    ] {
        assert!(
            load(&DOC.replace(from, to), &data(1, [1, 3]), false).is_err(),
            "{to}"
        );
    }
}
