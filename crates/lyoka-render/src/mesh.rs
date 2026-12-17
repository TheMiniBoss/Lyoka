use crate::{Primitive, Vec3};
use std::ops::Range;

const STACKS: u32 = 48;
const SLICES: u32 = 96;

impl Primitive {
    /// Vertex count submitted per draw, including repeated triangle vertices.
    pub const fn vertex_count(self) -> u32 {
        match self {
            Self::Cube => 36,
            Self::Sphere => STACKS * SLICES * 6,
            Self::Plane => 6,
        }
    }
}

/// Position followed by normal. Meshes share a single immutable vertex buffer.
pub(crate) fn geometry() -> (Vec<lyoka_assets::Vertex>, [Range<u32>; 3]) {
    let mut vertices = Vec::new();
    let mut ranges = [0..0, 0..0, 0..0];
    for shape in [Primitive::Cube, Primitive::Sphere, Primitive::Plane] {
        let start = vertices.len() as u32;
        let mut push = |p: Vec3, n: Vec3| {
            let (u, v) = if shape == Primitive::Sphere {
                (
                    0.5 + p.x.atan2(p.z) / std::f32::consts::TAU,
                    n.y.clamp(-1., 1.).acos() / std::f32::consts::PI,
                )
            } else if n.y.abs() > 0.5 {
                (p.x + 0.5, p.z + 0.5)
            } else {
                (if n.x.abs() > 0.5 { p.z } else { p.x } + 0.5, 0.5 - p.y)
            };
            vertices.push([p.x, p.y, p.z, n.x, n.y, n.z, u, v])
        };
        match shape {
            Primitive::Cube | Primitive::Plane => {
                let normals = [
                    Vec3::Y,
                    Vec3::NEG_Y,
                    Vec3::X,
                    Vec3::NEG_X,
                    Vec3::Z,
                    Vec3::NEG_Z,
                ];
                for n in normals {
                    let u = if n.y.abs() > 0.5 { Vec3::X } else { Vec3::Y };
                    let v = n.cross(u);
                    let center = if shape == Primitive::Plane {
                        Vec3::ZERO
                    } else {
                        n * 0.5
                    };
                    for (x, y) in [
                        (-1., -1.),
                        (1., -1.),
                        (1., 1.),
                        (-1., -1.),
                        (1., 1.),
                        (-1., 1.),
                    ] {
                        push(center + (u * x + v * y) * 0.5, n);
                    }
                    if shape == Primitive::Plane {
                        break;
                    }
                }
            }
            Primitive::Sphere => {
                use std::f32::consts::{PI, TAU};
                for y in 0..STACKS {
                    for x in 0..SLICES {
                        for (i, j) in [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)] {
                            let (sin, cos) =
                                (TAU * ((x + i) % SLICES) as f32 / SLICES as f32).sin_cos();
                            let (r, h) = (PI * (y + j) as f32 / STACKS as f32).sin_cos();
                            let n = Vec3::new(r * sin, h, r * cos);
                            push(n * 0.5, n);
                        }
                    }
                }
            }
        }
        ranges[shape as usize] = start..vertices.len() as u32;
    }
    (vertices, ranges)
}

#[test]
fn vertex_counts_match_draw_ranges() {
    let (_, ranges) = geometry();
    for shape in [Primitive::Cube, Primitive::Sphere, Primitive::Plane] {
        assert_eq!(shape.vertex_count() as usize, ranges[shape as usize].len());
    }
}
