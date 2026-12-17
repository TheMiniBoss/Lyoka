//! Terrain generation for a single offline camera.
use crate::{
    runtime::{color, number},
    scene::Scene,
};
use lyoka_assets::{Assets, Material, Mesh};
use lyoka_core::{Mat4, Vec3};
use lyoka_render::Frame;
use lyoka_vk::Value;
use std::path::Path;

fn pine() -> std::sync::Arc<[lyoka_assets::Vertex]> {
    let mut vertices = Vec::new();
    for (bottom, top, radius) in [(-0.02, 0.64, 0.28), (0.32, 1., 0.22)] {
        let edge = |i: f32| {
            let (s, c) = (i * std::f32::consts::TAU / 7.).sin_cos();
            Vec3::new(s * radius, bottom, c * radius)
        };
        for i in 0..7 {
            let a = edge(i as f32);
            let b = edge((i + 1) as f32);
            let tip = Vec3::Y * top;
            let n = (b - a).cross(tip - a).normalize();
            for p in [a, b, tip] {
                vertices.push([p.x, p.y, p.z, n.x, n.y, n.z, 0., 0.]);
            }
        }
    }
    vertices.into()
}

pub fn build(
    scene: &Scene,
    base: &Path,
    assets: &mut Assets,
    frame: &mut Frame,
) -> Result<usize, String> {
    let mut vegetation = Vec::new();
    let tree = pine();
    let eye = scene
        .nodes
        .iter()
        .find(|n| n.declaration.name == "lyoka.Camera")
        .map_or(Vec3::ZERO, |n| n.world.w_axis.truncate());
    for entry in &scene.nodes {
        let d = &entry.declaration;
        if d.name != "lyoka.Landscape" {
            continue;
        }
        let Some(Value::List(size)) = d.arg("size") else {
            return Err("missing landscape size".into());
        };
        let w = size[0].as_number().unwrap() as f32;
        let h = size[1].as_number().unwrap() as f32;
        let map = d
            .arg("heightmap")
            .and_then(Value::as_str)
            .map(|p| assets.texture(base, p))
            .transpose()?;
        let amplitude = number(d, "height", if map.is_some() { 1. } else { 0. });
        let level = number(d, "resolution", 64.) as u32;
        if !(2..=256).contains(&level) {
            return Err("terrain resolution must be 2..256".into());
        }
        let ratio = eye.distance(entry.world.w_axis.truncate()) / w.max(h);
        let lod = if ratio > 4. {
            4
        } else if ratio > 2. {
            2
        } else {
            1
        };
        let steps = (level / lod).max(2);
        let at = |u: f32, v: f32| {
            let y = if let Some(image) = &map {
                let x = (u.clamp(0., 1.) * (image.width() - 1) as f32).round() as u32;
                let z = (v.clamp(0., 1.) * (image.height() - 1) as f32).round() as u32;
                image[(x, z)][0] as f32 / 255.
            } else {
                0.48 + 0.29 * (u * 16. + v * 3.).sin() * (v * 14.).cos()
                    + 0.13 * (v * 25. - u * 11.).cos()
                    + 0.05 * (u * 54. + v * 21.).sin()
            };
            Vec3::new((u - 0.5) * w, y * amplitude, (v - 0.5) * h)
        };
        let mut vertices = Vec::with_capacity((steps * steps * 6) as usize);
        let delta = 1. / steps as f32;
        let mut grid = Vec::new();
        for j in 0..=steps {
            for i in 0..=steps {
                let u = i as f32 * delta;
                let v = j as f32 * delta;
                let p = at(u, v);
                let n = (at(u, v + delta) - at(u, v - delta))
                    .cross(at(u + delta, v) - at(u - delta, v))
                    .normalize();
                grid.push([p.x, p.y, p.z, n.x, n.y, n.z, u, v]);
            }
        }
        for j in 0..steps {
            for i in 0..steps {
                let a = j * (steps + 1) + i;
                let b = a + steps + 1;
                vertices.extend([a, b, a + 1, a + 1, b, b + 1].map(|index| grid[index as usize]));
            }
        }
        let material = Material {
            color: if d.arg("color").is_some() {
                color(d)
            } else {
                Vec3::new(0.18, 0.31, 0.13)
            },
            albedo: d
                .arg("texture")
                .and_then(Value::as_str)
                .map(|p| assets.texture(base, p))
                .transpose()?,
            ..Default::default()
        };
        frame.meshes.push(Mesh {
            world: entry.world,
            vertices: vertices.into(),
            material,
        });
        let count = number(d, "vegetation", 0.) as u32;
        if count > 4096 {
            return Err("vegetation limit is 4096".into());
        }
        for i in 0..count {
            let f = i as f32 + 0.5;
            let p = at((f * 0.7548777).fract(), (f * 0.5698403).fract());
            let scale = 0.3 + 0.65 * (f * 0.1381).fract();
            let world = entry.world
                * Mat4::from_translation(p - Vec3::Y * 0.025)
                * Mat4::from_scale(Vec3::splat(scale));
            let color = Vec3::new(0.035, 0.18, 0.085) * (0.65 + 0.75 * (f * 0.73).fract());
            vegetation.push(Mesh {
                world,
                vertices: tree.clone(),
                material: Material {
                    color,
                    ..Default::default()
                },
            });
        }
    }
    let terrain_count = frame.meshes.len();
    frame.meshes.extend(vegetation);
    Ok(terrain_count)
}

#[test]
fn sampled_height_and_subdivisions() {
    let dir = tempfile::tempdir().unwrap();
    lyoka_assets::RgbaImage::from_raw(2, 2, vec![255; 16])
        .unwrap()
        .save(dir.path().join("map.png"))
        .unwrap();
    let mut assets = Assets::new(dir.path()).unwrap();
    let src = r#"view Hills {
        lyoka.Scene {
            lyoka.Camera("Eye", position: [0, 1, 3])
            lyoka.Landscape("Ground", size: [8, 8], heightmap: "map.png", height: 2, resolution: 8)
        }
    }"#;
    let frame = crate::runtime::load(src, dir.path(), &mut assets, 0.).unwrap();
    let verts = &frame.meshes[0].vertices;
    assert_eq!(verts.len(), 8 * 8 * 6);
    assert!(verts.iter().all(|v| v[1] == 2. && v[4] == 1.));
    assert!(crate::scene::parse(&src.replace("resolution: 8", "resolution: 8.5")).is_err());
}
