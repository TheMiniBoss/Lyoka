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
    for i in 0..count {
        let f = i as f32;
        let t = (time + f * 0.618034 * lifetime).rem_euclid(lifetime);
        let angle = f * 2.399963;
        let radial = (0.2 + 0.5 * (f * 0.317).fract()) * speed;
        let velocity = Vec3::new(radial * angle.cos(), speed, radial * angle.sin());
        let pos = velocity * t - Vec3::Y * 4.905 * t * t;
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
            color: color(d) * 3.,
        });
    }
    Ok(())
}
