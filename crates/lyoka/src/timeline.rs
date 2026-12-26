//! Absolute-time animation over the simulated hierarchy, independent of frame rate.
use crate::{runtime::number, scene::Scene};
use lyoka_core::{Quat, Vec3};
use lyoka_vk::{ChildView, Value, name};
use std::collections::HashMap;

fn flag(node: &ChildView, key: &str) -> bool {
    matches!(node.arg(key), Some(Value::Bool(true)))
}

type Hierarchy = (Vec<usize>, Vec<Option<usize>>);
fn hierarchy(scene: &Scene) -> Result<Hierarchy, String> {
    let ids = scene
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| Ok((name(&n.declaration)?, i)))
        .collect::<Result<HashMap<_, _>, String>>()?;
    let mut children = vec![Vec::new(); scene.nodes.len()];
    let mut order = Vec::new();
    let mut parents = Vec::new();
    for (i, n) in scene.nodes.iter().enumerate() {
        let parent = n
            .declaration
            .arg("parent")
            .and_then(Value::as_str)
            .map(|p| ids[p]);
        if let Some(p) = parent {
            children[p].push(i)
        } else {
            order.push(i)
        }
        parents.push(parent);
    }
    let mut cursor = 0;
    while cursor < order.len() {
        order.extend_from_slice(&children[order[cursor]]);
        cursor += 1;
    }
    Ok((order, parents))
}

pub(crate) fn filter_enabled(scene: &mut Scene) -> Result<(), String> {
    if !scene
        .nodes
        .iter()
        .any(|n| matches!(n.declaration.arg("enabled"), Some(Value::Bool(false))))
    {
        return Ok(());
    }
    let (order, parents) = hierarchy(scene)?;
    let mut active = vec![true; scene.nodes.len()];
    for i in order {
        active[i] = parents[i].is_none_or(|p| active[p])
            && !matches!(
                scene.nodes[i].declaration.arg("enabled"),
                Some(Value::Bool(false))
            );
    }
    let mut keep = active.into_iter();
    scene.nodes.retain(|_| keep.next().unwrap());
    Ok(())
}

fn animated(d: &ChildView) -> bool {
    d.name == "lyoka.Entity"
        && ["moveTo", "rotateTo", "scaleTo", "spin"]
            .iter()
            .any(|k| d.arg(k).is_some())
}

fn rotation(v: Vec3) -> Quat {
    (Quat::from_rotation_z(v.z.to_radians())
        * Quat::from_rotation_y(v.y.to_radians())
        * Quat::from_rotation_x(v.x.to_radians()))
    .normalize()
}

/// Transition of a declarative Entity animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationTransition {
    /// Delay elapsed and motion started.
    Started,
    /// Number of complete cycles crossed since the last sample, capped at u64::MAX.
    Looped(u64),
    /// A finite move, rotation or scale reached the end of its final leg.
    Completed,
}

/// Event for one entity. Continuous spin only sends a start event.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationEvent<'a> {
    /// Authored entity name.
    pub entity: &'a str,
    /// Transition time in seconds. A loop batch reports its latest boundary.
    pub time: f64,
    /// Change in playback.
    pub transition: AnimationTransition,
}

impl Scene {
    /// Collect authored transform transitions in (since, time], or [0, time] for None.
    /// Use the scene returned by Playback::sample to omit disabled subtrees.
    /// A backwards seek produces no events. Pass its new time as the next cursor.
    pub fn animation_events(
        &self,
        since: Option<f32>,
        time: f32,
    ) -> Result<Vec<AnimationEvent<'_>>, String> {
        if !(0. ..=60.).contains(&time) || since.is_some_and(|s| !(0. ..=60.).contains(&s)) {
            return Err("animation times must be between 0 and 60 seconds".into());
        }
        let mut events = Vec::new();
        if since.is_some_and(|s| s >= time) {
            return Ok(events);
        }
        for node in &self.nodes {
            let d = &node.declaration;
            if !animated(d) {
                continue;
            }
            let delay = number(d, "delay", 0.);
            if time < delay {
                continue;
            }
            let entity = name(d)?;
            if since.is_none_or(|s| s < delay) {
                events.push(AnimationEvent {
                    entity,
                    time: f64::from(delay),
                    transition: AnimationTransition::Started,
                });
            }
            if !["moveTo", "rotateTo", "scaleTo"]
                .iter()
                .any(|key| d.arg(key).is_some())
            {
                continue;
            }
            let period = period(d);
            let cycle = f64::from(number(d, "duration", 1.)) * period;
            let cycles = |t: f32| (f64::from((t - delay).max(0.)) / cycle).floor();
            let previous = since.map_or(0., cycles);
            let current = cycles(time);
            if current <= previous {
                continue;
            }
            let (transition, boundary) = if flag(d, "looping") {
                (
                    AnimationTransition::Looped((current - previous) as u64),
                    current,
                )
            } else if previous == 0. {
                (AnimationTransition::Completed, 1.)
            } else {
                continue;
            };
            events.push(AnimationEvent {
                entity,
                time: f64::from(delay) + boundary * cycle,
                transition,
            });
        }
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        Ok(events)
    }
}

