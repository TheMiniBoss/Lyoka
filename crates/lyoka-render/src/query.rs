//! CPU queries on the same triangles used by the renderer.
use crate::{Frame, Mat4, Vec3, mesh};
use lyoka_assets::Vertex;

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

impl Bounds {
    fn intersects(&self, origin: Vec3, dir: Vec3, limit: f32) -> bool {
        let (mut near, mut far) = (0_f32, limit);
        for axis in 0..3 {
            if dir[axis] == 0. {
                if origin[axis] < self.min[axis] || origin[axis] > self.max[axis] {
                    return false;
                }
                continue;
            }
            let a = (self.min[axis] - origin[axis]) / dir[axis];
            let b = (self.max[axis] - origin[axis]) / dir[axis];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return false;
            }
        }
        true
    }
}

type Primitives = (Vec<Vertex>, crate::mesh::DrawRanges);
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
        self.validate_camera()?;
        if let Some(height) = self.orthographic_height {
            let origin = self.camera.transform_point3(Vec3::new(
                (x - 0.5) * height * aspect,
                (0.5 - y) * height,
                0.,
            ));
            return Ok((
                origin,
                self.camera
                    .transform_vector3(Vec3::NEG_Z)
                    .try_normalize()
                    .ok_or("invalid camera")?,
            ));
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

    /// Map a point in front of the camera to normalized viewport x/y and positive
    /// camera-space depth. Off-screen coordinates are allowed.
    pub fn project(&self, point: Vec3, aspect: f32) -> Option<Vec3> {
        if self.camera.determinant() == 0. || !aspect.is_finite() || aspect <= 0. {
            return None;
        }
        let local = self.camera.inverse().transform_point3(point);
        if local.z >= 0. {
            return None;
        }
        let height = self
            .orthographic_height
            .unwrap_or_else(|| -2. * local.z * (self.fov * 0.5).tan());
        let screen = Vec3::new(
            0.5 + local.x / (height * aspect),
            0.5 - local.y / height,
            -local.z,
        );
        screen.is_finite().then_some(screen)
    }

    /// Reverse projection using positive camera-space depth, including off-screen points.
    pub fn unproject(&self, screen: Vec3, aspect: f32) -> Option<Vec3> {
        if screen.z <= 0. || !aspect.is_finite() || aspect <= 0. || self.camera.determinant() == 0.
        {
            return None;
        }
        let height = self
            .orthographic_height
            .unwrap_or_else(|| 2. * screen.z * (self.fov * 0.5).tan());
        let point = self.camera.transform_point3(Vec3::new(
            (screen.x - 0.5) * height * aspect,
            (0.5 - screen.y) * height,
            -screen.z,
        ));
        point.is_finite().then_some(point)
    }

    /// Select the closest triangle inside the camera's near and far planes.
    pub fn pick(&self, x: f32, y: f32, aspect: f32) -> Result<Option<Hit>, String> {
        self.pick_where(x, y, aspect, |_| true)
    }

    /// Pick only geometry accepted by the predicate, before testing triangles.
    pub fn pick_where(
        &self,
        x: f32,
        y: f32,
        aspect: f32,
        accept: impl FnMut(Geometry) -> bool,
    ) -> Result<Option<Hit>, String> {
        let (origin, dir) = self.camera_ray(x, y, aspect)?;
        let edge = |depth| {
            self.unproject(Vec3::new(x, y, depth), aspect)
                .ok_or("invalid camera")
        };
        let near = edge(self.near_clip)?;
        let far = edge(self.far_clip)?;
        Ok(self
            .raycast_where(near, dir, near.distance(far), accept)?
            .into_iter()
            .next()
            .map(|mut hit| {
                hit.distance += near.distance(origin);
                hit
            }))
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
        self.raycast_where(origin, direction, limit, |_| true)
    }

    /// Cast a ray while skipping excluded instances before geometry testing.
    pub fn raycast_where(
        &self,
        origin: Vec3,
        direction: Vec3,
        limit: f32,
        mut accept: impl FnMut(Geometry) -> bool,
    ) -> Result<Vec<Hit>, String> {
        if !origin.is_finite() || !limit.is_finite() || limit <= 0. {
            return Err("expected finite origin and positive finite distance".into());
        }
        let dir = direction
            .try_normalize()
            .ok_or("expected nonzero finite direction")?;
        let mut hits = Vec::new();
        for (geometry, world, vertices) in self.geometry_iter() {
            if !accept(geometry) {
                continue;
            }
            // Unit shapes have a tight conservative box even under parent shear.
            if matches!(geometry, Geometry::Object(_)) {
                let half = (world.x_axis.truncate().abs()
                    + world.y_axis.truncate().abs()
                    + world.z_axis.truncate().abs())
                    * 0.5;
                let center = world.w_axis.truncate();
                if !(Bounds {
                    min: center - half,
                    max: center + half,
                })
                .intersects(origin, dir, limit)
                {
                    continue;
                }
            }
            let material = match geometry {
                Geometry::Object(i) => self.materials.get(&i),
                Geometry::Mesh(i) => Some(&self.meshes[i].material),
            };
            let mut nearest = None;
            let mut distance = limit;
            for tri in vertices.as_chunks::<3>().0 {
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
                let uv = [uv(6), uv(7)];
                if material.is_some_and(|m| !covered(m, uv)) {
                    continue;
                }
                nearest = Some(Hit {
                    geometry,
                    distance: t,
                    position: origin + dir * t,
                    normal: normal * det.signum(),
                    uv,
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

#[test]
fn projection_round_trip_and_clipping() {
    use crate::{Object, Primitive};
    let mut frame = Frame {
        camera: Mat4::from_translation(Vec3::X) * Mat4::from_rotation_y(0.5),
        ..Default::default()
    };
    let viewport = Vec3::new(0.75, 0.2, 3.);
    let point = frame.unproject(viewport, 1.6).unwrap();
    assert!(
        frame
            .project(point, 1.6)
            .unwrap()
            .abs_diff_eq(viewport, 1e-5)
    );
    assert!(
        frame
            .project(frame.camera.transform_point3(Vec3::Z), 1.)
            .is_none()
    );
    for depth in [0.01, 2., 1200.] {
        frame.objects.push(Object {
            shape: Primitive::Cube,
            world: frame.camera
                * Mat4::from_translation(Vec3::NEG_Z * depth)
                * Mat4::from_scale(Vec3::splat(0.01)),
            color: Vec3::ONE,
        });
    }
    let hit = frame.pick(0.5, 0.5, 1.6).unwrap().unwrap();
    assert_eq!(hit.geometry, Geometry::Object(1));
    assert!((hit.distance - 1.995).abs() < 0.0001);
    assert!(frame.pick(0.9, 0.9, 1.6).unwrap().is_none());
}

#[test]
fn parallel_rays_and_custom_clip_planes() {
    use crate::{Object, Primitive};
    let mut frame = Frame {
        camera: Mat4::IDENTITY,
        orthographic_height: Some(4.),
        near_clip: 1.,
        far_clip: 6.,
        ..Default::default()
    };
    let viewport = Vec3::new(0.75, 0.5, 4.);
    let point = frame.unproject(viewport, 2.).unwrap();
    assert_eq!(point, Vec3::new(2., 0., -4.));
    assert_eq!(frame.project(point, 2.), Some(viewport));
    let (a, d) = frame.camera_ray(0.75, 0.5, 2.).unwrap();
    assert_eq!(a, Vec3::X * 2.);
    assert_eq!(d, frame.camera_ray(0., 0., 2.).unwrap().1);
    for depth in [0.2, 4., 8.] {
        frame.objects.push(Object {
            shape: Primitive::Cube,
            world: Mat4::from_translation(Vec3::new(2., 0., -depth)),
            color: Vec3::ONE,
        });
    }
    let hit = frame.pick(0.75, 0.5, 2.).unwrap().unwrap();
    assert_eq!(hit.geometry, Geometry::Object(1));
    assert_eq!(hit.distance, 3.5);
    assert!(frame.buffers(800, 400).is_ok());
}

// Match preview.wgsl's bilinear repeat sampler, including the half-texel
// offset at UV boundaries. Alpha is linear even when RGB is sRGB.
fn covered(mat: &lyoka_assets::Material, [u, v]: [f32; 2]) -> bool {
    let passes = |alpha: f32| alpha >= mat.opacity_threshold && (!mat.transparent || alpha > 0.);
    if !mat.transparent && mat.opacity_threshold == 0. {
        return true;
    }
    let Some(map) = &mat.albedo else {
        return passes(mat.opacity);
    };
    let (w, h) = map.dimensions();
    if w == 0 || h == 0 {
        return false;
    }
    let axis = |uv: f32, n: u32| {
        let p = ((uv - uv.floor()) + 1.) * n as f32 - 0.5;
        let i = p as u32 % n;
        (i, (i + 1) % n, p.fract())
    };
    let (x, x1, tx) = axis(u, w);
    let (y, y1, ty) = axis(v, h);
    let alpha = |x, y| f32::from(map.get_pixel(x, y)[3]) / 255.;
    let row = |j| alpha(x, j) * (1. - tx) + alpha(x1, j) * tx;
    passes((row(y) * (1. - ty) + row(y1) * ty) * mat.opacity)
}

#[test]
fn picking_through_a_mask_uses_filtered_alpha_and_inclusive_threshold() {
    use crate::{Material, Object, Primitive};
    let mut scene = Frame::default();
    for z in [0., -1.] {
        scene.objects.push(Object {
            shape: Primitive::Plane,
            world: Mat4::from_translation(Vec3::Y * z),
            color: Vec3::ONE,
        });
    }
    let map =
        lyoka_assets::RgbaImage::from_raw(2, 1, vec![255, 255, 255, 0, 0, 0, 0, 255]).unwrap();
    let mut mat = Material {
        albedo: Some(map.into()),
        opacity: 0.5,
        opacity_threshold: 0.25,
        ..Default::default()
    };
    assert!(covered(&mat, [0., -0.5]));
    assert!(covered(&mat, [-0.25, 0.]));
    assert!(!covered(&mat, [1.25, 0.]));
    mat.opacity_threshold = 0.;
    assert!(covered(&mat, [0.25, 0.5]));
    mat.transparent = true;
    assert!(!covered(&mat, [0.25, 0.5]));
    assert!(covered(&mat, [0.75, 0.5]));
    mat.transparent = false;
    mat.opacity_threshold = 0.25;
    scene.materials.insert(0, mat);
    let hit = |x| {
        scene
            .raycast(Vec3::new(x, 1., 0.), Vec3::NEG_Y, 3.)
            .unwrap()[0]
            .geometry
    };
    assert_eq!(hit(-0.25), Geometry::Object(1));
    assert_eq!(hit(0.), Geometry::Object(0));
    assert_eq!(hit(0.25), Geometry::Object(0));
}
