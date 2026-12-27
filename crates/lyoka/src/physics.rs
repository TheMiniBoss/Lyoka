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
            "lyoka.Cylinder" if (size.x - size.z).abs() <= 0.0001 => {
                ColliderBuilder::cylinder(size.y, size.x)
            }
            "lyoka.Cone" if (size.x - size.z).abs() <= 0.0001 && scale.y > 0. => {
                ColliderBuilder::cone(size.y, size.x)
            }
            "lyoka.Capsule3D" if size.abs_diff_eq(Vec3::splat(size.x), 0.0001) => {
                ColliderBuilder::capsule_y(size.y * 0.5, size.x * 0.5)
            }
            "lyoka.Cube" => {
                let radius = number(&object.declaration, "cornerRadius", 0.);
                if radius == 0. {
                    ColliderBuilder::cuboid(size.x, size.y, size.z)
                } else if size.x == size.y && size.y == size.z {
                    let border = 2. * radius * size.x;
                    let core = size.x - border;
                    if core == 0. {
                        ColliderBuilder::ball(size.x)
                    } else {
                        ColliderBuilder::round_cuboid(core, core, core, border)
                    }
                } else {
                    let points = crate::rounded::vertices(radius)
                        .iter()
                        .map(|v| vec3(Vec3::from_slice(v) * scale.abs()))
                        .collect::<Vec<_>>();
                    ColliderBuilder::convex_hull(&points)
                        .ok_or_else(|| format!("{target}: invalid rounded cube hull"))?
                }
            }
            "lyoka.Plane" if !dynamic => ColliderBuilder::cuboid(size.x, 0.025, size.z)
                .translation(Vector::new(0., -0.025, 0.)),
            _ => {
                return Err(format!(
                    "{target}: expected cube, uniform sphere/capsule, circular cylinder/cone or fixed plane"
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
fn round_colliders_reject_elliptical_profiles() {
    for name in ["Cylinder", "Cone", "Capsule3D"] {
        let sample = |scale: &str| {
            let src = format!(
                r#"use lyoka
view Demo {{
    Scene {{
        {name}("Shape",scale:{scale}) {{
            RigidBody("Body",dynamic:true)
        }}
    }}
}}"#
            );
            let mut scene = crate::scene::parse(&src).unwrap().remove(0);
            simulate(&mut None, &mut scene, 0.25, &[])?;
            Ok::<_, String>(scene.nodes[0].world.w_axis.y)
        };
        assert!(sample("[1,1,1]").unwrap() < 0.);
        assert!(sample("[1,2,3]").is_err());
        assert_eq!(sample("[1,2,1]").is_ok(), name != "Capsule3D");
    }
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
