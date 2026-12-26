//! Stateless, repeatable ballistic emitter for timeline sampling.
use crate::runtime::{color, linear, number};
use crate::scene::Node;
use lyoka_core::{Mat4, Quat, Vec3};
use lyoka_render::{Frame, Object, Primitive};
use lyoka_vk::Value;

pub fn emit(entry: &Node, time: f32, frame: &mut Frame) -> Result<(), String> {
    let d = &entry.declaration;
    let count = number(d, "count", 64.) as u32;
    let lifetime = number(d, "lifetime", 2.);
    let speed = number(d, "speed", 3.);
    let size = number(d, "radius", 0.025);
    if count > 4096 || lifetime <= 0. || size <= 0. {
        return Err("expected up to 4096 particles and positive lifetime and radius".into());
    }
    let elapsed = time - number(d, "delay", 0.);
    let burst = matches!(d.arg("burst"), Some(Value::Bool(true)));
    if elapsed < 0. || (burst && elapsed >= lifetime) {
        return Ok(());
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
    let start_color = color(d);
    let end_color = d
        .arg("endColor")
        .and_then(Value::as_str)
        .map(linear)
        .unwrap_or(start_color);
    let end_radius = d
        .arg("endRadius")
        .and_then(Value::as_number)
        .map(|r| r as f32);
    for i in 0..count {
        let f = i as f32;
        let t = if burst {
            elapsed
        } else {
            (elapsed + f * 0.618034 * lifetime).rem_euclid(lifetime)
        };
        let age = t / lifetime;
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
        let radius = match end_radius {
            Some(end) => size * (1. - age) + end * age,
            None => size * (1. - age).max(0.01),
        };
        let world = entry.world
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(2. * radius),
                Quat::from_rotation_y(angle + t),
                pos,
            );
        frame.objects.push(Object {
            shape: Primitive::Cube,
            world,
            color: start_color.lerp(end_color, age) * 3.,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(options: &str, time: f32) -> Frame {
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
    }

    fn sample(options: &str, time: f32) -> Vec<Vec3> {
        render(options, time)
            .objects
            .iter()
            .map(|o| o.world.w_axis.truncate())
            .collect()
    }

    #[test]
    fn delayed_burst_has_one_shared_age_and_rewinds() {
        let options = r##"count: 8, burst: true, delay: 1, spread: 360, gravity: [0,0,0], radius: 0.1, endRadius: 0.3, color: "#FF0000", endColor: "#0000FF""##;
        assert!(sample(options, 0.99).is_empty());
        assert_eq!(sample(options, 1.), vec![Vec3::ZERO; 8]);
        assert!(sample(options, 3.).is_empty());
        let mid = render(options, 2.);
        assert_eq!(mid.objects.len(), 8);
        for o in mid.objects {
            assert!((o.world.w_axis.truncate().length() - 2.).abs() < 1e-5);
            assert!((o.world.x_axis.length() - 0.4).abs() < 1e-5);
            assert!(o.color.abs_diff_eq(Vec3::new(1.5, 0., 1.5), 1e-5));
        }
    }

    #[test]
    fn delay_offsets_the_continuous_emitter_clock() {
        assert!(sample("count: 12, delay: 1", 0.5).is_empty());
        assert_eq!(sample("count: 12, delay: 1", 3.5), sample("count: 12", 2.5));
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
