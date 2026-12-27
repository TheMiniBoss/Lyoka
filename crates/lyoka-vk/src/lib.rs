//! Shared Lyoka declaration schema and scene builder.

pub mod catalog;

/// Native playback rate. Zero keeps a scene still without requesting frames.
/// Older scenes may specify preview, which no longer adds any UI.
pub fn playback_rate(args: &[(Option<String>, Value)]) -> Result<f32, String> {
    let mut autoplay = false;
    let mut speed = 1.0;
    for (i, (key, value)) in args.iter().enumerate() {
        if args[..i].iter().any(|(previous, _)| previous == key) {
            return Err("duplicate lyoka.Scene argument".into());
        }
        match (key.as_deref(), value) {
            (Some("selection" | "hoveredTarget"), Value::Text(_)) => (),
            (Some("selection" | "hoveredTarget"), _) => {
                return Err("pointer bindings require text state".into());
            }
            (Some("preview"), Value::Bool(_)) => (),
            (Some("preview"), _) => return Err("expected boolean preview".into()),
            (Some("autoplay"), Value::Bool(on)) => autoplay = *on,
            (Some("autoplay"), _) => return Err("expected boolean autoplay".into()),
            (Some("speed"), v) => {
                speed = number(v)
                    .filter(|n| (0.0..=4.0).contains(n))
                    .ok_or("expected speed between 0 and 4")?
            }
            _ => {
                return Err(
                    "lyoka.Scene accepts preview, autoplay, speed, selection and hoveredTarget"
                        .into(),
                );
            }
        }
    }
    Ok(if autoplay { speed } else { 0.0 })
}
#[cfg(test)]
mod tests;

use catalog::{COMMON, COMPONENTS, Kind};
use lyoka_core::{Entity, Quat, Scene, Transform, Vec3};
use std::collections::HashMap;
pub use veka_plugin::{ChildView, Value};

/// Reads the required positional node name.
pub fn name(view: &ChildView) -> Result<&str, String> {
    match view.args.first() {
        Some((None, Value::Text(name))) if !name.trim().is_empty() => Ok(name),
        _ => Err(format!(
            "{} expects a nonempty name as its first argument",
            view.name
        )),
    }
}

fn number(value: &Value) -> Option<f32> {
    value
        .as_number()
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
}

/// Read a finite three-component vector from a Veka value.
pub fn vector(value: &Value) -> Option<Vec3> {
    let Value::List(items) = value else {
        return None;
    };
    let [x, y, z] = items.as_slice() else {
        return None;
    };
    Some(Vec3::new(number(x)?, number(y)?, number(z)?))
}

fn validate(kind: Kind, value: &Value) -> bool {
    match kind {
        Kind::MorphWeight => number(value).is_some(),
        Kind::Weights => {
            matches!(value, Value::List(items) if !items.is_empty() && items.iter().all(|v| number(v).is_some()))
        }
        Kind::Text => value.as_str().is_some_and(|s| !s.trim().is_empty()),
        Kind::Flag => matches!(value, Value::Bool(_)),
        Kind::Vector => vector(value).is_some(),
        Kind::Size => {
            matches!(value, Value::List(items) if items.len() == 2 && items.iter().all(|v| number(v).is_some_and(|x| x > 0.0)))
        }
        Kind::Fov => number(value).is_some_and(|v| v > 0.0 && v < 180.0),
        Kind::Positive => number(value).is_some_and(|v| v > 0.0),
        Kind::Count => {
            number(value).is_some_and(|v| v.fract() == 0.0 && (0.0..=4096.0).contains(&v))
        }
        Kind::Resolution => {
            number(value).is_some_and(|v| v.fract() == 0.0 && (2.0..=256.0).contains(&v))
        }
        Kind::Intensity => number(value).is_some_and(|v| v >= 0.0),
        Kind::Fraction => number(value).is_some_and(|v| (0.0..=1.0).contains(&v)),
        Kind::Color => value
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())),
    }
}

