use super::*;

fn node(kind: &str, id: &str, args: &[(&str, Value)]) -> ChildView {
    let mut view = ChildView {
        children: Vec::new(),
        name: format!("lyoka.{kind}"),
        args: vec![(None, Value::Text(id.into()))],
    };
    for (key, value) in args {
        view.args.push((Some(key.to_string()), value.clone()));
    }
    view
}

fn xyz(x: i64, y: i64, z: i64) -> Value {
    Value::List(vec![Value::Int(x), Value::Int(y), Value::Int(z)])
}

#[test]
fn forward_reference_applies_degrees_and_scale() {
    let built = build(&[
        node(
            "Camera",
            "Eye",
            &[("parent", "Rig".into()), ("position", xyz(0, 0, -1))],
        ),
        node(
            "Entity",
            "Rig",
            &[("rotation", xyz(0, 90, 0)), ("scale", xyz(1, 1, 3))],
        ),
    ])
    .unwrap();
    let point = built
        .scene
        .global_transform(built.entities[0])
        .unwrap()
        .transform_point3(Vec3::ZERO);
    assert!(point.abs_diff_eq(Vec3::new(-3., 0., 0.), 1e-5));
}

#[test]
fn rejects_invalid_links() {
    let a = node("Entity", "A", &[("parent", "B".into())]);
    let b = node("Entity", "B", &[("parent", "A".into())]);
    assert!(
        build(std::slice::from_ref(&a))
            .err()
            .unwrap()
            .contains("unknown parent")
    );
    assert!(
        build(&[a.clone(), a.clone()])
            .err()
            .unwrap()
            .contains("duplicate name")
    );
    assert!(build(&[a, b]).err().unwrap().contains("cycle"));
}

#[test]
fn rejects_invalid_arguments() {
    for child in [
        node("Camera", "Eye", &[("fieldOfView", Value::Int(180))]),
        node("Camera", "Eye", &[("fieldOfView", Value::Number(f64::NAN))]),
        node("Model", "Body", &[]),
        node(
            "Material",
            "Paint",
            &[("parent", "Body".into()), ("metallic", Value::Number(1.1))],
        ),
        node("Entity", "Rig", &[("position", Value::List(vec![]))]),
        node(
            "Entity",
            "Rig",
            &[("scale", xyz(1, 1, 1)), ("scale", xyz(2, 2, 2))],
        ),
        node("Entity", "Rig", &[("typo", Value::Int(1))]),
        node("DirectionalLight", "Sun", &[("shadows", Value::Int(1))]),
        node(
            "Landscape",
            "Ground",
            &[("size", Value::List(vec![Value::Int(-1), Value::Int(1)]))],
        ),
        node("Scene", "Nested", &[]),
    ] {
        assert!(parse(&child).is_err(), "{child:?}");
    }
}

#[test]
fn model_and_material_declarations_are_linked() {
    let built = build(&[
        node("Model", "Body", &[("source", "Models/Car.glb".into())]),
        node(
            "Material",
            "Paint",
            &[("parent", "Body".into()), ("color", "#B82020".into())],
        ),
    ])
    .unwrap();
    assert_eq!(
        built.scene.parent(built.entities[1]),
        Ok(Some(built.entities[0]))
    );
}

#[test]
fn native_playback_options() {
    let play = (Some("autoplay".into()), Value::Bool(true));
    let speed = |n| (Some("speed".into()), Value::Int(n));
    assert_eq!(playback_rate(&[]), Ok(0.));
    assert_eq!(
        playback_rate(&[(Some("preview".into()), Value::Bool(true))]),
        Ok(0.)
    );
    assert_eq!(playback_rate(std::slice::from_ref(&play)), Ok(1.));
    assert_eq!(playback_rate(&[speed(4), play.clone()]), Ok(4.));
    assert_eq!(playback_rate(&[play.clone(), speed(0)]), Ok(0.));
    assert!(playback_rate(&[play.clone(), play]).is_err());
    assert!(playback_rate(&[speed(-1)]).is_err());
    assert!(playback_rate(&[speed(5)]).is_err());
    assert!(playback_rate(&[(Some("autoplay".into()), Value::Int(1))]).is_err());
}

/// Veka Editor suggests what `signatures` of plugin.vk says: it must match what the plugin accepts.
#[test]
fn manifest_signatures_match_the_catalog() {
    use veka_lang::ast::{Expr, ExprKind};
    fn fields(e: &Expr) -> &[(String, Expr)] {
        let ExprKind::Record(fields) = &e.kind else {
            panic!("expected a record");
        };
        fields
    }
    fn get<'a>(e: &'a Expr, key: &str) -> &'a Expr {
        let found = fields(e).iter().find(|(name, _)| name == key);
        &found.unwrap_or_else(|| panic!("missing {key}")).1
    }
    let manifest = veka_lang::parse_expr(include_str!("../../../plugin.vk")).unwrap();
    let signatures = get(&manifest, "signatures");
    assert_eq!(fields(signatures).len(), COMPONENTS.len() + 1);
    let params = |name: &str| -> Vec<&str> {
        let params = fields(get(get(signatures, name), "params"));
        params.iter().map(|(name, _)| name.as_str()).collect()
    };
    for component in COMPONENTS {
        // `name` reads it first, without a label.
        let first = fields(get(get(signatures, component.name), "unlabeled"));
        assert!(
            matches!(first, [(name, _)] if name == "name"),
            "{}",
            component.name
        );
        let expected: Vec<_> = component
            .properties
            .iter()
            .chain(COMMON)
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(params(component.name), expected, "{}", component.name);
    }
    for name in params("Scene") {
        let value = if name == "autoplay" {
            Value::Bool(true)
        } else {
            Value::Int(1)
        };
        playback_rate(&[(Some(name.into()), value)]).unwrap();
    }
}

#[test]
fn rejects_invalid_motion_parameters() {
    for (key, value) in [
        ("angularVelocity", Value::List(vec![Value::Int(1)])),
        ("gravityScale", Value::Int(-1)),
        ("linearDamping", Value::Int(-1)),
        ("angularDamping", Value::Int(-1)),
        ("lockRotation", Value::Int(1)),
    ] {
        let body = node(
            "RigidBody",
            "Motion",
            &[("parent", "Box".into()), (key, value)],
        );
        assert!(
            build(&[node("Cube", "Box", &[]), body])
                .err()
                .unwrap()
                .contains(key)
        );
    }
}
