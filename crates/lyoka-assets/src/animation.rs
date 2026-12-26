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
        self.sample_with_weights(world, clip, time, None)
    }

    /// Override animated and default weights for all morphable nodes in target order.
    /// Each such node must have exactly the supplied number of targets.
    pub fn sample_with_weights(
        &self,
        world: Mat4,
        clip: Option<&str>,
        time: f32,
        weights: Option<&[f32]>,
    ) -> Result<Vec<Mesh>> {
        if !time.is_finite() {
            return Err("non-finite clip time".into());
        }
        if weights.is_some() && self.parts.iter().all(|p| p.shapes.is_none()) {
            return Err("model has no blend shapes".into());
        }
        let read = |b: gltf::Buffer<'_>| Some(self.buffers[b.index()].as_slice());
        let nodes: Vec<_> = self.document.nodes().collect();
        let mut animated = vec![None; nodes.len()];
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
                if keys.is_empty()
                    || keys.iter().any(|k| !k.is_finite() || *k < 0.)
                    || keys.windows(2).any(|p| p[1] <= p[0])
                {
                    return Err("invalid keyframe times".into());
                }
                let mode = channel.sampler().interpolation();
                let idx = channel.target().node().index();
                let outputs = reader.read_outputs().ok_or("missing animation outputs")?;
                let (mut scale, mut rotation, mut pos) = local[idx].to_scale_rotation_translation();
                let sample = |values: Vec<f32>, width, rotation| {
                    curve(&keys, t, mode, &values, width, rotation)
                };
                match outputs {
                    ReadOutputs::Translations(v) => {
                        pos = Vec3::from_slice(&sample(v.flatten().collect(), 3, false)?)
                    }
                    ReadOutputs::Scales(v) => {
                        scale = Vec3::from_slice(&sample(v.flatten().collect(), 3, false)?)
                    }
                    ReadOutputs::Rotations(v) => {
                        rotation =
                            Quat::from_slice(&sample(v.into_f32().flatten().collect(), 4, true)?)
                                .normalize();
                        if !rotation.is_finite() {
                            return Err("invalid animated rotation".into());
                        }
                    }
                    ReadOutputs::MorphTargetWeights(v) => {
                        let width = nodes[idx]
                            .mesh()
                            .and_then(|m| m.primitives().next())
                            .map_or(0, |p| p.morph_targets().len());
                        animated[idx] = Some(sample(v.into_f32().collect(), width, false)?);
                        continue;
                    }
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
            if let Some(shapes) = &part.shapes
                && let Some(values) = weights.or(animated[part.node].as_deref())
            {
                mesh.vertices = shapes.apply(values)?;
            }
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
                let vertices = std::sync::Arc::make_mut(&mut mesh.vertices);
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
                mesh.world = world;
            }
            result.push(mesh);
        }
        Ok(result)
    }
}

// glTF cubic keys store incoming derivative, value and outgoing derivative.
// Derivatives are per second, so convert them to the interval's time scale.
fn curve(
    keys: &[f32],
    t: f32,
    mode: Interpolation,
    values: &[f32],
    width: usize,
    rotation: bool,
) -> Result<Vec<f32>> {
    let cubic = mode == Interpolation::CubicSpline;
    let stride = if cubic { 3 * width } else { width };
    if width == 0 || keys.len().checked_mul(stride) != Some(values.len()) {
        return Err("animation output count mismatch".into());
    }
    let i = keys.partition_point(|&v| v <= t).saturating_sub(1);
    let j = (i + 1).min(keys.len() - 1);
    let dt = keys[j] - keys[i];
    let f = if i == j || mode == Interpolation::Step {
        0.
    } else {
        ((t - keys[i]) / dt).clamp(0., 1.)
    };
    let a = i * stride + if cubic { width } else { 0 };
    let b = j * stride + if cubic { width } else { 0 };
    if rotation && !cubic {
        let q = |offset| Quat::from_slice(&values[offset..]).normalize();
        return Ok(q(a).slerp(q(b), f).to_array().to_vec());
    }
    (0..width)
        .map(|k| {
            let p = values[a + k];
            let q = values[b + k];
            let v = if cubic {
                let g = 1. - f;
                g * g * (1. + 2. * f) * p
                    + f * f * (3. - 2. * f) * q
                    + dt * f * g * (g * values[a + width + k] - f * values[b - width + k])
            } else {
                p * (1. - f) + q * f
            };
            if v.is_finite() {
                Ok(v)
            } else {
                Err("non-finite animation output".into())
            }
        })
        .collect()
}

#[test]
fn cubic_derivatives_use_key_duration_and_hold_endpoints() {
    let sample = |t| {
        curve(
            &[1., 3.],
            t,
            Interpolation::CubicSpline,
            &[0., 0., 2., 0., 1., 0.],
            1,
            false,
        )
        .unwrap()[0]
    };
    assert_eq!(sample(0.), 0.);
    assert_eq!(sample(2.), 1.);
    assert_eq!(sample(4.), 1.);
    assert!(
        curve(
            &[0., 1.],
            0.,
            Interpolation::CubicSpline,
            &[1., 2.],
            1,
            false
        )
        .is_err()
    );
}
