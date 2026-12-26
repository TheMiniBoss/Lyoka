//! Collision masks, sensor traversal and fixed-step event replay.
use lyoka::{assets::Assets, runtime::Playback, scene};
use std::path::Path;

const DEMO: &str = include_str!("../../../examples/Checkpoint.vk");

fn sample(playback: &mut Playback, source: &str, t: f32) -> scene::Scene {
    let base = Path::new(".");
    let scene = scene::parse(source).unwrap().remove(0);
    playback
        .sample(scene, base, &mut Assets::new(base).unwrap(), t)
        .unwrap()
        .1
}

fn ball_height(s: &scene::Scene) -> f32 {
    s.nodes
        .iter()
        .find(|n| lyoka::vk::name(&n.declaration) == Ok("Ball"))
        .unwrap()
        .world
        .w_axis
        .y
}

#[test]
fn sensor_reports_both_edges_without_deflecting_the_ball() {
    let s = sample(&mut Playback::default(), DEMO, 1.);
    let hits = s.contacts.iter().filter(|e| e.sensor).collect::<Vec<_>>();
    assert_eq!(hits.len(), 2);
    assert!(hits[0].started && !hits[1].started);
    let impact = s.contacts.iter().find(|e| !e.sensor && e.started).unwrap();
    assert!(hits[0].step < hits[1].step && hits[1].step < impact.step);
    assert!(ball_height(&s) > 0.5);
    for filtered in [
        DEMO.replace("collisionMask: 4", "collisionMask: 0"),
        DEMO.replace("collisionMask: 3", "collisionMask: 1"),
    ] {
        let other = sample(&mut Playback::default(), &filtered, 1.);
        assert!(!other.contacts.iter().any(|e| e.sensor));
        assert!((ball_height(&other) - ball_height(&s)).abs() < 1e-4);
    }
    let no_floor = DEMO.replace("collisionMask: 3", "collisionMask: 2");
    let other = sample(&mut Playback::default(), &no_floor, 1.);
    assert!(other.contacts.iter().all(|e| e.sensor));
    assert!(ball_height(&other) < 0.);
}

#[test]
fn incremental_contacts_do_not_repeat_and_rewind_replays() {
    let mut playback = Playback::default();
    let mut observed = Vec::new();
    for time in [0., 0.55, 0.7, 1.] {
        observed.extend(sample(&mut playback, DEMO, time).contacts);
    }
    assert!(sample(&mut playback, DEMO, 1.).contacts.is_empty());
    assert!(sample(&mut playback, DEMO, 0.).contacts.is_empty());
    let replay = sample(&mut playback, DEMO, 1.);
    assert_eq!(observed, replay.contacts.into_iter().collect::<Vec<_>>());
    assert_eq!(replay.dropped_contacts, 0);
}

#[test]
fn bit_fields_are_exact_unsigned_integers() {
    for mask in ["-1", "65536", "1.5", "true"] {
        assert!(
            scene::parse(&DEMO.replace("collisionMask: 3", &format!("collisionMask: {mask}")))
                .is_err()
        );
    }
}
