//! Runtime subscriptions, hierarchy changes and custom component notifications.
use lyoka::{EVENT_CAPACITY, Scene, SceneError, SceneEvent::*, Systems, Vec3};
use std::any::TypeId;

#[test]
fn filters_keep_independent_cursors_and_reject_foreign_scenes() {
    let mut scene = Scene::new();
    let mut all = scene.subscribe(None).unwrap();
    let parent = scene.spawn();
    let child = scene.spawn();
    let mut only_child = scene.subscribe(Some(child)).unwrap();
    scene.set_parent(child, Some(parent)).unwrap();
    scene.set_parent(child, Some(parent)).unwrap();
    assert_eq!(
        scene.set_parent(parent, Some(child)),
        Err(SceneError::Cycle)
    );
    scene.set_name(parent, "Rig").unwrap();
    scene.set_name(parent, "Rig").unwrap();
    scene.set_position(child, Vec3::Y, None).unwrap();
    scene.set_enabled(parent, false).unwrap();
    assert!(!scene.send_action(child, "Tap").unwrap());
    assert!(only_child.read(&Scene::new()).is_err());
    assert_eq!(
        only_child.read(&scene).unwrap().events,
        vec![ParentChanged(child, Some(parent)), TransformChanged(child)]
    );
    assert_eq!(
        all.read(&scene).unwrap().events,
        vec![
            Added(parent, None),
            Added(child, None),
            ParentChanged(child, Some(parent)),
            Renamed(parent),
            TransformChanged(child),
            EnabledChanged(parent, false)
        ]
    );
    assert!(all.read(&scene).unwrap().events.is_empty());
    scene.despawn(parent);
    assert!(scene.send_action(child, "Tap").unwrap());
    assert_eq!(
        only_child.read(&scene).unwrap().events,
        vec![ParentChanged(child, None), Action(child, "Tap".into())]
    );
    assert_eq!(
        all.read(&scene).unwrap().events,
        vec![
            ParentChanged(child, None),
            Removed(parent),
            Action(child, "Tap".into())
        ]
    );
}

#[test]
fn component_commands_and_system_tick() {
    let mut scene = Scene::new();
    let e = scene.spawn();
    let mut events = scene.subscribe(None).unwrap();
    let ty = TypeId::of::<u32>();
    assert!(scene.component_mut::<u32>(e).unwrap().is_none());
    scene.insert_component(e, 1u32).unwrap();
    scene.insert_component(e, 2u32).unwrap();
    let mut systems = Systems::default();
    systems.add(move |scene, _| *scene.component_mut::<u32>(e).unwrap().unwrap() += 1);
    assert!(systems.update(&mut scene, -1.).is_err());
    systems.update(&mut scene, 0.5).unwrap();
    assert_eq!(scene.remove_component::<u32>(e).unwrap(), Some(3));
    assert_eq!(scene.remove_component::<u32>(e).unwrap(), None);
    assert_eq!(
        events.read(&scene).unwrap().events,
        vec![
            ComponentAdded(e, ty),
            ComponentChanged(e, ty),
            ComponentChanged(e, ty),
            Update(0.5),
            ComponentRemoved(e, ty)
        ]
    );
}

#[test]
fn clone_and_recursive_destruction_track_generations() {
    let mut scene = Scene::new();
    let root = scene.spawn();
    let child = scene.spawn();
    scene.set_parent(child, Some(root)).unwrap();
    let mut events = scene.subscribe(None).unwrap();
    let copy = scene.clone_entity(root, true).unwrap();
    let copied_child = scene.children(copy).unwrap().next().unwrap();
    let mut specific = scene.subscribe(Some(copied_child)).unwrap();
    assert!(scene.despawn_recursive(copy));
    assert!(!scene.despawn_recursive(copy));
    assert_eq!(
        events.read(&scene).unwrap().events,
        vec![
            Added(copy, Some(root)),
            Added(copied_child, Some(child)),
            ParentChanged(copied_child, Some(copy)),
            Removed(copied_child),
            Removed(copy)
        ]
    );
    scene.spawn();
    scene.spawn();
    assert_eq!(
        specific.read(&scene).unwrap().events,
        vec![Removed(copied_child)]
    );
    assert!(scene.subscribe(Some(copy)).is_err());
}

#[test]
fn slow_reader_is_not_silently_truncated() {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let mut reader = scene.subscribe(None).unwrap();
    for _ in 0..EVENT_CAPACITY + 7 {
        scene.send_action(entity, "tick").unwrap();
    }
    let batch = reader.read(&scene).unwrap();
    assert_eq!(batch.events.len(), EVENT_CAPACITY);
    assert_eq!(batch.missed, 7);
    drop(reader);
    scene.send_action(entity, "ignored").unwrap();
    let mut later = scene.subscribe(None).unwrap();
    assert!(later.read(&scene).unwrap().events.is_empty());
}

#[test]
fn finite_animation_completes_after_return_leg() {
    use lyoka::AnimationTransition::*;
    let src = r#"use lyoka
view Demo {
    Scene {
        Entity("Slide",delay:1,moveTo:[1,0,0],duration:2,autoreverses:true)
    }
}"#;
    let scene = lyoka::scene::parse(src).unwrap().remove(0);
    assert!(scene.animation_events(None, 0.5).unwrap().is_empty());
    let events = scene.animation_events(None, 5.).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!((events[0].transition, events[0].time), (Started, 1.));
    assert_eq!((events[1].transition, events[1].time), (Completed, 5.));
    assert!(scene.animation_events(Some(5.), 10.).unwrap().is_empty());
}
