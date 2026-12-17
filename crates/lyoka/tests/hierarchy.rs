//! Public hierarchy and transform behavior.

use lyoka::{Mat4, Quat, Scene, SceneError, Transform, Vec3};

#[test]
fn nested_transforms_follow_parent_edits() -> Result<(), SceneError> {
    let mut scene = Scene::new();
    let root = scene.spawn();
    let pivot = scene.spawn();
    let leaf = scene.spawn();
    assert_eq!(scene.global_transform(leaf)?, Mat4::IDENTITY);
    scene.set_parent(leaf, Some(pivot))?;
    scene.set_parent(pivot, Some(root))?;
    scene.set_local_transform(
        leaf,
        Transform {
            translation: Vec3::NEG_Z,
            ..Default::default()
        },
    )?;
    scene.set_local_transform(
        pivot,
        Transform {
            rotation: Quat::from_rotation_y(45_f32.to_radians()),
            ..Default::default()
        },
    )?;
    let position = |scene: &Scene| {
        scene
            .global_transform(leaf)
            .unwrap()
            .transform_point3(Vec3::ZERO)
    };
    let d = std::f32::consts::FRAC_1_SQRT_2;
    assert!(position(&scene).abs_diff_eq(Vec3::new(-d, 0., -d), 1e-5));
    scene.set_local_transform(
        root,
        Transform {
            translation: Vec3::Y,
            scale: Vec3::new(2., 1., 3.),
            ..Default::default()
        },
    )?;
    assert!(position(&scene).abs_diff_eq(Vec3::new(-2. * d, 1., -3. * d), 1e-5));
    scene.set_parent(leaf, None)?;
    assert_eq!(position(&scene), Vec3::NEG_Z);
    Ok(())
}

#[test]
fn reparent_and_remove_keep_subtrees() -> Result<(), SceneError> {
    let mut scene = Scene::new();
    let a = scene.spawn();
    let b = scene.spawn();
    let c = scene.spawn();
    let d = scene.spawn();
    scene.set_parent(b, Some(a))?;
    scene.set_parent(c, Some(a))?;
    scene.set_parent(d, Some(c))?;
    scene.set_parent(b, Some(a))?;
    assert!(scene.children(a)?.eq([b, c]));
    scene.set_parent(c, Some(b))?;
    assert!(scene.children(a)?.eq([b]));
    assert!(scene.children(b)?.eq([c]));
    assert!(scene.despawn(b));
    assert!(scene.children(a)?.next().is_none());
    assert_eq!(scene.parent(c)?, None);
    assert_eq!(scene.parent(d)?, Some(c));
    Ok(())
}

#[test]
fn invalid_links_leave_the_tree_intact() -> Result<(), SceneError> {
    let mut scene = Scene::new();
    let a = scene.spawn();
    let b = scene.spawn();
    let c = scene.spawn();
    let dead = scene.spawn();
    scene.despawn(dead);
    scene.set_parent(b, Some(a))?;
    scene.set_parent(c, Some(b))?;
    for parent in [a, c] {
        assert_eq!(scene.set_parent(a, Some(parent)), Err(SceneError::Cycle));
    }
    for invalid in [dead, Scene::new().spawn()] {
        assert_eq!(
            scene.set_parent(b, Some(invalid)),
            Err(SceneError::InvalidEntity)
        );
        assert_eq!(
            scene.set_parent(invalid, None),
            Err(SceneError::InvalidEntity)
        );
        assert_eq!(
            scene.global_transform(invalid),
            Err(SceneError::InvalidEntity)
        );
    }
    assert_eq!(scene.parent(a)?, None);
    assert_eq!(scene.parent(b)?, Some(a));
    assert_eq!(scene.parent(c)?, Some(b));
    Ok(())
}

#[test]
fn invalid_transforms_are_rejected_atomically() -> Result<(), SceneError> {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    for transform in [
        Transform {
            rotation: Quat::from_xyzw(0., 0., 0., 2.),
            ..Default::default()
        },
        Transform {
            translation: Vec3::splat(f32::NAN),
            ..Default::default()
        },
        Transform {
            scale: Vec3::splat(f32::INFINITY),
            ..Default::default()
        },
    ] {
        assert_eq!(
            scene.set_local_transform(entity, transform),
            Err(SceneError::InvalidTransform)
        );
        assert_eq!(scene.local_transform(entity)?, Transform::IDENTITY);
    }
    Ok(())
}
