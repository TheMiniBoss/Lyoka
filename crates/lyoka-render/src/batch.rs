//! Pack visible objects first within each shared geometry batch.
//! Shadow passes keep off-camera casters.
use crate::{Frame, Mat4, Primitive, Vec3};
use std::collections::HashMap;
use std::ops::Range;

pub(super) enum Shape {
    Primitive(Primitive),
    Mesh(usize),
}
pub(super) struct Batch {
    pub shape: Shape,
    pub first: u32,
    pub visible: u32,
    pub end: u32,
}
impl Batch {
    pub fn instances(&self, shadow: bool) -> Range<u32> {
        self.first..if shadow { self.end } else { self.visible }
    }
}
fn visible(m: Mat4, min: Vec3, max: Vec3) -> bool {
    let center = (min + max) * 0.5;
    let extent = (max - min) * 0.5;
    let [x, y, z, w] = m.transpose().to_cols_array_2d().map(glam::Vec4::from_array);
    [w + x, w - x, w + y, w - y, z, w - z]
        .iter()
        .all(|p| p.dot(center.extend(1.)) + p.truncate().abs().dot(extent) >= 0.)
}

pub(super) fn pack(frame: &Frame, vp: Mat4, data: &mut Vec<f32>) -> Vec<Batch> {
    struct Group {
        shape: Shape,
        lo: Vec3,
        hi: Vec3,
        ids: Vec<(usize, bool)>,
    }
    let mut groups = Vec::new();
    for kind in [Primitive::Cube, Primitive::Sphere, Primitive::Plane] {
        groups.push(Group {
            shape: Shape::Primitive(kind),
            lo: Vec3::splat(-0.5),
            hi: Vec3::splat(0.5),
            ids: Vec::new(),
        });
    }
    for (i, obj) in frame.objects.iter().enumerate() {
        let g = &mut groups[obj.shape as usize];
        g.ids.push((i, visible(vp * obj.world, g.lo, g.hi)));
    }
    let mut indices = HashMap::new();
    for (i, mesh) in frame.meshes.iter().enumerate() {
        let idx = *indices.entry(mesh.vertices.as_ptr()).or_insert_with(|| {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for v in mesh.vertices.iter() {
                let p = Vec3::from_slice(v);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            groups.push(Group {
                shape: Shape::Mesh(i),
                lo,
                hi,
                ids: Vec::new(),
            });
            groups.len() - 1
        });
        let g = &mut groups[idx];
        g.ids.push((
            frame.objects.len() + i,
            visible(vp * mesh.world, g.lo, g.hi),
        ));
    }
    let original = std::mem::replace(data, Vec::with_capacity(data.len()));
    let mut batches = Vec::new();
    let mut count = 0;
    for group in groups {
        if group.ids.is_empty() {
            continue;
        }
        let mut batch = Batch {
            shape: group.shape,
            first: count,
            visible: count,
            end: count,
        };
        for visible in [true, false] {
            for &(id, on_screen) in &group.ids {
                if on_screen == visible {
                    let stride = crate::surface::OBJECT_WORDS;
                    data.extend_from_slice(&original[id * stride..(id + 1) * stride]);
                    count += 1;
                }
            }
            if visible {
                batch.visible = count;
            }
        }
        batch.end = count;
        batches.push(batch);
    }
    batches
}

#[test]
fn offscreen_caster_stays_in_shadow_pass() {
    let mut frame = Frame::default();
    for x in [9., 0., 0.4] {
        frame.objects.push(crate::Object {
            shape: Primitive::Cube,
            color: Vec3::ONE,
            world: Mat4::from_translation(Vec3::X * x),
        });
    }
    let mut data = crate::surface::Surfaces::new(&frame).unwrap().data;
    let batches = pack(&frame, Mat4::IDENTITY, &mut data);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].instances(false), 0..2);
    assert_eq!(batches[0].instances(true), 0..3);
    assert_eq!(data[12], 0.);
}
