//! Coordinate conversions, hierarchy operations and failure atomicity.
use lyoka::{Quat, Scene, SceneError, Transform, Vec3};

#[test]
fn convert_points_directions_and_normals() {
    let mut scene = Scene::new();
    let a = scene.spawn();
    scene
        .set_local_transform(
            a,
            Transform {
                translation: Vec3::Y,
                scale: Vec3::new(2., 1., 1.),
                ..Default::default()
            },
        )
        .unwrap();
    let point = scene.convert_position(Vec3::X, Some(a), None).unwrap();
    assert_eq!(point, Vec3::new(2., 1., 0.));
    assert_eq!(
        scene.convert_position(point, None, Some(a)).unwrap(),
        Vec3::X
    );
    let tangent = scene
        .convert_direction(Vec3::X + Vec3::Y, Some(a), None)
        .unwrap();
    let normal = scene
        .convert_normal(Vec3::X - Vec3::Y, Some(a), None)
        .unwrap();
    assert!(normal.dot(tangent).abs() < 1e-5);
}

#[test]
fn preserve_pose_clone_and_destroy_subtree() {
    let mut scene = Scene::new();
    let a = scene.spawn();
    let b = scene.spawn();
    scene.set_position(a, Vec3::X, None).unwrap();
    scene.set_position(b, Vec3::Y, None).unwrap();
    scene.reparent_preserving_world(b, Some(a)).unwrap();
    assert_eq!(
        scene.local_transform(b).unwrap().translation,
        Vec3::Y - Vec3::X
    );
    scene.look_at(b, Vec3::X + Vec3::Y, Vec3::Y).unwrap();
    assert!(
        scene
            .global_transform(b)
            .unwrap()
            .transform_vector3(Vec3::NEG_Z)
            .abs_diff_eq(Vec3::X, 1e-5)
    );
    let copy = scene.clone_entity(a, true).unwrap();
    let child = scene.children(copy).unwrap().next().unwrap();
    assert_eq!(scene.global_transform(child), scene.global_transform(b));
    assert!(scene.despawn_recursive(a));
    assert!(!scene.contains(b));
    assert!(scene.contains(child));
}

#[test]
fn invalid_reparent_is_atomic() {
    let mut scene = Scene::new();
    let a = scene.spawn();
    let b = scene.spawn();
    scene
        .set_local_transform(
            b,
            Transform {
                rotation: Quat::from_rotation_y(0.7),
                ..Default::default()
            },
        )
        .unwrap();
    for scale in [Vec3::ZERO, Vec3::new(2., 1., 1.)] {
        scene
            .set_local_transform(
                a,
                Transform {
                    scale,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            scene.reparent_preserving_world(b, Some(a)),
            Err(SceneError::InvalidTransform)
        );
        assert_eq!(scene.parent(b), Ok(None));
    }
}

#[test]
fn components_follow_clones_and_systems_observe_active_state() {
    #[derive(Clone, Debug, PartialEq)]
    struct Health(f32);
    let mut scene = Scene::new();
    let parent = scene.spawn();
    let child = scene.spawn();
    scene.set_parent(child, Some(parent)).unwrap();
    scene.set_name(child, "Player").unwrap();
    assert_eq!(scene.find("Player"), Some(child));
    scene.insert_component(child, Health(10.)).unwrap();
    let copy = scene.clone_entity(parent, true).unwrap();
    let cloned = scene.children(copy).unwrap().next().unwrap();
    assert_eq!(scene.name(cloned).unwrap(), Some("Player"));
    assert_eq!(scene.roots().count(), 2);
    scene.set_enabled(parent, false).unwrap();
    assert!(scene.is_enabled(child).unwrap());
    assert!(!scene.is_active(child).unwrap());
    assert_eq!(scene.query::<Health>(), vec![cloned]);
    let mut systems = lyoka::Systems::default();
    systems.add(|scene, dt| {
        for e in scene.query::<Health>() {
            scene.component_mut::<Health>(e).unwrap().unwrap().0 += dt;
        }
    });
    systems.add(|scene, _| {
        for e in scene.query::<Health>() {
            scene.component_mut::<Health>(e).unwrap().unwrap().0 *= 2.;
        }
    });
    assert!(systems.update(&mut scene, f32::NAN).is_err());
    systems.update(&mut scene, 0.5).unwrap();
    assert_eq!(
        scene.remove_component::<Health>(cloned).unwrap(),
        Some(Health(21.))
    );
    assert_eq!(
        scene.component::<Health>(child).unwrap(),
        Some(&Health(10.))
    );
    assert!(scene.query::<Health>().is_empty());
}
