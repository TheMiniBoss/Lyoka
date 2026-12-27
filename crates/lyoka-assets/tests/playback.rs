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

#[test]
fn keyed_overlay_preserves_translation_while_full_fade_returns_to_rest() {
    use glam::Vec3;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // Translation and rotation clips target different channels of one mesh.
    let values: [f32; 17] = [
        0.,
        0.,
        0.,
        1.,
        0.,
        0.,
        0.,
        1.,
        0.,
        0.,
        4.,
        0.,
        0.,
        0.,
        0.,
        -std::f32::consts::FRAC_1_SQRT_2,
        -std::f32::consts::FRAC_1_SQRT_2,
    ];
    let bytes: Vec<_> = values.into_iter().flat_map(f32::to_le_bytes).collect();
    std::fs::write(dir.join("motion.bin"), bytes).unwrap();
    std::fs::write(dir.join("motion.gltf"),r#"{
      "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],
      "nodes":[{"mesh":0,"translation":[2,0,0]}],
      "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
      "buffers":[{"uri":"motion.bin","byteLength":68}],
      "bufferViews":[{"buffer":0,"byteLength":68}],
      "accessors":[
        {"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
        {"bufferView":0,"byteOffset":36,"componentType":5126,"count":1,"type":"SCALAR","min":[0],"max":[0]},
        {"bufferView":0,"byteOffset":40,"componentType":5126,"count":1,"type":"VEC3"},
        {"bufferView":0,"byteOffset":52,"componentType":5126,"count":1,"type":"VEC4"}
      ],
      "animations":[
        {"samplers":[{"input":1,"output":2}],"channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}]},
        {"samplers":[{"input":1,"output":3}],"channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}]}
      ]
    }"#).unwrap();
    let model = Assets::new(dir).unwrap().model(dir, "motion.gltf").unwrap();
    let shift = model.play("0", ClipMode::Once).unwrap();
    let spin = model.play("1", ClipMode::Once).unwrap();
    let pose = |second| {
        model
            .sample_layers(Mat4::IDENTITY, &[shift.layer(1.).unwrap(), second], None)
            .unwrap()[0]
            .world
    };
    assert_eq!(pose(shift.layer(0.5).unwrap().additive()).w_axis.x, 5.);
    let stacked = model
        .sample_layers(
            Mat4::IDENTITY,
            &[spin.layer(1.).unwrap(), spin.layer(0.5).unwrap().additive()],
            None,
        )
        .unwrap()[0]
        .world;
    assert!(
        stacked
            .transform_vector3(Vec3::X)
            .abs_diff_eq((Vec3::Y - Vec3::X).normalize(), 1e-5)
    );
    let mixed = pose(spin.layer(0.5).unwrap());
    assert_eq!(mixed.w_axis.x, 3.);
    assert!(
        mixed
            .transform_vector3(Vec3::X)
            .abs_diff_eq((Vec3::X + Vec3::Y).normalize(), 1e-5)
    );
    assert_eq!(pose(spin.layer(0.5).unwrap().keyed_only()).w_axis.x, 4.);
    assert_eq!(pose(spin.layer(1.).unwrap()).w_axis.x, 2.);
    assert_eq!(pose(spin.layer(0.).unwrap()).w_axis.x, 4.);
    assert!(spin.layer(f32::NAN).is_err());
    let other = Assets::new(dir).unwrap().model(dir, "motion.gltf").unwrap();
    assert!(
        other
            .sample_layers(Mat4::IDENTITY, &[spin.layer(1.).unwrap()], None)
            .is_err()
    );
}

#[test]
fn additive_morphs_use_authored_defaults_or_a_fixed_reference() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let model = Assets::new(&dir).unwrap().model(&dir, "Gem.gltf").unwrap();
    let mut player = model.play("Linear", ClipMode::Once).unwrap();
    let base = player.layer(1.).unwrap();
    player.seek(2.).unwrap();
    let height = |layer, weights: Option<&[f32]>| {
        model
            .sample_layers(Mat4::IDENTITY, &[player.layer(1.).unwrap(), layer], weights)
            .unwrap()[0]
            .vertices[0][1]
    };
    assert_eq!(height(base.additive(), None), 1.75);
    assert_eq!(
        height(player.layer(0.5).unwrap().additive_from(0.).unwrap(), None),
        2.5
    );
    assert_eq!(
        height(player.layer(1.).unwrap().additive(), Some(&[0., 0.])),
        1.
    );
    for invalid in [f64::NAN, -1., 4.1] {
        assert!(player.layer(1.).unwrap().additive_from(invalid).is_err());
    }
    assert!(player.layer(1.).unwrap().subtree("Missing").is_err());
}

#[test]
fn duplicate_names_are_excluded_from_masks() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = include_str!("../../../examples/Models/Vase.gltf").replace("\"Tip\"", "\"Base\"");
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    for file in ["Vase.bin", "Vase.png"] {
        std::fs::copy(assets.join(file), dir.join(file)).unwrap();
    }
    std::fs::write(dir.join("duplicate.gltf"), source).unwrap();
    let model = Assets::new(dir)
        .unwrap()
        .model(dir, "duplicate.gltf")
        .unwrap();
    assert_eq!(model.mask_roots(), ["Vase"]);
    assert!(
        model
            .play("Bend", ClipMode::Once)
            .unwrap()
            .layer(1.)
            .unwrap()
            .subtree("Base")
            .is_err()
    );
}

#[test]
fn markers_count_arrivals_once_even_across_many_cycles() {
    use lyoka_assets::MarkerCrossings;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let model = Assets::new(&dir).unwrap().model(&dir, "Vase.glb").unwrap();
    let hits = |mode, at, from, to| {
        let MarkerCrossings { forward, reverse } = model
            .play("Bend", mode)
            .unwrap()
            .marker_between(at, from, to)
            .unwrap();
        (forward, reverse)
    };
    use ClipMode::*;
    assert_eq!(hits(PingPong, 1., 0., 9.), (3, 2));
    assert_eq!(hits(PingPong, 1., 1., 3.), (0, 1));
    assert_eq!(hits(PingPong, 2., 0., 10.), (3, 0));
    assert_eq!(hits(PingPong, 0., 0., 10.), (0, 2));
    assert_eq!(hits(Loop, 0., 0., 2.), (1, 0));
    assert_eq!(hits(Loop, 2., 0., 2.), (1, 0));
    assert_eq!(hits(Loop, 0.5, 0.5, 2_000_000_000.5), (1_000_000_000, 0));
    assert_eq!(hits(OnceAndBack, 1., 0., 50.), (1, 1));
    assert_eq!(hits(OnceAndBack, 0., 0., 50.), (0, 1));
    assert_eq!(hits(Once, 0., 0., 50.), (0, 0));
    assert_eq!(hits(Once, 2., 0., 50.), (1, 0));
    assert_eq!(hits(Loop, 1., 2., 0.), (0, 0));
    let player = model.play("Bend", Loop).unwrap();
    for at in [-1., 2.1, f64::NAN] {
        assert!(player.marker_between(at, 0., 1.).is_err());
    }
    assert!(player.marker_between(1., 0., f64::MAX).is_err());
}

#[test]
fn trim_rebases_the_clock_but_keeps_markers_and_references_in_source_time() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Models");
    let model = Assets::new(&dir).unwrap().model(&dir, "Gem.gltf").unwrap();
    let mut p = model.play("Linear", ClipMode::PingPong).unwrap();
    p.set_speed(2.).unwrap();
    p.seek(3.).unwrap();
    p.set_range(1., 2.).unwrap();
    assert_eq!((p.time(), p.duration(), p.source_duration()), (1., 1., 4.));
    assert_eq!(p.advance(0.5).unwrap(), None);
    assert_eq!(p.time(), 2.);
    assert_eq!(
        p.sample(Mat4::IDENTITY, None).unwrap()[0].vertices[0][1],
        2.
    );
    assert_eq!(p.advance(0.25).unwrap(), None);
    assert_eq!(p.time(), 1.5);
    assert!(p.layer(1.).unwrap().additive_from(3.).is_ok());
    for (a, b) in [(-1., 1.), (1., 1.), (2., 1.), (1., 5.), (f64::NAN, 2.)] {
        assert!(p.set_range(a, b).is_err());
        assert_eq!(p.time(), 1.5);
    }
    assert_eq!(p.advance(0.25).unwrap(), Some(ClipEvent::Looped(1)));
    assert_eq!(p.marker_between(0.5, 0., 10.).unwrap(), Default::default());
    assert_eq!(p.marker_between(1., 0., 10.).unwrap().reverse, 5);
    assert_eq!(p.marker_between(2., 0., 10.).unwrap().forward, 5);
    p.set_range(0., p.source_duration()).unwrap();
    assert_eq!(p.time(), 0.);
}
