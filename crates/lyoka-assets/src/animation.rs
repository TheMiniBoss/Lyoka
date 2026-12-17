use crate::{Mesh, Model, Result};
use glam::{Mat4, Quat, Vec3};
use gltf::animation::{Interpolation, util::ReadOutputs};

impl Model {
    /// Named clips in declaration order. Empty names can be selected by index.
    pub fn clip_names(&self) -> Vec<&str> {
        self.document
            .animations()
            .map(|a| a.name().unwrap_or(""))
            .collect()
    }
    /// Evaluate a looping clip and skin the selected scene at the given time.
    pub fn sample(&self, world: Mat4, clip: Option<&str>, time: f32) -> Result<Vec<Mesh>> {
        let read = |b: gltf::Buffer<'_>| Some(self.buffers[b.index()].as_slice());
        let nodes: Vec<_> = self.document.nodes().collect();
        let mut local: Vec<_> = nodes
            .iter()
            .map(|n| Mat4::from_cols_array_2d(&n.transform().matrix()))
            .collect();
        if let Some(key) = clip {
            let animation = self
                .document
                .animations()
                .find(|a| a.name() == Some(key) || key.parse::<usize>() == Ok(a.index()))
                .ok_or_else(|| format!("unknown animation {key}"))?;
            let mut duration = 0_f32;
            for channel in animation.channels() {
                let times = channel
                    .reader(read)
                    .read_inputs()
                    .ok_or("missing animation inputs")?;
                duration = duration.max(times.last().ok_or("empty animation")?);
            }
            let t = if duration > 0. {
                time.rem_euclid(duration)
            } else {
                0.
            };
            for channel in animation.channels() {
                let reader = channel.reader(read);
                let keys: Vec<f32> = reader.read_inputs().ok_or("missing keyframes")?.collect();
                if keys.is_empty() || keys.windows(2).any(|p| p[1] <= p[0]) {
                    return Err("invalid keyframe times".into());
                }
                let i = keys.partition_point(|&v| v <= t).saturating_sub(1);
                let j = (i + 1).min(keys.len() - 1);
                let f = match channel.sampler().interpolation() {
                    Interpolation::CubicSpline => {
                        return Err("cubic spline clips are not supported".into());
                    }
                    Interpolation::Linear if i != j => {
                        ((t - keys[i]) / (keys[j] - keys[i])).clamp(0., 1.)
                    }
                    _ => 0.,
                };
                let idx = channel.target().node().index();
                let (mut scale, mut rotation, mut pos) = local[idx].to_scale_rotation_translation();
                let pair = |v: Vec<[f32; 3]>| -> Result<Vec3> {
                    if v.len() != keys.len() {
                        return Err("key count mismatch".into());
                    }
                    Ok(Vec3::from(v[i]).lerp(Vec3::from(v[j]), f))
                };
                match reader.read_outputs().ok_or("missing animation outputs")? {
                    ReadOutputs::Translations(v) => pos = pair(v.collect())?,
                    ReadOutputs::Scales(v) => scale = pair(v.collect())?,
                    ReadOutputs::Rotations(v) => {
                        let q: Vec<_> = v
                            .into_f32()
                            .map(|a| Quat::from_array(a).normalize())
                            .collect();
                        if q.len() != keys.len() {
                            return Err("rotation count mismatch".into());
                        }
                        rotation = q[i].slerp(q[j], f).normalize();
                    }
                    _ => return Err("morph weights are not supported".into()),
                }
                local[idx] = Mat4::from_scale_rotation_translation(scale, rotation, pos);
            }
        }
        let mut pose = vec![Mat4::IDENTITY; nodes.len()];
        for &(idx, parent) in &self.order {
            pose[idx] = parent.map_or(Mat4::IDENTITY, |p| pose[p]) * local[idx];
        }
        let mut result = Vec::new();
        for part in &self.parts {
            let mut mesh = part.mesh.clone();
            mesh.world = world * pose[part.node];
            if let Some(skin) = nodes[part.node].skin() {
                let bind = skin
                    .reader(read)
                    .read_inverse_bind_matrices()
                    .map(|m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect::<Vec<_>>());
                let palette: Vec<_> = skin
                    .joints()
                    .enumerate()
                    .map(|(i, joint)| {
                        let inv = match &bind {
                            Some(m) => *m.get(i).ok_or("missing bind matrix")?,
                            None => Mat4::IDENTITY,
                        };
                        Ok(pose[joint.index()] * inv)
                    })
                    .collect::<Result<_>>()?;
                if mesh.vertices.len() != part.weights.len() {
                    return Err("missing joint weights".into());
                }
                let mut vertices = mesh.vertices.to_vec();
                for (vertex, (joints, weights)) in vertices.iter_mut().zip(&part.weights) {
                    let mut skin = Mat4::ZERO;
                    let mut total = 0.;
                    for (&joint, &weight) in joints.iter().zip(weights) {
                        if weight > 0. {
                            skin += *palette
                                .get(joint as usize)
                                .ok_or("joint index out of bounds")?
                                * weight;
                            total += weight;
                        }
                    }
                    if total <= 0. {
                        return Err("empty skin influence".into());
                    }
                    skin *= 1. / total;
                    let p = skin.transform_point3(Vec3::from_slice(vertex));
                    let n = skin
                        .inverse()
                        .transpose()
                        .transform_vector3(Vec3::from_slice(&vertex[3..]))
                        .normalize_or_zero();
                    if !p.is_finite() || n == Vec3::ZERO {
                        return Err("invalid skin transform".into());
                    }
                    vertex[..3].copy_from_slice(&p.to_array());
                    vertex[3..6].copy_from_slice(&n.to_array());
                }
                mesh.vertices = vertices.into();
                mesh.world = world;
            }
            result.push(mesh);
        }
        Ok(result)
    }
}
