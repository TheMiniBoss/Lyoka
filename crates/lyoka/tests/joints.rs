//! Joint dynamics, validation and deterministic sampling.
use lyoka::{Mat4, Vec3, assets::Assets, runtime::Playback, scene, vk};
use std::path::Path;

fn sample(playback: &mut Playback, source: &str, t: f32) -> scene::Scene {
    let base = Path::new(".");
    playback
        .sample(
            scene::parse(source).unwrap().remove(0),
            base,
            &mut Assets::new(base).unwrap(),
            t,
        )
        .unwrap()
        .1
}

fn pose(scene: &scene::Scene, id: &str) -> Mat4 {
    scene
        .nodes
        .iter()
        .find(|n| vk::name(&n.declaration) == Ok(id))
        .unwrap()
        .world
}

const DEMO: &str = include_str!("../../../examples/Mechanisms.vk");

#[test]
fn mechanisms_follow_constraints_and_rewind() {
    let mut playback = Playback::default();
    let first = sample(&mut playback, DEMO, 0.5);
    let arm = pose(&first, "Arm");
    assert!((arm.w_axis.x + 2.).abs() > 0.1);
    assert!(
        arm.transform_point3(Vec3::Y * 0.5)
            .abs_diff_eq(Vec3::new(-2., 2.5, 0.), 0.015)
    );
    assert!(pose(&first, "Weight").w_axis.y < 1.3);
    let later = sample(&mut playback, DEMO, 3.);
    let shuttle = pose(&later, "Shuttle").w_axis.truncate();
    assert!(
        shuttle.abs_diff_eq(Vec3::new(2.75, 1., 0.), 0.015),
        "{shuttle:?}"
    );
    let replay = sample(&mut playback, DEMO, 0.5);
    assert_eq!(arm, pose(&replay, "Arm"));
}

fn fixture(options: &str) -> String {
    format!(
        r#"use lyoka
view J {{
    Scene {{
        Camera("Eye")
        Joint("Link",bodyA:"Base",bodyB:"Box",{options})
        Cube("Base",position:[0,2,0]) {{
            RigidBody("Mount")
        }}
        Cube("Box",position:[0,1,0]) {{
            RigidBody("Load",dynamic:true,velocity:[1,0,0])
        }}
    }}
}}"#
    )
}

#[test]
fn fixed_ball_and_rope_resolve_forward_references() {
    for kind in ["fixed", "ball", "rope"] {
        let options = if kind == "rope" {
            r#"kind:"rope",length:1.5"#.into()
        } else {
            format!(r#"kind:"{kind}",anchorB:[0,1,0]"#)
        };
        let sampled = sample(&mut Playback::default(), &fixture(&options), 0.5);
        let body = pose(&sampled, "Box");
        let center = body.w_axis.truncate();
        let base = Vec3::Y * 2.;
        match kind {
            "fixed" => assert!(center.abs_diff_eq(Vec3::Y, 0.01)),
            "ball" => {
                assert!(center.x.abs() > 0.05);
                assert!(body.transform_point3(Vec3::Y).abs_diff_eq(base, 0.01));
            }
            _ => assert!((1.45..1.55).contains(&center.distance(base))),
        }
    }
}

#[test]
fn motor_uses_degrees_and_stops_at_hinge_limit() {
    let src =
        fixture(r#"kind:"hinge",axis:[0,0,2],anchorA:[0,-1,0],limits:[-60,60],motorSpeed:90"#);
    let mut playback = Playback::default();
    for (time, degrees) in [(0.5, 45_f32), (2., 60.)] {
        let body = pose(&sample(&mut playback, &src, time), "Box");
        let axis = body.transform_vector3(Vec3::X);
        assert!(
            (axis.y.atan2(axis.x).to_degrees() - degrees).abs() < 2.,
            "{axis:?}"
        );
    }
}

#[test]
fn reject_invalid_joint_declarations() {
    for args in [
        r#"kind:"unknown""#,
        r#"kind:"rope""#,
        r#"kind:"spring",length:-1"#,
        r#"kind:"slider",axis:[0,0,0]"#,
        r#"kind:"slider",limits:[1,0]"#,
        r#"kind:"hinge",limits:[-200,90]"#,
        r#"kind:"fixed",motorSpeed:3"#,
        r#"kind:"hinge",maxForce:2"#,
    ] {
        assert!(scene::parse(&fixture(args)).is_err(), "{args}");
    }
    for target in ["Base", "Missing", "Eye", "Load"] {
        assert!(
            scene::parse(
                &fixture(r#"kind:"ball""#).replace("bodyB:\"Box\"", &format!("bodyB:\"{target}\""))
            )
            .is_err()
        );
    }
}
