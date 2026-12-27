use crate::{Mesh, Model, Result, playback::Blend};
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
        if let Some(key) = clip {
            let mut player = self.play(key, crate::ClipMode::Loop)?;
            if player.duration() > 0. {
                player.seek(f64::from(time.rem_euclid(player.duration() as f32)))?;
            }
            return player.sample(world, weights);
        }
        self.sample_layers(world, &[], weights)
    }

    fn decode_pose(
        &self,
        nodes: &[gltf::Node<'_>],
        clip: &gltf::Animation<'_>,
        t: f32,
    ) -> Result<Vec<Pose>> {
        let read = |b: gltf::Buffer<'_>| Some(self.buffers[b.index()].as_slice());
        let mut next = vec![Pose::default(); nodes.len()];
        for channel in clip.channels() {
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
            let pose = &mut next[idx];
            let sample =
                |values: Vec<f32>, width, rotation| curve(&keys, t, mode, &values, width, rotation);
            match outputs {
                ReadOutputs::Translations(v) => {
                    pose.pos = Some(Vec3::from_slice(&sample(v.flatten().collect(), 3, false)?))
                }
                ReadOutputs::Scales(v) => {
                    pose.scale = Some(Vec3::from_slice(&sample(v.flatten().collect(), 3, false)?))
                }
                ReadOutputs::Rotations(v) => {
                    let rotation =
                        Quat::from_slice(&sample(v.into_f32().flatten().collect(), 4, true)?)
                            .normalize();
                    if !rotation.is_finite() {
                        return Err("invalid animated rotation".into());
                    }
                    pose.rotation = Some(rotation);
                }
                ReadOutputs::MorphTargetWeights(v) => {
                    let width = nodes[idx]
                        .mesh()
                        .and_then(|m| m.primitives().next())
                        .map_or(0, |p| p.morph_targets().len());
                    pose.weights = Some(sample(v.into_f32().collect(), width, false)?);
                }
            }
        }
        Ok(next)
    }

    /// Mix independently timed layers from this model, from bottom to top.
    /// Explicit blend shape weights override the result of all layers.
    pub fn sample_layers(
        &self,
        world: Mat4,
        layers: &[crate::ClipLayer<'_>],
        weights: Option<&[f32]>,
    ) -> Result<Vec<Mesh>> {
        self.sample_with_controls(world, layers, weights, &[])
    }

    /// Apply named controls on top of global weights, animation or asset defaults.
    pub fn sample_with_controls(
        &self,
        world: Mat4,
        layers: &[crate::ClipLayer<'_>],
        weights: Option<&[f32]>,
        controls: &[crate::BlendShapeOverride],
    ) -> Result<Vec<Mesh>> {
        if weights.is_some() && self.parts.iter().all(|p| p.shapes.is_none()) {
            return Err("model has no blend shapes".into());
        }
        let read = |b: gltf::Buffer<'_>| Some(self.buffers[b.index()].as_slice());
        let nodes: Vec<_> = self.document.nodes().collect();
        let mut mixed = vec![Pose::default(); nodes.len()];
        for layer in layers {
            if !std::ptr::eq(layer.model, self) {
                return Err("animation layer belongs to another model".into());
            }
            if layer.weight == 0. {
                continue;
            }
            let next = self.decode_pose(&nodes, &layer.clip, layer.time)?;
            if layer.weight == 1. && layer.blend == Blend::Replace && layer.mask.is_none() {
                mixed = next;
                continue;
            }
            let reference = match layer.blend {
                Blend::Additive(Some(time)) => Some(self.decode_pose(&nodes, &layer.clip, time)?),
                _ => None,
            };
            for (idx, (pose, other)) in mixed.iter_mut().zip(next).enumerate() {
                if layer.mask.as_ref().is_some_and(|mask| !mask[idx]) {
                    continue;
                }
                if matches!(layer.blend, Blend::Additive(_)) {
                    pose.add(
                        other,
                        &nodes[idx],
                        layer.weight,
                        reference.as_ref().map(|poses| &poses[idx]),
                    )?;
                } else {
                    pose.mix(
                        other,
                        &nodes[idx],
                        layer.weight,
                        layer.blend == Blend::Keyed,
                    )?;
                }
            }
        }
        let mut assigned = std::collections::HashSet::new();
        let mut edited = std::collections::HashMap::new();
        for control in controls {
            let (idx, target, count) = self.resolve_shape(control)?;
            if !assigned.insert((idx, target)) {
                return Err(format!(
                    "duplicate blend shape control on node #{idx}, target #{target}"
                ));
            }
            let values = edited.entry(idx).or_insert_with(|| {
                weights
                    .or(mixed[idx].weights.as_deref())
                    .or_else(|| nodes[idx].weights())
                    .or_else(|| nodes[idx].mesh().and_then(|m| m.weights()))
                    .map_or_else(|| vec![0.; count], |v| v.to_vec())
            });
            if values.len() != count || !values[target].is_finite() {
                return Err(format!("expected {count} finite blend shape weights"));
            }
            values[target] = control.weight;
        }
        let mut pose = vec![Mat4::IDENTITY; nodes.len()];
        for &(idx, parent) in &self.order {
            pose[idx] = parent.map_or(Mat4::IDENTITY, |p| pose[p]) * mixed[idx].matrix(&nodes[idx]);
        }
        let mut result = Vec::new();
        for part in &self.parts {
            let mut mesh = part.mesh.clone();
            mesh.world = world * pose[part.node];
            if let Some(shapes) = &part.shapes
                && let Some(values) = edited
                    .get(&part.node)
                    .map(Vec::as_slice)
                    .or(weights)
                    .or(mixed[part.node].weights.as_deref())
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

// Keep TRS channels separate until the hierarchy is resolved. In particular,
// never interpolate matrices or decompose a pose after an animated zero scale.
#[derive(Clone, Default)]
struct Pose {
    pos: Option<Vec3>,
    rotation: Option<Quat>,
    scale: Option<Vec3>,
    weights: Option<Vec<f32>>,
}

impl Pose {
    fn matrix(&self, node: &gltf::Node<'_>) -> Mat4 {
        if self.pos.is_none() && self.rotation.is_none() && self.scale.is_none() {
            return Mat4::from_cols_array_2d(&node.transform().matrix());
        }
        let (p, r, s) = node.transform().decomposed();
        Mat4::from_scale_rotation_translation(
            self.scale.unwrap_or(s.into()),
            self.rotation.unwrap_or(Quat::from_array(r)),
            self.pos.unwrap_or(p.into()),
        )
    }

    fn add(
        &mut self,
        other: Self,
        node: &gltf::Node<'_>,
        weight: f32,
        reference: Option<&Self>,
    ) -> Result<()> {
        let (p, r, s) = node.transform().decomposed();
        let vector = |current: &mut Option<Vec3>,
                      next: Option<Vec3>,
                      base: Vec3,
                      origin: Option<Vec3>|
         -> Result<()> {
            if let Some(value) = next {
                let v = current.unwrap_or(base) + (value - origin.unwrap_or(base)) * weight;
                if !v.is_finite() {
                    return Err("non-finite additive transform".into());
                }
                *current = Some(v);
            }
            Ok(())
        };
        vector(
            &mut self.pos,
            other.pos,
            p.into(),
            reference.and_then(|v| v.pos),
        )?;
        vector(
            &mut self.scale,
            other.scale,
            s.into(),
            reference.and_then(|v| v.scale),
        )?;
        if let Some(value) = other.rotation {
            let rest = Quat::from_array(r).normalize();
            let origin = reference.and_then(|v| v.rotation).unwrap_or(rest);
            let delta = (origin.conjugate() * value).normalize();
            let rotation =
                (self.rotation.unwrap_or(rest) * Quat::IDENTITY.slerp(delta, weight)).normalize();
            if !rotation.is_finite() {
                return Err("invalid additive rotation".into());
            }
            self.rotation = Some(rotation);
        }
        if let Some(values) = other.weights {
            let defaults = node
                .weights()
                .or_else(|| node.mesh().and_then(|m| m.weights()));
            let origin = reference.and_then(|v| v.weights.as_deref()).or(defaults);
            let current = self.weights.get_or_insert_with(|| {
                defaults.map_or_else(|| vec![0.; values.len()], |v| v.to_vec())
            });
            if current.len() != values.len() || origin.is_some_and(|w| w.len() != values.len()) {
                return Err("incompatible additive blend shape counts".into());
            }
            for (i, (a, b)) in current.iter_mut().zip(values).enumerate() {
                *a += (b - origin.map_or(0., |w| w[i])) * weight;
                if !a.is_finite() {
                    return Err("non-finite additive blend shape".into());
                }
            }
        }
        Ok(())
    }

    fn mix(
        &mut self,
        other: Self,
        node: &gltf::Node<'_>,
        weight: f32,
        partial: bool,
    ) -> Result<()> {
        let (p, r, s) = node.transform().decomposed();
        let vector = |current: &mut Option<Vec3>, next: Option<Vec3>, base: Vec3| {
            if next.is_some() || (!partial && current.is_some()) {
                *current = Some(current.unwrap_or(base).lerp(next.unwrap_or(base), weight));
            }
        };
        vector(&mut self.pos, other.pos, p.into());
        vector(&mut self.scale, other.scale, s.into());
        if other.rotation.is_some() || (!partial && self.rotation.is_some()) {
            let base = Quat::from_array(r).normalize();
            self.rotation = Some(
                self.rotation
                    .unwrap_or(base)
                    .slerp(other.rotation.unwrap_or(base), weight)
                    .normalize(),
            );
        }
        if other.weights.is_some() || (!partial && self.weights.is_some()) {
            let count = other
                .weights
                .as_ref()
                .or(self.weights.as_ref())
                .unwrap()
                .len();
            let defaults = node
                .weights()
                .or_else(|| node.mesh().and_then(|m| m.weights()));
            let base = || defaults.map_or_else(|| vec![0.; count], |v| v.to_vec());
            let from = self.weights.get_or_insert_with(base);
            let to = other.weights.unwrap_or_else(base);
            if from.len() != count || to.len() != count {
                return Err("incompatible blend shape counts".into());
            }
            for (a, b) in from.iter_mut().zip(to) {
                *a = *a * (1. - weight) + b * weight;
            }
        }
        Ok(())
    }
}