fn period(d: &ChildView) -> f64 {
    if flag(d, "autoreverses") { 2. } else { 1. }
}

pub(crate) fn sample(scene: &mut Scene, time: f32) -> Result<(), String> {
    if !scene.nodes.iter().any(|n| animated(&n.declaration)) {
        return Ok(());
    }
    let (order, parents) = hierarchy(scene)?;
    let mut moving = vec![false; scene.nodes.len()];
    for i in order {
        let entry = &scene.nodes[i];
        let d = &entry.declaration;
        let animate = animated(d);
        moving[i] = animate || parents[i].is_some_and(|p| moving[p]);
        if !moving[i] {
            continue;
        }
        if matches!(d.name.as_str(), "lyoka.Landscape" | "lyoka.RigidBody") {
            return Err(format!(
                "{}: animated groups cannot drive terrain or rigid body colliders",
                name(d)?
            ));
        }
        let mut pose = entry.local;
        if animate {
            let elapsed = (time - number(d, "delay", 0.)).max(0.);
            let progress = f64::from(elapsed) / f64::from(number(d, "duration", 1.));
            let period = period(d);
            let phase = if flag(d, "looping") {
                progress % period
            } else {
                progress.min(period)
            };
            let mut t = if phase > 1. { 2. - phase } else { phase } as f32;
            if flag(d, "smooth") {
                t = t * t * (3. - 2. * t)
            }
            let vector = |key| d.arg(key).and_then(lyoka_vk::vector);
            if let Some(v) = vector("moveTo") {
                pose.translation = pose.translation.lerp(v, t)
            }
            if let Some(v) = vector("scaleTo") {
                pose.scale = pose.scale.lerp(v, t)
            }
            if let Some(v) = vector("rotateTo") {
                pose.rotation = pose.rotation.slerp(rotation(v), t)
            }
            if let Some(v) = vector("spin") {
                let angles = v * elapsed;
                if !angles.is_finite() {
                    return Err("spin exceeds numeric range".into());
                }
                pose.rotation *= rotation(angles);
            }
        }
        let local = pose.matrix();
        let world = parents[i].map_or(local, |p| scene.nodes[p].world * local);
        if !world.is_finite() {
            return Err(format!("{}: invalid animated transform", name(d)?));
        }
        scene.nodes[i].world = world;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn at(source: &str, t: f32) -> Scene {
        let path = Path::new(".");
        crate::runtime::prepare(
            source,
            path,
            &mut lyoka_assets::Assets::new(path).unwrap(),
            t,
        )
        .unwrap()
        .1
    }

    #[test]
    fn orbit_seeks_and_nested_transforms() {
        let src = include_str!("../../../examples/Orbit.vk");
        for (t, p) in [
            (1.5, Vec3::new(0., 0.5, -2.4)),
            (3., Vec3::new(-2.4, -0.5, 0.)),
            (0., Vec3::new(2.4, -0.5, 0.)),
        ] {
            let scene = at(src, t);
            let planet = scene
                .nodes
                .iter()
                .find(|n| name(&n.declaration) == Ok("Planet"))
                .unwrap();
            assert!(planet.world.w_axis.truncate().abs_diff_eq(p, 1e-4));
        }
    }

    #[test]
    fn forward_links_delay_and_disabled_assets() {
        let src = r#"use lyoka
view Demo {
    Scene {
        Camera("View")
        Cube("Child", parent:"Rig", position:[1,0,0])
        Entity("Rig", delay:1, duration:2, rotateTo:[0,90,0], scaleTo:[2,2,2])
        Entity("Hidden", enabled:false) {
            Model("Invisible",source:"missing.glb")
        }
    }
}"#;
        let s = at(src, 0.);
        assert_eq!(s.nodes.len(), 3);
        assert_eq!(s.nodes[1].world.w_axis.truncate(), Vec3::X);
        let s = at(src, 3.);
        assert!(
            s.nodes[1]
                .world
                .w_axis
                .truncate()
                .abs_diff_eq(Vec3::NEG_Z * 2., 1e-5)
        );
    }
}
