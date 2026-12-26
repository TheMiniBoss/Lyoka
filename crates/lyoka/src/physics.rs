use crate::{runtime::number, scene::Scene};
use lyoka_core::{Mat4, Quat, Vec3};
use lyoka_vk::{Value, name};
use rapier3d::prelude::{ColliderBuilder, PhysicsWorld, RigidBodyBuilder, RigidBodyHandle, Vector};
use std::collections::HashMap;

fn vec3(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

pub(crate) struct Simulation {
    world: PhysicsWorld,
    bodies: HashMap<usize, (RigidBodyHandle, Vec3)>,
    ids: HashMap<String, usize>,
    step: u32,
}

pub(crate) fn simulate(
    cache: &mut Option<Simulation>,
    scene: &mut Scene,
    time: f32,
    terrain: &[lyoka_assets::Mesh],
) -> Result<(), String> {
    if !time.is_finite() || !(0.0..=60.).contains(&time) {
        return Err("time must be between 0 and 60 seconds".into());
    }
    let step = (time * 120.).round() as u32;
    if cache.as_ref().is_none_or(|s| s.step > step) {
        *cache = Some(start(scene, terrain)?);
    }
    let simulation = cache.as_mut().unwrap();
    let Simulation {
        world, bodies, ids, ..
    } = simulation;
    if bodies.is_empty() || step == 0 {
        return Ok(());
    }
    for _ in simulation.step..step {
        world.step();
    }
    simulation.step = step;
    let mut changes = HashMap::new();
    for (&i, &(handle, scale)) in bodies.iter() {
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

fn start(scene: &Scene, terrain: &[lyoka_assets::Mesh]) -> Result<Simulation, String> {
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
        if dynamic {
            let velocity = |key| d.arg(key).and_then(lyoka_vk::vector).unwrap_or(Vec3::ZERO);
            body = body
                .linvel(vec3(velocity("velocity")))
                .gravity_scale(number(d, "gravityScale", 1.))
                .linear_damping(number(d, "linearDamping", 0.))
                .angular_damping(number(d, "angularDamping", 0.));
            if matches!(d.arg("lockRotation"), Some(Value::Bool(true))) {
                body = body.lock_rotations();
            } else {
                body = body.angvel(vec3(velocity("angularVelocity") * 1_f32.to_radians()));
            }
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
    if !bodies.is_empty() {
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
    }
    Ok(Simulation {
        world,
        bodies,
        ids,
        step: 0,
    })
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
    simulate(&mut None, &mut scenes[0], 2., &[]).unwrap();
    assert!((scenes[0].nodes[2].world.w_axis.y - 0.5).abs() < 0.03);
    assert!((scenes[0].nodes[4].world.w_axis.y - 1.5).abs() < 0.03);
}

#[test]
fn incremental_playback_matches_independent_samples_after_seek() {
    let src = r#"use lyoka
view Demo {
    Scene {
        Sphere("Ball",position:[0,3,0]){
            RigidBody("Body",dynamic:true)
        }
    }
}"#;
    let mut cache = None;
    for time in [0., 0.1, 0.3, 1., 0.2, 0., 0.5] {
        let mut next = crate::scene::parse(src).unwrap().remove(0);
        let mut reference = crate::scene::parse(src).unwrap().remove(0);
        simulate(&mut cache, &mut next, time, &[]).unwrap();
        simulate(&mut None, &mut reference, time, &[]).unwrap();
        assert_eq!(next.nodes[0].world, reference.nodes[0].world);
    }
}

#[cfg(test)]
fn moving_cube(options: &str) -> Mat4 {
    let source = format!(
        r#"use lyoka
view Demo {{
    Scene {{
        Cube("Box") {{
            RigidBody("Motion", dynamic: true, velocity: [2,0,0], angularVelocity: [0,0,90], {options})
        }}
    }}
}}"#
    );
    let mut scene = crate::scene::parse(&source).unwrap().remove(0);
    simulate(&mut None, &mut scene, 1., &[]).unwrap();
    scene.nodes[0].world
}

#[test]
fn gravity_and_rotation_can_be_controlled_independently() {
    let free = moving_cube("gravityScale: 0");
    assert!(
        free.transform_point3(Vec3::ZERO)
            .abs_diff_eq(Vec3::X * 2., 0.001)
    );
    assert!(free.transform_vector3(Vec3::X).abs_diff_eq(Vec3::Y, 0.001));
    let locked = moving_cube("gravityScale: 0.5, lockRotation: true");
    assert!(
        locked
            .transform_vector3(Vec3::X)
            .abs_diff_eq(Vec3::X, 0.001)
    );
    assert!((locked.w_axis.y + 2.45).abs() < 0.04);
}

#[test]
fn damping_slows_translation_and_spin() {
    let damped = moving_cube("gravityScale: 0, linearDamping: 2, angularDamping: 2");
    assert!((0.7..1.).contains(&damped.w_axis.x));
    assert!((0.5..0.8).contains(&damped.transform_vector3(Vec3::X).y));
}

#[test]
fn motion_example_carries_marker_through_spin_and_seek() {
    let source = include_str!("../../../examples/Motion.vk");
    let mut cache = None;
    for (time, offset) in [
        (1., -Vec3::Z),
        (2., -Vec3::X),
        (0., Vec3::X),
        (1., -Vec3::Z),
    ] {
        let mut scene = crate::scene::parse(source).unwrap().remove(0);
        simulate(&mut cache, &mut scene, time, &[]).unwrap();
        let marker = scene
            .nodes
            .iter()
            .find(|n| name(&n.declaration) == Ok("Marker"))
            .unwrap();
        assert!(
            marker
                .world
                .transform_point3(Vec3::ZERO)
                .abs_diff_eq(Vec3::NEG_X * 2. + offset * 0.55, 0.001)
        );
    }
}
