//! Pointer queries and capture across groups and excluded decorations.
use lyoka::{
    assets::Assets,
    input::{InputMap, Phase, Pointer, PointerEvent::*},
    runtime, scene,
};
use std::path::Path;
const SOURCE: &str = include_str!("../../../examples/Targets.vk");

#[test]
fn targets_follow_the_nearest_rule_and_reuse_triangle_picking() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&dir).unwrap();
    let mut load = |s: &str| runtime::prepare(s, &dir, &mut assets, 0.).unwrap();
    let (frame, scene) = load(SOURCE);
    let front = frame.pick(0.5, 0.5, 1.).unwrap().unwrap();
    assert_eq!(
        lyoka::vk::name(&scene.owner(front.geometry).unwrap().declaration).unwrap(),
        "Dot"
    );
    let map = InputMap::new(&frame, &scene).unwrap();
    let route = |x| map.pick(x, 0.5, 1.).unwrap().map(|p| p.0);
    let center = route(0.5).unwrap();
    assert_eq!(
        (center.target, center.owner, center.surface),
        ("SelectPanel", "Panel", "Tile")
    );
    let left = route(0.1875);
    let right = route(0.8125);
    assert_eq!(right.unwrap().target, "Open");
    assert!(map.pick(0.01, 0.01, 1.).unwrap().is_none());
    assert!(map.pick(-0.1, 0., 1.).is_err());
    let mut pointer = Pointer::default();
    let panel = || "SelectPanel".to_owned();
    assert_eq!(
        pointer.update(Phase::Press, Some(center)),
        [Enter(panel()), Press(panel())]
    );
    assert!(pointer.update(Phase::Move, left).is_empty());
    assert_eq!(
        pointer.update(Phase::Release, left),
        [Release(panel()), Activate(panel())]
    );
    pointer.update(Phase::Press, left);
    assert_eq!(
        pointer.update(Phase::Move, right),
        [Exit(panel()), Enter("Open".into())]
    );
    assert_eq!(pointer.captured(), Some("SelectPanel"));
    assert_eq!(pointer.update(Phase::Release, right), [Release(panel())]);
    pointer.update(Phase::Press, right);
    assert_eq!(
        pointer.update(Phase::Cancel, right),
        [Exit("Open".into()), Cancel("Open".into())]
    );
    assert_eq!(pointer.hovered(), None);
    assert_eq!(pointer.captured(), None);
    let (frame, scene) = load(&SOURCE.replace("orthographicHeight: 4", "farClip: 4.2"));
    assert!(
        InputMap::new(&frame, &scene)
            .unwrap()
            .pick(0.5, 0.5, 1.)
            .unwrap()
            .is_none()
    );
    let (frame, scene) =
        load(&SOURCE.replace("Entity(\"Panel\")", "Entity(\"Panel\", enabled: false)"));
    assert!(
        InputMap::new(&frame, &scene)
            .unwrap()
            .pick(0.5, 0.5, 1.)
            .unwrap()
            .is_none()
    );
}

#[test]
fn invalid_or_duplicate_targets_are_rejected() {
    for (parent, expected) in [
        ("Panel", "duplicate InputTarget"),
        ("Eye", "geometry parent"),
    ] {
        let source = SOURCE.replace(
            "DirectionalLight(",
            &format!(
                r#"InputTarget("Other", parent: "{parent}")
        DirectionalLight("#
            ),
        );
        assert!(scene::parse(&source).err().unwrap().contains(expected));
    }
}

#[test]
fn literal_inspection_recognizes_native_bindings_without_executing_them() {
    let source = include_str!("../../../examples/Selection.vk");
    assert_eq!(scene::parse(source).unwrap()[0].nodes.len(), 4);
    assert!(scene::parse(&source.replace("$selected", "123")).is_err());
    assert!(scene::parse(&source.replace("$hovered", "false")).is_err());
}

#[test]
fn feedback_follows_routes_and_leaves_other_surfaces_untouched() {
    use lyoka::{Vec3, input::Feedback};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&dir).unwrap();
    let source = SOURCE
        .replace(
            r#"InputTarget("SelectPanel")"#,
            r##"InputTarget("SelectPanel",hoverColor:"#FF0000",selectedColor:"#00FF00")"##,
        )
        .replace(
            r##"color: "#227680")"##,
            r##"color: "#227680") {
                Material("Brass", metallic:0.75)
            }"##,
        );
    let mut sample = || runtime::prepare(&source, &dir, &mut assets, 0.).unwrap();
    let (mut frame, scene) = sample();
    let button = frame.objects[1].color;
    let decoration = frame.objects[2].color;
    let mut feedback = Feedback {
        selection: String::new(),
        hovered: "SelectPanel".into(),
    };
    feedback.apply(&mut frame, &scene).unwrap();
    assert_eq!(frame.meshes[0].material.color, Vec3::X);
    assert_eq!(frame.objects[0].color, Vec3::X);
    assert_eq!(frame.materials[&0].color, Vec3::X);
    assert_eq!(frame.materials[&0].metallic, 0.75);
    assert_eq!(frame.objects[1].color, button);
    assert_eq!(frame.objects[2].color, decoration);
    feedback.selection = "SelectPanel".into();
    let (mut selected, scene) = sample();
    feedback.apply(&mut selected, &scene).unwrap();
    assert_eq!(selected.meshes[0].material.color, Vec3::Y);
    assert_ne!(sample().0.meshes[0].material.color, Vec3::Y);
}
