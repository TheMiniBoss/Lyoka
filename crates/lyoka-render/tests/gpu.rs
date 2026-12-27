//! Native device integration tests for Windows and macOS.
use lyoka_core::{Mat4, Vec3};
use lyoka_render::{Frame, Object, Primitive, Renderer};

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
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

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn surface_lighting_modes() {
    use lyoka_render::Material;
    let renderer = Renderer::new().unwrap();
    let mut scene = Frame {
        radiance: Vec3::ZERO,
        toward_light: Vec3::Z,
        ..Default::default()
    };
    scene.objects.push(Object {
        shape: Primitive::Cube,
        world: Mat4::IDENTITY,
        color: Vec3::ONE,
    });
    scene.materials.insert(
        0,
        Material {
            color: Vec3::X * 0.25,
            unlit: true,
            ..Default::default()
        },
    );
    let pixel = |frame: &Frame| {
        let rgba = renderer.rgba(frame, 65, 65).unwrap();
        let i = (32 * 65 + 32) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let unlit = pixel(&scene);
    assert!(
        unlit[0] > 100 && unlit[1] == 0 && unlit[2] == 0,
        "{unlit:?}"
    );
    scene.radiance = Vec3::splat(10.);
    assert_eq!(unlit, pixel(&scene));
    scene.radiance = Vec3::ZERO;
    scene.materials.insert(
        0,
        Material {
            emissive: Vec3::Z,
            emissive_intensity: 3.,
            color: Vec3::ZERO,
            ..Default::default()
        },
    );
    let emission = pixel(&scene);
    assert!(
        emission[2] > 210 && emission[0] == 0 && emission[1] == 0,
        "{emission:?}"
    );
    scene.materials.insert(
        0,
        Material {
            occlusion: Some(std::sync::Arc::new(lyoka_assets::RgbaImage::new(1, 1))),
            ..Default::default()
        },
    );
    assert_eq!(pixel(&scene), [0, 0, 0]);
    scene.radiance = Vec3::ONE;
    assert!(pixel(&scene)[0] > 0);
}

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn cutout_reveals_the_next_surface_without_writing_depth() {
    use lyoka_render::Material;
    let renderer = Renderer::new().unwrap();
    let mut scene = Frame {
        shadows: true,
        ..Default::default()
    };
    for (i, color) in [Vec3::X, Vec3::Y].into_iter().enumerate() {
        scene.objects.push(Object {
            shape: Primitive::Cube,
            world: Mat4::from_translation(Vec3::NEG_Z * (i as f32 * 1.5)),
            color,
        });
        scene.materials.insert(
            i,
            Material {
                unlit: true,
                color,
                ..Default::default()
            },
        );
    }
    let tex = lyoka_assets::RgbaImage::from_raw(1, 1, vec![255, 255, 255, 64]).unwrap();
    scene.materials.get_mut(&0).unwrap().albedo = Some(tex.into());
    for (threshold, red) in [(0., true), (0.5, false), (0.24, true)] {
        scene.materials.get_mut(&0).unwrap().opacity_threshold = threshold;
        let pixels = renderer.rgba(&scene, 65, 65).unwrap();
        let i = (32 * 65 + 32) * 4;
        assert!(if red {
            pixels[i] > pixels[i + 1]
        } else {
            pixels[i + 1] > pixels[i]
        });
    }
}

#[test]
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    ignore = "requires DirectX 12 or Metal"
)]
fn translucent_layers_mix_in_linear_space_and_obey_opaque_depth() {
    use lyoka_render::Material;
    let renderer = Renderer::new().unwrap();
    let sample = |reverse: bool| {
        let mut scene = Frame::default();
        let mut layers = [
            (1., Vec3::X, true),
            (0., Vec3::Y, true),
            (-1., Vec3::Z, false),
            (-2., Vec3::ONE, true),
        ];
        if reverse {
            layers.reverse()
        }
        for (i, (z, color, transparent)) in layers.into_iter().enumerate() {
            scene.objects.push(Object {
                shape: Primitive::Plane,
                world: Mat4::from_translation(Vec3::Z * z)
                    * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2),
                color,
            });
            scene.materials.insert(
                i,
                Material {
                    color,
                    unlit: true,
                    opacity: 0.5,
                    transparent,
                    ..Default::default()
                },
            );
        }
        let bytes = renderer.rgba(&scene, 65, 65).unwrap();
        let i = (32 * 65 + 32) * 4;
        [bytes[i], bytes[i + 1], bytes[i + 2]]
    };
    let rgb = sample(false);
    assert_eq!(rgb, sample(true));
    // Half red over half green over solid blue = (0.5, 0.25, 0.25) before sRGB.
    for (value, expected) in rgb.into_iter().zip([188, 137, 137]) {
        assert!(value.abs_diff(expected) <= 2, "{rgb:?}");
    }
}
