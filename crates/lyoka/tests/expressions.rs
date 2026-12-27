//! Named controls leave unselected animation channels active.
use lyoka::{assets::Assets, runtime::prepare};
use std::path::Path;

#[test]
fn named_control_keeps_the_other_weight_animated() {
    let source = include_str!("../../../examples/Expressions.vk");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut assets = Assets::new(&dir).unwrap();
    let mut sample = |s: &str, t| prepare(s, &dir, &mut assets, t).map(|p| p.0.meshes);
    for t in [0., 1., 2.] {
        let meshes = sample(source, t).unwrap();
        assert_eq!(meshes[1].vertices[0][1], 1.5);
        assert_eq!(meshes[1].vertices[1][0], meshes[0].vertices[1][0]);
    }
    let muted = sample(
        &source.replace("weight: 0.5", "enabled: false, weight: 0.5"),
        0.,
    )
    .unwrap();
    assert_eq!(muted[0].vertices, muted[1].vertices);
    assert!(sample(&source.replace("Height", "Unknown"), 1.).is_err());
    assert!(sample(&source.replace("Crystal", "Other"), 1.).is_err());
}
