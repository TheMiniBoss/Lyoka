//! glTF morph deltas are indexed by source vertex, before triangle expansion and skinning.
use crate::{Result, Vertex};
use glam::Vec3;
use std::sync::Arc;

struct Target {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
}

pub(crate) struct Shapes {
    base: Arc<[Vertex]>,
    indices: Vec<u32>,
    targets: Vec<Target>,
    flat: bool,
}

impl Shapes {
    pub fn read(
        primitive: &gltf::Primitive<'_>,
        buffers: &[Vec<u8>],
        base: Arc<[Vertex]>,
        indices: Vec<u32>,
        count: usize,
        flat: bool,
        budget: &mut usize,
    ) -> Result<Self> {
        for target in primitive.morph_targets() {
            for attr in [target.positions(), target.normals()].into_iter().flatten() {
                if attr.data_type() != gltf::accessor::DataType::F32
                    || attr.dimensions() != gltf::accessor::Dimensions::Vec3
                    || attr.count() != count
                {
                    return Err("expected one float VEC3 morph delta per source vertex".into());
                }
            }
        }
        let reader = primitive.reader(|b| Some(&buffers[b.index()]));
        let mut targets = Vec::new();
        let mut decode = |values: Option<gltf::accessor::Iter<'_, [f32; 3]>>| -> Result<Vec<Vec3>> {
            let Some(values) = values else {
                return Ok(Vec::new());
            };
            if values.len() != count {
                return Err("morph attribute count mismatch".into());
            }
            *budget = budget.checked_sub(count).ok_or("oversized morph data")?;
            values
                .map(|v| {
                    let v = Vec3::from_array(v);
                    if v.is_finite() {
                        Ok(v)
                    } else {
                        Err("non-finite morph delta".into())
                    }
                })
                .collect()
        };
        for (positions, normals, _) in reader.read_morph_targets() {
            if flat && normals.is_some() {
                return Err("morph normals need base normals".into());
            }
            targets.push(Target {
                positions: decode(positions)?,
                normals: decode(normals)?,
            });
        }
        Ok(Self {
            base,
            indices,
            targets,
            flat,
        })
    }

    pub fn apply(&self, weights: &[f32]) -> Result<Arc<[Vertex]>> {
        if weights.len() != self.targets.len() || !weights.iter().all(|w| w.is_finite()) {
            return Err(format!(
                "expected {} finite blend shape weights",
                self.targets.len()
            ));
        }
        if weights.iter().all(|w| *w == 0.) {
            return Ok(self.base.clone());
        }
        let mut out = self.base.to_vec();
        for (target, &weight) in self.targets.iter().zip(weights) {
            if weight == 0. {
                continue;
            }
            for (vertex, &idx) in out.iter_mut().zip(&self.indices) {
                for (offset, values) in [(0, &target.positions), (3, &target.normals)] {
                    if let Some(delta) = values.get(idx as usize) {
                        let dst = &mut vertex[offset..offset + 3];
                        let value = Vec3::from_slice(dst) + *delta * weight;
                        if !value.is_finite() {
                            return Err("non-finite morphed vertex".into());
                        }
                        dst.copy_from_slice(&value.to_array());
                    }
                }
            }
        }
        for tri in out.as_chunks_mut::<3>().0 {
            let face = if self.flat {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_slice(&tri[i]));
                (b - a).cross(c - a).try_normalize()
            } else {
                None
            };
            for vertex in tri {
                let n = face
                    .or_else(|| Vec3::from_slice(&vertex[3..]).try_normalize())
                    .unwrap_or(Vec3::Y);
                vertex[3..6].copy_from_slice(&n.to_array());
            }
        }
        Ok(out.into())
    }
}
