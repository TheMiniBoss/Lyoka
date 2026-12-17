//! Native device integration test. Run explicitly on a graphics-capable machine.
use lyoka_core::{Mat4, Vec3};
use lyoka_render::{Frame, Object, Primitive, Renderer};

#[test]
#[ignore = "requires DirectX 12 or Metal"]
fn depth_and_transforms() {
    let renderer = Renderer::new().unwrap();
    println!("{}", renderer.adapter());
    let mut scene = Frame::default();
    scene.objects.push(Object {
        shape: Primitive::Sphere,
        world: Mat4::from_translation(Vec3::Z),
        color: Vec3::X,
    });
    scene.objects.push(Object {
        shape: Primitive::Cube,
        world: Mat4::IDENTITY,
        color: Vec3::Y,
    });
    let center = |frame: &Frame| {
        let bytes = renderer.rgba(frame, 129, 97).unwrap();
        assert_eq!(bytes.len(), 129 * 97 * 4);
        let offset = (48 * 129 + 64) * 4;
        (bytes[offset], bytes[offset + 1])
    };
    let (r, g) = center(&scene);
    assert!(r > g, "near sphere must occlude the cube");
    scene.objects.reverse();
    assert_eq!(center(&scene), (r, g));
    scene.objects[1].world = Mat4::from_translation(Vec3::X * 2.);
    let (r, g) = center(&scene);
    assert!(g > r, "moving the sphere must reveal the cube");
}
