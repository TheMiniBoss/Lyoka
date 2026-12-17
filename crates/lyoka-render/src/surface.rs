use crate::{Frame, Mat4, Vec3, inverse};
use lyoka_assets::{Material, RgbaImage};
use std::{collections::HashMap, sync::Arc};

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
        self.data.extend(world.to_cols_array());
        self.data.extend(inverse(world)?.to_cols_array());
        self.data.extend(color.extend(material.metallic).to_array());
        self.data.extend([
            material.roughness,
            f32::from_bits(base),
            f32::from_bits(orm),
            f32::from_bits(normal),
        ]);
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
