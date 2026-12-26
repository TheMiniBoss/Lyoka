//! Native playback uses absolute scene time and reports clip boundaries.
use lyoka::{
    assets::{Assets, ClipEvent},
    runtime::Playback,
    scene,
};
use std::path::Path;
const CLIPS: &str = include_str!("../../../examples/Clips.vk");

#[test]
fn scene_time_drives_delayed_repeating_and_held_clips() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&root).unwrap();
    let mut playback = Playback::default();
    let mut sample = |src: &str, time| {
        let scene = scene::parse(src).unwrap().remove(0);
        let frame = playback.sample(scene, &root, &mut assets, time).unwrap().0;
        (
            frame
                .meshes
                .iter()
                .map(|m| m.vertices[0][1])
                .collect::<Vec<_>>(),
            playback.clip_events().to_vec(),
        )
    };
    let (start, events) = sample(CLIPS, 0.);
    assert!(events.is_empty());
    assert_eq!(start, [1., 1.5, 2.]);
    assert_eq!(sample(CLIPS, 1.).0[0], 1.);
    assert_eq!(sample(CLIPS, 3.).0[0], 2.);
    let (later, events) = sample(CLIPS, 12.);
    assert_eq!(later, start);
    assert_eq!(
        events,
        [
            ("Once".into(), ClipEvent::Completed),
            ("Return".into(), ClipEvent::Looped(3))
        ]
    );
    assert!(sample(CLIPS, 12.).1.is_empty());
    assert!(sample(CLIPS, 2.).1.is_empty());
    assert_eq!(sample(CLIPS, 5.).1.len(), 2);
    assert!(
        sample(&CLIPS.replace("speed: 2", "speed: 1"), 20.)
            .1
            .is_empty()
    );
}

#[test]
fn invalid_controls_are_reported_before_loading() {
    for (from, to) in [
        ("delay: 1", "delay: -1"),
        ("timeOffset: 2", "timeOffset: -1"),
        ("looping: false", "looping: 0"),
        ("animation: \"Pulse\",", ""),
    ] {
        assert!(scene::parse(&CLIPS.replace(from, to)).is_err(), "{from}");
    }
}
