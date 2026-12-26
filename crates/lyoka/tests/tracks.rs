//! Crossfades sample the same pose regardless of playback history.
use lyoka::{
    assets::{Assets, ClipEvent},
    runtime::Playback,
    scene,
};
use std::path::Path;
const SOURCE: &str = include_str!("../../../examples/Tracks.vk");

#[test]
fn overlapping_tracks_apply_in_order_and_seek_without_drift() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&root).unwrap();
    let mut playback = Playback::default();
    let mut sample = |src: &str, t| {
        let scene = scene::parse(src).unwrap().remove(0);
        let frame = playback.sample(scene, &root, &mut assets, t).unwrap().0;
        (
            frame.meshes[0].vertices[0][1],
            playback.clip_events().to_vec(),
        )
    };
    for (t, height) in [
        (0., 1.),
        (1., 1.),
        (2., 1.5),
        (3., 2.),
        (4., 1.75),
        (5., 2.),
        (6., 1.5),
        (7., 1.),
        (4., 1.75),
    ] {
        assert_eq!(sample(SOURCE, t).0, height, "time {t}");
    }
    let muted = SOURCE.replace("keyedOnly: true", "enabled: false");
    assert_eq!(sample(&muted, 4.).0, 2.);
    let fast = SOURCE.replace("keyedOnly: true", "speed: 4");
    assert!(sample(&fast, 0.).1.is_empty());
    assert_eq!(
        sample(&fast, 11.).1,
        [("Pulse".into(), ClipEvent::Looped(2))]
    );
    assert!(sample(&fast, 12.).1.is_empty());
}

#[test]
fn track_validation_rejects_bad_windows_or_parent() {
    for (from, to) in [
        ("duration: 6,", ""),
        ("duration: 6", "duration: 3"),
        ("weight: 0.5", "weight: 2"),
        ("fadeIn: 2", "fadeIn: -1"),
    ] {
        assert!(scene::parse(&SOURCE.replace(from, to)).is_err(), "{to}");
    }
    assert!(
        scene::parse(
            r#"use lyoka
view Bad {
 Scene {
    Cube("Box") {
        ClipTrack("Invalid", animation:"Walk")
    }
 }
}"#
        )
        .is_err()
    );
}
