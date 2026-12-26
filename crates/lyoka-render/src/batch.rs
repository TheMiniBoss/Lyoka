//! Pack visible objects first within each shared geometry batch.
//! Shadow passes keep off-camera casters.
use crate::{Frame, Mat4, Primitive, Vec3};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Primitive(Primitive),
    Mesh(usize),
}
pub(super) struct Batch {
    pub shape: Shape,
    pub transparent: bool,
    pub first: u32,
    pub visible: u32,
    pub end: u32,
}
impl Batch {
    pub fn instances(&self, shadow: bool) -> Range<u32> {
        if shadow && self.transparent {
            return 0..0;
        }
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
    // Camera looks along -Z. Sort globally, including across shared meshes
    // and primitives. Keep culled entries in storage for all-culled frames.
    let view = frame.camera.inverse();
    let mut layers = Vec::new();
    let mut add = |g: &mut Group, id: usize, world: Mat4, transparent: bool| {
        let on_screen = visible(vp * world, g.lo, g.hi);
        if transparent {
            let center = world.transform_point3((g.lo + g.hi) * 0.5);
            layers.push((view.transform_point3(center).z, id, g.shape, on_screen));
        } else {
            g.ids.push((id, on_screen));
        }
    };
    let mut groups = Vec::new();
    for kind in Primitive::ALL {
        groups.push(Group {
            shape: Shape::Primitive(kind),
            lo: Vec3::splat(-0.5),
            hi: Vec3::splat(0.5),
            ids: Vec::new(),
        });
    }
    for (i, obj) in frame.objects.iter().enumerate() {
        let g = &mut groups[obj.shape as usize];
        add(
            g,
            i,
            obj.world,
            frame.materials.get(&i).is_some_and(|m| m.transparent),
        );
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
        add(
            g,
            frame.objects.len() + i,
            mesh.world,
            mesh.material.transparent,
        );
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
            transparent: false,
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
    layers.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, id, shape, on_screen) in layers {
        let stride = crate::surface::OBJECT_WORDS;
        data.extend_from_slice(&original[id * stride..(id + 1) * stride]);
        if on_screen {
            batches.push(Batch {
                shape,
                transparent: true,
                first: count,
                visible: count + 1,
                end: count + 1,
            });
        }
        count += 1;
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

#[test]
fn layers_sort_by_view_depth_across_meshes_without_casting_shadows() {
    use crate::{Material, Object};
    let mut scene = Frame::default();
    let layer = Material {
        transparent: true,
        opacity: 0.5,
        ..Default::default()
    };
    for (i, z) in [0.8, 0.2, 0.1, 0.3, 9.].into_iter().enumerate() {
        scene.objects.push(Object {
            shape: Primitive::Cube,
            world: Mat4::from_translation(Vec3::Z * z),
            color: Vec3::ONE,
        });
        if i != 2 && i != 3 {
            scene.materials.insert(i, layer.clone());
        }
    }
    let vertices = [[0., 0., 0.4, 0., 0., 1., 0., 0.]; 3];
    scene.meshes.push(lyoka_assets::Mesh {
        world: Mat4::IDENTITY,
        vertices: vertices.into(),
        material: layer,
    });
    assert_eq!(scene.draw_count(), 5);
    for (camera, depths) in [
        (Mat4::IDENTITY, [0.2, 0., 0.8]),
        (Mat4::from_rotation_y(std::f32::consts::PI), [0.8, 0., 0.2]),
    ] {
        scene.camera = camera;
        let mut data = crate::surface::Surfaces::new(&scene).unwrap().data;
        let batches = pack(&scene, Mat4::IDENTITY, &mut data);
        assert_eq!(batches.len(), 4);
        assert_eq!(batches[0].instances(true), 0..2);
        assert!(matches!(batches[2].shape, Shape::Mesh(0)));
        for (batch, z) in batches[1..].iter().zip(depths) {
            assert!(batch.instances(true).is_empty());
            let start = batch.first as usize * crate::surface::OBJECT_WORDS;
            assert_eq!(data[start + 14], z);
            assert_eq!(data[start + 50], 1.);
        }
    }
}
