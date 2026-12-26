//! Stateless, repeatable ballistic emitter for timeline sampling.
use crate::runtime::{color, number};
use crate::scene::Node;
use lyoka_core::{Mat4, Quat, Vec3};
use lyoka_render::{Frame, Object, Primitive};

pub fn emit(entry: &Node, time: f32, frame: &mut Frame) -> Result<(), String> {
    let d = &entry.declaration;
    let count = number(d, "count", 64.) as u32;
    let lifetime = number(d, "lifetime", 2.);
    let speed = number(d, "speed", 3.);
    let size = number(d, "radius", 0.025);
    if count > 4096 || lifetime <= 0. || size <= 0. {
        return Err("expected up to 4096 particles and positive lifetime and radius".into());
    }
    let direction = d
        .arg("direction")
        .and_then(lyoka_vk::vector)
        .unwrap_or(Vec3::Y);
    let orient = Quat::from_rotation_arc(Vec3::Y, direction.normalize());
    let gravity = d
        .arg("gravity")
        .and_then(lyoka_vk::vector)
        .unwrap_or(Vec3::NEG_Y * 9.81);
    let cone = d
        .arg("spread")
        .map(|_| (number(d, "spread", 0.) * 0.5).to_radians().cos());
    let tint = color(d) * 3.;
    for i in 0..count {
        let f = i as f32;
        let t = (time + f * 0.618034 * lifetime).rem_euclid(lifetime);
        let angle = f * 2.399963;
        let (radial, axial) = if let Some(edge) = cone {
            // Uniform solid angle, with a stable direction per particle across seeks.
            let y = 1. - (1. - edge) * (f + 0.5) / count as f32;
            ((1. - y * y).max(0.).sqrt() * speed, y * speed)
        } else {
            // Preserve the original fountain and its vertical speed.
            ((0.2 + 0.5 * (f * 0.317).fract()) * speed, speed)
        };
        let velocity = orient * Vec3::new(radial * angle.cos(), axial, radial * angle.sin());
        let pos = velocity * t + gravity * 0.5 * t * t;
        let radius = size * (1. - t / lifetime).max(0.01);
        let world = entry.world
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(2. * radius),
                Quat::from_rotation_y(angle + t),
                pos,
            );
        frame.objects.push(Object {
            shape: Primitive::Cube,
            world,
            color: tint,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(options: &str, time: f32) -> Vec<Vec3> {
        let source = format!(
            r#"use lyoka
view Demo {{
    Scene {{
        Particles("Jet", speed: 2, lifetime: 2, {options})
    }}
}}"#
        );
        let scene = crate::scene::parse(&source).unwrap().remove(0);
        let mut frame = Frame::default();
        emit(&scene.nodes[0], time, &mut frame).unwrap();
        frame
            .objects
            .iter()
            .map(|o| o.world.w_axis.truncate())
            .collect()
    }

    #[test]
    fn jets_example_loads_both_emitters() {
        let frame = crate::runtime::load(
            include_str!("../../../examples/Jets.vk"),
            std::path::Path::new("."),
            &mut lyoka_assets::Assets::new(std::path::Path::new(".")).unwrap(),
            0.5,
        )
        .unwrap();
        assert_eq!(frame.objects.len(), 620);
    }

    #[test]
    fn legacy_fountain_and_directed_jet() {
        assert!(sample("count: 1", 1.)[0].abs_diff_eq(Vec3::new(0.4, -2.905, 0.), 1e-5));
        let jet = "count: 1, direction: [2,0,0], spread: 0, gravity: [0,-2,0]";
        assert!(sample(jet, 1.)[0].abs_diff_eq(Vec3::new(2., -1., 0.), 1e-5));
        assert!(
            sample(
                "count: 1, direction: [0,-1,0], spread: 0, gravity: [0,0,0]",
                1.
            )[0]
            .abs_diff_eq(-2. * Vec3::Y, 1e-5)
        );
    }

    #[test]
    fn samples_stay_in_cone_and_repeat_after_seek() {
        let cone = "count: 32, spread: 60, gravity: [0,0,0]";
        let points = sample(cone, 0.25);
        for p in &points {
            assert!(p.normalize().y >= 30_f32.to_radians().cos() - 1e-5);
        }
        assert_eq!(points, sample(cone, 0.25));
        let sphere = sample("count: 32, spread: 360, gravity: [0,0,0]", 0.25);
        assert!(sphere.iter().any(|p| p.y < 0.));
        assert!(sphere.iter().any(|p| p.y > 0.));
        assert!(sample("count: 0, spread: 360", 0.).is_empty());
    }
}
