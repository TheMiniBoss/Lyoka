use crate::{runtime::number, scene::Scene};
use lyoka_core::{Mat4, Quat, Vec3};
use lyoka_vk::{Value, name};
use rapier3d::prelude::{ColliderBuilder, PhysicsWorld, RigidBodyBuilder, Vector};
use std::collections::HashMap;

fn vec3(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

/// Replay from the authored pose. Offline samples are independent of request order.
pub fn simulate(
    scene: &mut Scene,
    time: f32,
    terrain: &[lyoka_assets::Mesh],
) -> Result<(), String> {
    if !time.is_finite() || !(0.0..=60.).contains(&time) {
        return Err("time must be between 0 and 60 seconds".into());
    }
    let mut world = PhysicsWorld::default();
    world.integration_parameters.dt = 1. / 120.;
    let mut bodies = HashMap::new();
    let mut ids = HashMap::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        ids.insert(name(&node.declaration)?.to_owned(), i);
    }
    for node in &scene.nodes {
        let d = &node.declaration;
        if d.name != "lyoka.RigidBody" {
            continue;
        }
        let target = d
            .arg("parent")
            .and_then(Value::as_str)
            .ok_or("RigidBody needs parent")?;
        let i = ids[target];
        let object = &scene.nodes[i];
        let (scale, rot, pos) = object.world.to_scale_rotation_translation();
        let size = scale.abs() * 0.5;
        if !size.is_finite() || size.min_element() <= 0. || !rot.is_finite() {
            return Err("invalid collider transform".into());
        }
        let dynamic = matches!(d.arg("dynamic"), Some(Value::Bool(true)));
        let collider = match object.declaration.name.as_str() {
            "lyoka.Sphere" if size.abs_diff_eq(Vec3::splat(size.x), 0.0001) => {
                ColliderBuilder::ball(size.x)
            }
            "lyoka.Cube" => ColliderBuilder::cuboid(size.x, size.y, size.z),
            "lyoka.Plane" if !dynamic => ColliderBuilder::cuboid(size.x, 0.025, size.z)
                .translation(Vector::new(0., -0.025, 0.)),
            _ => {
                return Err(format!(
                    "{target}: expected cube, uniform sphere or fixed plane"
                ));
            }
        };
        let mut body = if dynamic {
            RigidBodyBuilder::dynamic().ccd_enabled(true)
        } else {
            RigidBodyBuilder::fixed()
        };
        if let Some(Value::List(v)) = d.arg("velocity") {
            let n = |i: usize| v[i].as_number().unwrap() as f32;
            body = body.linvel(Vector::new(n(0), n(1), n(2)));
        }
        let mass = number(d, "mass", 1.);
        if mass <= 0. {
            return Err("mass must be positive".into());
        }
        let (handle, _) = world.insert(
            body.translation(vec3(pos))
                .rotation(vec3(rot.to_scaled_axis())),
            collider
                .mass(mass)
                .restitution(number(d, "restitution", 0.1))
                .friction(number(d, "friction", 0.6)),
        );
        if bodies.insert(i, (handle, scale)).is_some() {
            return Err(format!("duplicate body on {target}"));
        }
    }
    if bodies.is_empty() || time == 0. {
        return Ok(());
    }
    for mesh in terrain {
        let vertices = mesh
            .vertices
            .iter()
            .map(|p| vec3(mesh.world.transform_point3(Vec3::from_slice(p))))
            .collect();
        let faces = (0..mesh.vertices.len() as u32)
            .step_by(3)
            .map(|i| [i, i + 1, i + 2])
            .collect();
        let collider = ColliderBuilder::trimesh(vertices, faces).map_err(|e| e.to_string())?;
        world.insert(RigidBodyBuilder::fixed(), collider);
    }
    for _ in 0..(time * 120.).round() as u32 {
        world.step();
    }
    let mut changes = HashMap::new();
    for (i, (handle, scale)) in bodies {
        let body = &world.bodies[handle];
        let pose = Mat4::from_scale_rotation_translation(
            scale,
            Quat::from_array(body.rotation().to_array()),
            Vec3::from_array(body.translation().to_array()),
        );
        changes.insert(i, pose * scene.nodes[i].world.inverse());
    }
    for i in 0..scene.nodes.len() {
        let mut current = i;
        loop {
            if let Some(delta) = changes.get(&current) {
                scene.nodes[i].world = *delta * scene.nodes[i].world;
                break;
            }
            let Some(parent) = scene.nodes[current]
                .declaration
                .arg("parent")
                .and_then(Value::as_str)
            else {
                break;
            };
            current = ids[parent];
        }
    }
    Ok(())
}

#[test]
fn ball_lands_on_plane_and_carries_child() {
    let mut scenes = crate::scene::parse(
        r#"view A { lyoka.Scene {
        lyoka.Plane("Floor", scale:[10,1,10])
        lyoka.RigidBody("Ground", parent:"Floor")
        lyoka.Sphere("Ball", position:[0,3,0])
        lyoka.RigidBody("Drop", parent:"Ball", dynamic:true)
        lyoka.Entity("Top",parent:"Ball",position:[0,1,0])
    }}"#,
    )
    .unwrap();
    simulate(&mut scenes[0], 2., &[]).unwrap();
    assert!((scenes[0].nodes[2].world.w_axis.y - 0.5).abs() < 0.03);
    assert!((scenes[0].nodes[4].world.w_axis.y - 1.5).abs() < 0.03);
}
