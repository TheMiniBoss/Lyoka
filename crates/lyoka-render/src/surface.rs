use crate::{Frame, Mat4, Vec3, inverse};
use lyoka_assets::{Material, RgbaImage};
use std::{collections::HashMap, sync::Arc};

// Stride in 32-bit words. Keep aligned with Object in preview.wgsl.
pub(super) const OBJECT_WORDS: usize = 52;

pub struct Surfaces {
    pub data: Vec<f32>,
    pub pixels: Vec<u32>,
    offsets: HashMap<*const RgbaImage, u32>,
}
impl Surfaces {
    fn map(&mut self, texture: &Option<Arc<RgbaImage>>) -> Result<u32, String> {
        let Some(image) = texture else { return Ok(0) };
        let key = Arc::as_ptr(image);
        if let Some(offset) = self.offsets.get(&key) {
            return Ok(*offset);
        }
        if image.width() == 0
            || image.height() == 0
            || self.pixels.len() + image.as_raw().len() / 4 + 2 > 32 * 1024 * 1024
        {
            return Err("invalid or oversized texture set".into());
        }
        let offset = self.pixels.len() as u32;
        self.offsets.insert(key, offset);
        self.pixels.extend([image.width(), image.height()]);
        self.pixels.extend(
            image
                .as_raw()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| u32::from_le_bytes(*p)),
        );
        Ok(offset)
    }
    fn push(&mut self, world: Mat4, color: Vec3, material: &Material) -> Result<(), String> {
        if !color.is_finite() {
            return Err("invalid object color".into());
        }
        let base = self.map(&material.albedo)?;
        let orm = self.map(&material.orm)?;
        let normal = self.map(&material.normal)?;
        let emission = material.emissive * material.emissive_intensity;
        if !emission.is_finite()
            || emission.min_element() < 0.
            || !(0. ..=1.).contains(&material.opacity)
            || !material.opacity_threshold.is_finite()
            || material.opacity_threshold < 0.
            || !material.normal_scale.is_finite()
            || !(0. ..=1.).contains(&material.occlusion_strength)
        {
            return Err("invalid surface parameters".into());
        }
        let emissive_map = self.map(&material.emissive_map)?;
        let occlusion = self.map(&material.occlusion)?;
        self.data.extend(world.to_cols_array());
        self.data.extend(inverse(world)?.to_cols_array());
        self.data.extend(color.extend(material.metallic).to_array());
        self.data.extend([
            material.roughness,
            f32::from_bits(base),
            f32::from_bits(orm),
            f32::from_bits(normal),
        ]);
        self.data
            .extend(emission.extend(u8::from(material.unlit) as f32).to_array());
        self.data.extend([
            f32::from_bits(emissive_map),
            f32::from_bits(occlusion),
            material.occlusion_strength,
            material.normal_scale,
            material.opacity,
            material.opacity_threshold,
            u8::from(material.transparent) as f32,
            0.,
        ]);
        debug_assert!(self.data.len().is_multiple_of(OBJECT_WORDS));
        Ok(())
    }
    pub fn new(frame: &Frame) -> Result<Self, String> {
        let mut out = Self {
            data: Vec::new(),
            pixels: vec![0],
            offsets: HashMap::new(),
        };
        for (i, obj) in frame.objects.iter().enumerate() {
            let mat = frame.materials.get(&i);
            out.push(
                obj.world,
                mat.map_or(obj.color, |m| m.color),
                mat.unwrap_or(&Material::default()),
            )?;
        }
        for mesh in &frame.meshes {
            if mesh.vertices.is_empty() || !mesh.vertices.len().is_multiple_of(3) {
                return Err("expected complete triangles".into());
            }
            out.push(mesh.world, mesh.material.color, &mesh.material)?;
        }
        Ok(out)
    }
}

#[test]
fn shared_maps_and_per_instance_parameters_survive_batching() {
    use crate::{Object, Primitive};
    let mut frame = Frame::default();
    let map = Arc::new(RgbaImage::new(2, 2));
    for shape in [Primitive::Plane, Primitive::Cube] {
        frame.objects.push(Object {
            shape,
            world: Mat4::IDENTITY,
            color: Vec3::ONE,
        });
    }
    frame.materials.insert(
        0,
        Material {
            emissive: Vec3::Y,
            emissive_intensity: 4.,
            emissive_map: Some(map.clone()),
            occlusion: Some(map),
            opacity: 0.6,
            opacity_threshold: 0.3,
            normal_scale: 0.5,
            occlusion_strength: 0.75,
            ..Default::default()
        },
    );
    frame.materials.insert(
        1,
        Material {
            unlit: true,
            ..Default::default()
        },
    );
    let mut s = Surfaces::new(&frame).unwrap();
    assert_eq!(s.pixels.len(), 7);
    crate::batch::pack(&frame, Mat4::IDENTITY, &mut s.data);
    assert_eq!(s.data.len(), 2 * OBJECT_WORDS);
    assert_eq!(&s.data[40..44], &[0., 0., 0., 1.]);
    let second = &s.data[OBJECT_WORDS..];
    assert_eq!(&second[40..44], &[0., 4., 0., 0.]);
    assert_eq!(second[44].to_bits(), 1);
    assert_eq!(second[45].to_bits(), 1);
    assert_eq!(&second[46..50], &[0.75, 0.5, 0.6, 0.3]);
}
