//! Clip clocks sample independently and deliver each crossing exactly once.
use glam::Mat4;
use lyoka_assets::{Assets, ClipEvent, ClipMode, ClipState};
use std::path::Path;

#[test]
fn pause_resume_seek_stop_and_complete() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let model = Assets::new(&dir).unwrap().model(&dir, "Gem.gltf").unwrap();
    let mut player = model.play("Linear", ClipMode::Once).unwrap();
    assert_eq!(model.clip_durations().unwrap(), [4., 4., 4.]);
    player.set_speed(2.).unwrap();
    assert_eq!(player.advance(0.5).unwrap(), None);
    player.pause();
    assert_eq!(player.advance(4.).unwrap(), None);
    assert_eq!(player.time(), 1.);
    player.seek(2.).unwrap();
    assert_eq!(player.state(), ClipState::Paused);
    assert_eq!(
        player.sample(Mat4::IDENTITY, None).unwrap()[0].vertices[0][1],
        2.
    );
    player.resume();
    assert_eq!(player.advance(1.).unwrap(), Some(ClipEvent::Completed));
    assert_eq!(player.time(), 4.);
    assert_eq!(player.advance(1.).unwrap(), None);
    assert_eq!(player.state(), ClipState::Completed);
    player.stop();
    player.resume();
    assert_eq!(player.state(), ClipState::Stopped);
    assert_eq!(player.time(), 0.);
    player.restart();
    player.set_speed(0.).unwrap();
    assert_eq!(player.advance(9.).unwrap(), None);
    assert_eq!(player.time(), 0.);
    assert!(player.set_speed(-1.).is_err());
    assert!(player.seek(f64::NAN).is_err());
    assert!(player.advance(-1.).is_err());
}

#[test]
fn repeat_events_count_full_cycles_and_keep_overshoot() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let model = Assets::new(&dir).unwrap().model(&dir, "Vase.glb").unwrap();
    let mut ping = model.play("0", ClipMode::PingPong).unwrap();
    let mut once = model.play("Bend", ClipMode::OnceAndBack).unwrap();
    let mut repeat = model.play("Bend", ClipMode::Loop).unwrap();
    assert_eq!(ping.advance(11.).unwrap(), Some(ClipEvent::Looped(2)));
    assert_eq!(ping.time(), 1.);
    assert_eq!(
        ping.sample(Mat4::IDENTITY, None).unwrap()[0].vertices,
        model.sample(Mat4::IDENTITY, Some("Bend"), 1.).unwrap()[0].vertices
    );
    assert_eq!(repeat.advance(11.).unwrap(), Some(ClipEvent::Looped(5)));
    assert_eq!(repeat.time(), 1.);
    assert_eq!(once.time(), 0.);
    assert_eq!(once.advance(2.).unwrap(), None);
    assert_eq!(once.time(), 2.);
    assert_eq!(once.advance(2.).unwrap(), Some(ClipEvent::Completed));
    assert_eq!(once.time(), 0.);
    assert_eq!(ping.event_between(4., 4.).unwrap(), None);
    assert_eq!(ping.event_between(5., 2.).unwrap(), None);
}
