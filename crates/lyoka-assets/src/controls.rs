//! Per-node glTF morph controls and the optional mesh.extras.targetNames convention.
use crate::{Model, Result};
use std::sync::Arc;

/// One morphable node in the selected scene.
pub struct BlendShapeSet {
    /// Original glTF node index.
    pub node: usize,
    /// Optional node label.
    pub name: Option<String>,
    /// Optional target labels in glTF order.
    pub targets: Arc<[Option<String>]>,
}

/// A single weight applied after animation, before skinning.
pub struct BlendShapeOverride {
    /// Unique morphable node name or # followed by its glTF node index.
    pub node: String,
    /// Unique target name or # followed by its zero-based index.
    pub target: String,
    /// Finite value, including negative values and overshoot.
    pub weight: f32,
}

pub(crate) fn labels(mesh: &gltf::Mesh<'_>, count: usize) -> Arc<[Option<String>]> {
    let extra = mesh
        .extras()
        .as_ref()
        .and_then(|raw| gltf::json::deserialize::from_str::<gltf::json::Value>(raw.get()).ok());
    let names = extra
        .as_ref()
        .and_then(|v| v.get("targetNames")?.as_array())
        .filter(|v| v.len() == count);
    (0..count)
        .map(|i| {
            names
                .and_then(|v| v[i].as_str())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        })
        .collect()
}

fn select<'a>(
    key: &str,
    choices: impl Iterator<Item = (usize, Option<&'a str>)>,
    kind: &str,
) -> Result<usize> {
    let mut matched = choices.filter(|(index, name)| {
        if let Some(raw) = key.strip_prefix('#') {
            raw.parse::<usize>() == Ok(*index)
        } else {
            *name == Some(key) && !key.trim().is_empty()
        }
    });
    let (index, _) = matched
        .next()
        .ok_or_else(|| format!("unknown blend shape {kind}: {key}"))?;
    if matched.next().is_some() {
        return Err(format!("ambiguous blend shape {kind}: {key}, use #index"));
    }
    Ok(index)
}

impl Model {
    /// Discover available controls without sampling an animation.
    pub fn blend_shape_sets(&self) -> &[BlendShapeSet] {
        &self.sets
    }

    pub(crate) fn resolve_shape(
        &self,
        control: &BlendShapeOverride,
    ) -> Result<(usize, usize, usize)> {
        if !control.weight.is_finite() {
            return Err("invalid blend shape weight".into());
        }
        let node = select(
            &control.node,
            self.sets.iter().map(|s| (s.node, s.name.as_deref())),
            "node",
        )?;
        let set = self.sets.iter().find(|s| s.node == node).unwrap();
        let target = select(
            &control.target,
            set.targets.iter().map(Option::as_deref).enumerate(),
            "target",
        )?;
        Ok((node, target, set.targets.len()))
    }
}
