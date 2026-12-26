use crate::{Primitive, Vec3};
use std::ops::Range;

const STACKS: u32 = 48;
const SLICES: u32 = 96;

pub(crate) type DrawRanges = [Range<u32>; Primitive::ALL.len()];
impl Primitive {
    pub(crate) const ALL: [Self; 6] = [
        Self::Cube,
        Self::Sphere,
        Self::Plane,
        Self::Cylinder,
        Self::Cone,
        Self::Capsule,
    ];
    /// Vertex count submitted per draw, including repeated triangle vertices.
    pub const fn vertex_count(self) -> u32 {
        match self {
            Self::Cube => 36,
            Self::Sphere => STACKS * SLICES * 6,
            Self::Plane => 6,
            Self::Cylinder => SLICES * 12,
            Self::Cone => SLICES * 6,
            Self::Capsule => STACKS * SLICES * 6,
        }
    }
}

/// Position followed by normal. Meshes share a single immutable vertex buffer.
pub(crate) fn geometry() -> (Vec<lyoka_assets::Vertex>, DrawRanges) {
    let mut vertices = Vec::new();
    let mut ranges = std::array::from_fn(|_| 0..0);
    for shape in Primitive::ALL {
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
            Primitive::Cylinder | Primitive::Cone | Primitive::Capsule => {
                round(shape, &mut vertices)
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
    for shape in Primitive::ALL {
        assert_eq!(shape.vertex_count() as usize, ranges[shape as usize].len());
    }
}

// Revolve a bottom-to-top profile. Keep the two UV seam vertices at exactly
// the same position, and split the cap rim for a sharp normal transition.
fn round(shape: Primitive, vertices: &mut Vec<lyoka_assets::Vertex>) {
    use std::f32::consts::{PI, TAU};
    let bands = if shape == Primitive::Capsule {
        STACKS + 1
    } else {
        1
    };
    for x in 0..SLICES {
        let radial = |i| {
            let (s, c) = (TAU * ((x + i) % SLICES) as f32 / SLICES as f32).sin_cos();
            Vec3::new(s, 0., c)
        };
        let mut push = |p: Vec3, n: Vec3, u, v| vertices.push([p.x, p.y, p.z, n.x, n.y, n.z, u, v]);
        if shape != Primitive::Capsule {
            for sign in [-1., 1.] {
                if sign > 0. && shape == Primitive::Cone {
                    continue;
                }
                let n = Vec3::Y * sign;
                let [a, b] = if sign > 0. { [0, 1] } else { [1, 0] };
                for offset in [Vec3::ZERO, radial(a) * 0.5, radial(b) * 0.5] {
                    push(n * 0.5 + offset, n, offset.x + 0.5, offset.z + 0.5);
                }
            }
        }
        for band in 0..bands {
            let sample = |i, j| {
                let k = band + j;
                let r = radial(i);
                match shape {
                    Primitive::Cylinder => (r * 0.5 + Vec3::Y * (k as f32 - 0.5), r),
                    Primitive::Cone => (
                        if k == 0 {
                            r * 0.5 - Vec3::Y * 0.5
                        } else {
                            Vec3::Y * 0.5
                        },
                        (r + Vec3::Y * 0.5).normalize(),
                    ),
                    Primitive::Capsule => {
                        let top = k > STACKS / 2;
                        let lat = (k - u32::from(top)) as f32 / STACKS as f32 - 0.5;
                        let (s, c) = (PI * lat).sin_cos();
                        let n = r * c.max(0.) + Vec3::Y * s;
                        (n * 0.25 + Vec3::Y * if top { 0.25 } else { -0.25 }, n)
                    }
                    _ => unreachable!(),
                }
            };
            for tri in [[(0, 0), (1, 0), (0, 1)], [(0, 1), (1, 0), (1, 1)]] {
                // A pole or cone tip needs only one triangle per slice.
                if (tri[0].1 == 0 && band == 0 && shape == Primitive::Capsule)
                    || (tri[0].1 == 1 && band + 1 == bands && shape != Primitive::Cylinder)
                {
                    continue;
                }
                for (i, j) in tri {
                    let (p, n) = sample(i, j);
                    push(p, n, (x + i) as f32 / SLICES as f32, 0.5 - p.y);
                }
            }
        }
    }
}

#[test]
fn round_triangles_are_outward_non_degenerate_and_uv_mapped() {
    let (verts, ranges) = geometry();
    for shape in [Primitive::Cone, Primitive::Capsule, Primitive::Cylinder] {
        let range = ranges[shape as usize].clone();
        for tri in verts[range.start as usize..range.end as usize]
            .as_chunks::<3>()
            .0
        {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_slice(&tri[i]));
            let cross = (b - a).cross(c - a);
            for v in tri {
                let normal = Vec3::from_slice(&v[3..]);
                assert!(
                    normal.is_normalized() && cross.dot(normal) > 0.,
                    "{shape:?} {tri:?}"
                );
                assert!(v[6..].iter().all(|t| (0.0..=1.0).contains(t)));
            }
        }
    }
}
