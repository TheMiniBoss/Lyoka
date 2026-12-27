//! Project the six faces of a unit box onto the offset surface of its inner box.
use crate::Vec3;
use lyoka_assets::Vertex;
use std::sync::Arc;

pub(crate) fn vertices(radius: f32) -> Arc<[Vertex]> {
    const STEPS: usize = 6;
    let inner = 0.5 - radius;
    // Keep the entire flat center as a single quad and subdivide only the bevels.
    let mut grid = Vec::new();
    for i in 0..=STEPS {
        grid.push(-inner - radius * ((STEPS - i) as f32 / STEPS as f32));
    }
    for i in 0..=STEPS {
        grid.push(inner + radius * (i as f32 / STEPS as f32));
    }
    grid.dedup();
    let mut result = Vec::with_capacity(36 * (grid.len() - 1).pow(2));
    for n in [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ] {
        let u = if n.y.abs() > 0.5 { Vec3::X } else { Vec3::Y };
        let v = n.cross(u);
        let sample = |x: f32, y: f32| {
            let face: Vec3 = n * 0.5 + u * x + v * y;
            let center = face.clamp(Vec3::splat(-inner), Vec3::splat(inner));
            let normal = (face - center).normalize_or(n);
            let p = center + normal * radius;
            // Keep the original cube's face orientation through curved regions.
            let (s, t) = if n.y.abs() > 0.5 {
                (face.x + 0.5, face.z + 0.5)
            } else {
                (
                    (if n.x.abs() > 0.5 { face.z } else { face.x }) + 0.5,
                    0.5 - face.y,
                )
            };
            [p.x, p.y, p.z, normal.x, normal.y, normal.z, s, t]
        };
        for x in grid.windows(2) {
            for y in grid.windows(2) {
                let a = sample(x[0], y[0]);
                let b = sample(x[1], y[0]);
                let c = sample(x[1], y[1]);
                let d = sample(x[0], y[1]);
                result.extend([a, b, c, a, c, d]);
            }
        }
    }
    result.into()
}

#[test]
fn faces_have_unit_normals_outward_winding_and_paired_edges() {
    use std::collections::HashMap;
    for radius in [0.05, 0.25, 0.5] {
        let mut edges = HashMap::new();
        let data = vertices(radius);
        for triangle in data.as_chunks::<3>().0 {
            let pos = |i: usize| Vec3::from_slice(&triangle[i]);
            let cross = (pos(1) - pos(0)).cross(pos(2) - pos(0));
            for (i, vertex) in triangle.iter().enumerate() {
                let normal = Vec3::from_slice(&vertex[3..]);
                assert!(normal.is_normalized() && cross.dot(normal) > 0.);
                assert!(pos(i).abs().max_element() <= 0.500001);
                assert!(vertex[6..].iter().all(|u| (0. ..=1.).contains(u)));
                let key = |i| pos(i).to_array().map(|x| (x + 0.).to_bits());
                let mut edge = [key(i), key((i + 1) % 3)];
                edge.sort();
                *edges.entry(edge).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&count| count == 2));
    }
}
