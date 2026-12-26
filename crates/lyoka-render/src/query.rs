//! CPU queries on the same triangles used by the renderer.
use crate::{Frame, Mat4, Vec3, mesh};
use lyoka_assets::Vertex;
use std::ops::Range;
use std::sync::OnceLock;

/// Geometry index in a sampled frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geometry {
    /// Index in Frame::objects.
    Object(usize),
    /// Index in Frame::meshes.
    Mesh(usize),
}

/// Closest surface on one instance.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Sampled instance.
    pub geometry: Geometry,
    /// World distance in meters.
    pub distance: f32,
    /// World intersection.
    pub position: Vec3,
    /// Geometric normal facing the incoming ray.
    pub normal: Vec3,
    /// Interpolated texture coordinates.
    pub uv: [f32; 2],
}

/// World-axis-aligned bounding box.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// Lower corner.
    pub min: Vec3,
    /// Upper corner.
    pub max: Vec3,
}

type Primitives = (Vec<Vertex>, [Range<u32>; 3]);
static PRIMITIVES: OnceLock<Primitives> = OnceLock::new();

impl Frame {
    fn geometry_iter(&self) -> impl Iterator<Item = (Geometry, Mat4, &[Vertex])> {
        self.objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let (vertices, ranges) = PRIMITIVES.get_or_init(mesh::geometry);
                let range = &ranges[o.shape as usize];
                (
                    Geometry::Object(i),
                    o.world,
                    &vertices[range.start as usize..range.end as usize],
                )
            })
            .chain(
                self.meshes
                    .iter()
                    .enumerate()
                    .map(|(i, m)| (Geometry::Mesh(i), m.world, m.vertices.as_ref())),
            )
    }

    /// Build a world ray through normalized viewport coordinates, origin at top left.
    pub fn camera_ray(&self, x: f32, y: f32, aspect: f32) -> Result<(Vec3, Vec3), String> {
        if !(0. ..=1.).contains(&x)
            || !(0. ..=1.).contains(&y)
            || !aspect.is_finite()
            || aspect <= 0.
        {
            return Err(
                "expected normalized viewport coordinates and a positive aspect ratio".into(),
            );
        }
        let h = (self.fov * 0.5).tan();
        let dir = self.camera.transform_vector3(Vec3::new(
            (2. * x - 1.) * aspect * h,
            (1. - 2. * y) * h,
            -1.,
        ));
        Ok((
            self.camera.w_axis.truncate(),
            dir.try_normalize().ok_or("invalid camera")?,
        ))
    }

    /// Bounds of all submitted geometry, including off-screen instances.
    pub fn visual_bounds(&self) -> Option<Bounds> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for (_, world, vertices) in self.geometry_iter() {
            for v in vertices {
                let p = world.transform_point3(Vec3::from_slice(v));
                min = min.min(p);
                max = max.max(p);
            }
        }
        (min.is_finite() && max.is_finite()).then_some(Bounds { min, max })
    }

    /// Double-sided ray cast. Returns one hit per instance sorted nearest first.
    pub fn raycast(&self, origin: Vec3, direction: Vec3, limit: f32) -> Result<Vec<Hit>, String> {
        if !origin.is_finite() || !limit.is_finite() || limit <= 0. {
            return Err("expected finite origin and positive finite distance".into());
        }
        let dir = direction
            .try_normalize()
            .ok_or("expected nonzero finite direction")?;
        let mut hits = Vec::new();
        for (geometry, world, vertices) in self.geometry_iter() {
            let mut nearest = None;
            let mut distance = limit;
            for tri in vertices.chunks_exact(3) {
                let point = |i: usize| world.transform_point3(Vec3::from_slice(&tri[i]));
                let a = point(0);
                let ab = point(1) - a;
                let ac = point(2) - a;
                let p = dir.cross(ac);
                let det = ab.dot(p);
                if det.abs() <= f32::EPSILON * ab.length() * ac.length() {
                    continue;
                }
                let delta = origin - a;
                let u = delta.dot(p) / det;
                if !(0. ..=1.).contains(&u) {
                    continue;
                }
                let q = delta.cross(ab);
                let v = dir.dot(q) / det;
                if v < 0. || u + v > 1. {
                    continue;
                }
                let t = ac.dot(q) / det;
                if !(0. ..=distance).contains(&t) {
                    continue;
                }
                let Some(normal) = ab.cross(ac).try_normalize() else {
                    continue;
                };
                let uv = |k: usize| tri[0][k] * (1. - u - v) + tri[1][k] * u + tri[2][k] * v;
                nearest = Some(Hit {
                    geometry,
                    distance: t,
                    position: origin + dir * t,
                    normal: normal * det.signum(),
                    uv: [uv(6), uv(7)],
                });
                distance = t;
            }
            if let Some(hit) = nearest {
                hits.push(hit)
            }
        }
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        Ok(hits)
    }
}

#[test]
fn camera_pick_and_bounds() {
    use crate::{Object, Primitive};
    let mut frame = Frame {
        camera: Mat4::IDENTITY,
        ..Default::default()
    };
    for z in [-6., -3.] {
        frame.objects.push(Object {
            shape: Primitive::Cube,
            world: Mat4::from_translation(Vec3::Z * z),
            color: Vec3::ONE,
        });
    }
    let (origin, dir) = frame.camera_ray(0.5, 0.5, 1.5).unwrap();
    let hits = frame.raycast(origin, dir * 5., 10.).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].geometry, Geometry::Object(1));
    assert_eq!(hits[0].normal, Vec3::Z);
    assert_eq!(hits[0].distance, 2.5);
    assert_eq!(hits[0].uv, [0.5, 0.5]);
    assert_eq!(frame.visual_bounds().unwrap().min.z, -6.5);
    assert!(frame.raycast(origin, dir, 2.).unwrap().is_empty());
    assert!(frame.raycast(origin, Vec3::ZERO, 10.).is_err());
}
