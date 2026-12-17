//! Scene ownership and handle lifetime through the public API.

use lyoka::Scene;

#[test]
fn removed_handles_cannot_delete_replacements() {
    let mut scene = Scene::new();
    let old = scene.spawn();
    assert!(scene.contains(old));
    assert!(scene.despawn(old));
    let replacement = scene.spawn();
    assert_ne!(old, replacement);
    assert!(!scene.contains(old));
    assert!(!scene.despawn(old));
    assert!(scene.contains(replacement));
}

#[test]
fn handles_are_scoped_to_their_scene() {
    let mut first = Scene::new();
    let mut second = Scene::new();
    let a = first.spawn();
    let b = second.spawn();
    assert_ne!(a, b);
    assert!(!second.contains(a));
    assert!(!second.despawn(a));
    assert!(second.contains(b));
    assert!(first.contains(a));
}