fn parse(view: &ChildView) -> Result<Transform, String> {
    let component = COMPONENTS
        .iter()
        .find(|c| view.name.strip_prefix("lyoka.") == Some(c.name))
        .ok_or_else(|| format!("unsupported scene child {}", view.name))?;
    let id = name(view)?;
    for (index, (label, value)) in view.args.iter().enumerate().skip(1) {
        let key = label
            .as_deref()
            .ok_or_else(|| format!("{id}: expected a named argument"))?;
        if view.args[..index]
            .iter()
            .any(|(previous, _)| previous == label)
        {
            return Err(format!("{id}: duplicate argument {key}"));
        }
        let (_, kind) = COMMON
            .iter()
            .chain(component.properties)
            .find(|(property, _)| *property == key)
            .ok_or_else(|| format!("{} {id}: unknown argument {key}", view.name))?;
        if !validate(*kind, value) {
            return Err(format!("{} {id}: invalid {key}", view.name));
        }
    }
    for key in component.required {
        if view.arg(key).is_none() {
            return Err(format!("{id}: missing {key}"));
        }
    }
    if component.name == "Cube"
        && view
            .arg("cornerRadius")
            .and_then(number)
            .is_some_and(|r| r > 0.5)
    {
        return Err(format!("{id}: cornerRadius cannot exceed 0.5"));
    }
    if matches!(component.name, "Model" | "ClipTrack")
        && let Some(end) = view.arg("trimEnd").and_then(number)
        && view.arg("trimStart").and_then(number).unwrap_or(0.) >= end
    {
        return Err(format!("{id}: trimStart must precede trimEnd"));
    }
    if component.name == "ClipTrack" {
        if view.arg("referenceTime").is_some()
            && !matches!(view.arg("additive"), Some(Value::Bool(true)))
        {
            return Err(format!("{id}: referenceTime requires additive: true"));
        }
        let duration = view.arg("duration").and_then(number);
        let fade_in = view.arg("fadeIn").and_then(number).unwrap_or(0.);
        let fade_out = view.arg("fadeOut").and_then(number).unwrap_or(0.);
        if fade_out > 0. && duration.is_none() {
            return Err(format!("{id}: fadeOut requires duration"));
        }
        if duration.is_some_and(|d| fade_in + fade_out > d) {
            return Err(format!("{id}: fades exceed track duration"));
        }
    }
    if component.name == "Model"
        && view.arg("animation").is_none()
        && [
            "looping",
            "autoreverses",
            "delay",
            "timeOffset",
            "trimStart",
            "trimEnd",
        ]
        .iter()
        .any(|k| view.arg(k).is_some())
    {
        return Err(format!("{id}: clip controls require animation"));
    }
    if component.name == "Camera" {
        if view.arg("orthographicHeight").is_some() && view.arg("fieldOfView").is_some() {
            return Err(format!("{id}: choose fieldOfView or orthographicHeight"));
        }
        if view.arg("nearClip").and_then(number).unwrap_or(0.05)
            >= view.arg("farClip").and_then(number).unwrap_or(1000.)
        {
            return Err(format!("{id}: farClip must exceed nearClip"));
        }
    }
    let angles = view.arg("rotation").and_then(vector).unwrap_or(Vec3::ZERO);
    Ok(Transform {
        translation: view.arg("position").and_then(vector).unwrap_or(Vec3::ZERO),
        rotation: (Quat::from_rotation_z(angles.z.to_radians())
            * Quat::from_rotation_y(angles.y.to_radians())
            * Quat::from_rotation_x(angles.x.to_radians()))
        .normalize(),
        scale: view.arg("scale").and_then(vector).unwrap_or(Vec3::ONE),
    })
}

/// Validated scene with handles in declaration order.
pub struct BuiltScene {
    /// The populated world.
    pub scene: Scene,
    /// One entity per input declaration.
    pub entities: Vec<Entity>,
}

/// Validates declarations and resolves parent references.
pub fn build(children: &[ChildView]) -> Result<BuiltScene, String> {
    build_indexed(children).map_err(|(_, message)| message)
}

/// Like [build], returning the failing declaration index for source diagnostics.
pub fn build_indexed(children: &[ChildView]) -> Result<BuiltScene, (usize, String)> {
    let mut scene = Scene::new();
    let mut entities = Vec::with_capacity(children.len());
    let mut names = HashMap::new();
    for (index, child) in children.iter().enumerate() {
        let transform = parse(child).map_err(|e| (index, e))?;
        let id = name(child).map_err(|e| (index, e))?;
        let entity = scene.spawn();
        scene
            .set_name(entity, id)
            .map_err(|e| (index, e.to_string()))?;
        if matches!(child.arg("enabled"), Some(Value::Bool(false))) {
            scene
                .set_enabled(entity, false)
                .map_err(|e| (index, e.to_string()))?;
        }
        if names.insert(id, (entity, child)).is_some() {
            return Err((index, format!("duplicate name: {id}")));
        }
        scene
            .set_local_transform(entity, transform)
            .map_err(|e| (index, format!("{id}: {e}")))?;
        entities.push(entity);
    }
    let mut targets = std::collections::HashSet::new();
    // Resolve links only after all names are known, including forward references.
    for (index, (child, entity)) in children.iter().zip(&entities).enumerate() {
        if let Some(parent) = child.arg("parent").and_then(Value::as_str) {
            let id = name(child).map_err(|e| (index, e))?;
            let (target, owner) = names
                .get(parent)
                .ok_or_else(|| (index, format!("{id}: unknown parent {parent}")))?;
            if child.name == "lyoka.ClipTrack" && owner.name != "lyoka.Model" {
                return Err((index, format!("{id}: ClipTrack parent must be a Model")));
            }
            if child.name == "lyoka.InputTarget" {
                if !matches!(
                    owner.name.as_str(),
                    "lyoka.Entity"
                        | "lyoka.Cube"
                        | "lyoka.Sphere"
                        | "lyoka.Plane"
                        | "lyoka.Cylinder"
                        | "lyoka.Cone"
                        | "lyoka.Capsule3D"
                        | "lyoka.Model"
                        | "lyoka.Landscape"
                        | "lyoka.Particles"
                ) {
                    return Err((
                        index,
                        format!("{id}: InputTarget needs an Entity or geometry parent"),
                    ));
                }
                if !targets.insert(parent) {
                    return Err((index, format!("duplicate InputTarget on {parent}")));
                }
            }
            if child.name == "lyoka.BlendShape" && owner.name != "lyoka.Model" {
                return Err((index, format!("{id}: BlendShape parent must be a Model")));
            }
            if child.name == "lyoka.ClipMarker"
                && (!matches!(owner.name.as_str(), "lyoka.Model" | "lyoka.ClipTrack")
                    || owner.arg("animation").is_none())
            {
                return Err((
                    index,
                    format!("{id}: ClipMarker needs an animated Model or ClipTrack"),
                ));
            }
            scene
                .set_parent(*entity, Some(*target))
                .map_err(|e| (index, format!("{id}: {e}")))?;
        }
    }
    Ok(BuiltScene { scene, entities })
}
