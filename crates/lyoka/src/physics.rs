use crate::scene::ContactEvent;
use crate::{runtime::number, scene::Scene};
use lyoka_core::{Mat4, Quat, Vec3};
use lyoka_vk::{Value, name};
use rapier3d::prelude::{ActiveEvents, ChannelEventCollector, Group, InteractionGroups};
use rapier3d::prelude::{ColliderBuilder, PhysicsWorld, RigidBodyBuilder, RigidBodyHandle, Vector};
use std::collections::HashMap;
use std::sync::mpsc::channel;

fn vec3(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

pub(crate) struct Simulation {
    world: PhysicsWorld,
    bodies: HashMap<usize, (RigidBodyHandle, Vec3)>,
    ids: HashMap<String, usize>,
    step: u32,
    observe: bool,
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
    scene.contacts.clear();
    scene.dropped_contacts = 0;
    if bodies.is_empty() || step == 0 {
        return Ok(());
    }
    if simulation.observe && step > simulation.step {
        let (send, events) = channel();
        let collector = ChannelEventCollector::new(send, channel().0, channel().0);
        for tick in simulation.step + 1..=step {
            world.step_with_events(&(), &collector);
            for event in events.try_iter() {
                let a = world.colliders[event.collider1()].user_data as usize;
                let b = world.colliders[event.collider2()].user_data as usize;
                if scene.contacts.len() == crate::EVENT_CAPACITY {
                    scene.contacts.pop_front();
                    scene.dropped_contacts += 1;
                }
                scene.contacts.push_back(ContactEvent {
                    first: a.min(b),
                    second: a.max(b),
                    step: tick,
                    started: event.started(),
                    sensor: event.sensor(),
                });
            }
        }
    } else {
        for _ in simulation.step..step {
            world.step();
        }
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

fn joint(d: &lyoka_vk::ChildView) -> Result<rapier3d::prelude::GenericJoint, String> {
    use rapier3d::prelude::{
        FixedJointBuilder, GenericJoint, JointAxis, PrismaticJointBuilder, RevoluteJointBuilder,
        RopeJointBuilder, SphericalJointBuilder, SpringJointBuilder,
    };
    let vector = |key, default| vec3(d.arg(key).and_then(lyoka_vk::vector).unwrap_or(default));
    let axis = || {
        vector("axis", Vec3::X)
            .try_normalize()
            .ok_or("invalid joint axis")
    };
    let kind = d
        .arg("kind")
        .and_then(Value::as_str)
        .ok_or("missing joint kind")?;
    let mut joint: GenericJoint = match kind {
        "fixed" => FixedJointBuilder::new().into(),
        "ball" => SphericalJointBuilder::new().into(),
        "hinge" => RevoluteJointBuilder::new(axis()?).into(),
        "slider" => PrismaticJointBuilder::new(axis()?).into(),
        "rope" => RopeJointBuilder::new(number(d, "length", 1.)).into(),
        "spring" => SpringJointBuilder::new(
            number(d, "length", 1.),
            number(d, "stiffness", 100.),
            number(d, "damping", 5.),
        )
        .into(),
        _ => return Err(format!("unsupported joint {kind}")),
    };
    joint
        .set_local_anchor1(vector("anchorA", Vec3::ZERO))
        .set_local_anchor2(vector("anchorB", Vec3::ZERO))
        .set_contacts_enabled(matches!(d.arg("collisions"), Some(Value::Bool(true))));
    let (dof, factor) = if kind == "hinge" {
        (JointAxis::AngX, 1_f32.to_radians())
    } else {
        (JointAxis::LinX, 1.)
    };
    if let Some(Value::List(bounds)) = d.arg("limits") {
        let bound = |i: usize| bounds[i].as_number().unwrap() as f32 * factor;
        joint.set_limits(dof, [bound(0), bound(1)]);
    }
    if d.arg("motorSpeed").is_some() {
        // Use the simulation frequency as velocity gain. maxForce still bounds acceleration.
        joint.set_motor_velocity(dof, number(d, "motorSpeed", 0.) * factor, 120.);
        if d.arg("maxForce").is_some() {
            joint.set_motor_max_force(dof, number(d, "maxForce", 0.));
        }
    }
    Ok(joint)
}

fn start(scene: &Scene, terrain: &[lyoka_assets::Mesh]) -> Result<Simulation, String> {
    let mut world = PhysicsWorld::default();
    world.integration_parameters.dt = 1. / 120.;
    let mut bodies = HashMap::new();
    let mut ids = HashMap::new();
    let mut observe = false;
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
        let sensor = matches!(d.arg("sensor"), Some(Value::Bool(true)));
        let reports = sensor || matches!(d.arg("contactEvents"), Some(Value::Bool(true)));
        observe |= reports;
        let group = Group::from_bits_retain(number(d, "collisionGroup", 1.) as u32);
        let mask = Group::from_bits_retain(number(d, "collisionMask", 65535.) as u32);
        let groups = InteractionGroups::all()
            .with_memberships(group)
            .with_filter(mask);
        let (handle, _) = world.insert(
            body.translation(vec3(pos))
                .rotation(vec3(rot.to_scaled_axis())),
            collider
                .user_data(i as u128)
                .sensor(sensor)
                .collision_groups(groups)
                .active_events(if reports {
                    ActiveEvents::COLLISION_EVENTS
                } else {
                    ActiveEvents::empty()
                })
                .mass(mass)
                .restitution(number(d, "restitution", 0.1))
                .friction(number(d, "friction", 0.6)),
        );
        if bodies.insert(i, (handle, scale)).is_some() {
            return Err(format!("duplicate body on {target}"));
        }
    }
    for node in scene
        .nodes
        .iter()
        .filter(|n| n.declaration.name == "lyoka.Joint")
    {
        let d = &node.declaration;
        let endpoint = |key| {
            let target = d
                .arg(key)
                .and_then(Value::as_str)
                .ok_or("missing joint endpoint")?;
            ids.get(target)
                .and_then(|i| bodies.get(i))
                .map(|(h, _)| *h)
                .ok_or_else(|| {
                    format!(
                        "{}: no active rigid body on {target}",
                        name(d).unwrap_or("Joint")
                    )
                })
        };
        world.insert_impulse_joint(endpoint("bodyA")?, endpoint("bodyB")?, joint(d)?);
    }
    if !bodies.is_empty() {
        let landscapes = scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.declaration.name == "lyoka.Landscape");
        for (mesh, (index, _)) in terrain.iter().zip(landscapes) {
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
            world.insert(
                RigidBodyBuilder::fixed(),
                collider
                    .user_data(index as u128)
                    .collision_groups(InteractionGroups::all().with_memberships(Group::GROUP_1)),
            );
        }
    }
    Ok(Simulation {
        world,
        bodies,
        ids,
        step: 0,
        observe,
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
