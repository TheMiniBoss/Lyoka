//! Local light assignment and directional shadow projection.
use crate::{Frame, Mat4, Vec3};
use glam::{Vec2, camera::rh};

/// Point light or spot with a finite spherical influence volume.
pub struct Light {
    /// World-space origin.
    pub position: Vec3,
    /// Cutoff distance in meters.
    pub range: f32,
    /// Linear RGB luminous intensity.
    pub intensity: Vec3,
    /// Emission axis and full opening angle in radians, or None for a point.
    pub cone: Option<(Vec3, f32)>,
}

pub(super) fn projection(frame: &Frame, light: Vec3) -> Mat4 {
    cascade(frame, light, 12.)
}
pub(super) fn far_projection(frame: &Frame, light: Vec3) -> Mat4 {
    cascade(frame, light, 60.)
}
fn cascade(frame: &Frame, light: Vec3, radius: f32) -> Mat4 {
    let center = frame.camera.transform_point3(Vec3::NEG_Z * (radius * 0.5));
    let up = if light.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    rh::proj::directx::orthographic(-radius, radius, -radius, radius, 0.1, radius * 6.)
        * rh::view::look_at_mat4(center + light * (radius * 3.), center, up)
}

/// Approximate black-body tint from three wavelengths relative to 6500 K.
pub fn temperature(kelvin: f32) -> Vec3 {
    let channel = |nm: f32| {
        let c = 14_387_769. / nm;
        (c / 6500.).exp_m1() / (c / kelvin.clamp(1000., 40000.)).exp_m1()
    };
    let rgb = Vec3::new(channel(610.), channel(550.), channel(460.));
    rgb / rgb.max_element()
}

// Conservative projected bounds, including lights crossing the camera plane.
// A tile stores the offset and length of its tightly packed list of light IDs.
pub(super) fn tiles(
    frame: &Frame,
    vp: Mat4,
    w: u32,
    h: u32,
) -> Result<(Vec<f32>, Vec<u32>), String> {
    let cols = w.div_ceil(32);
    let rows = h.div_ceil(32);
    let mut bins = vec![Vec::<u32>::new(); (cols * rows) as usize];
    let mut data = Vec::new();
    if frame.lights.len() > 256 {
        return Err("at most 256 local lights".into());
    }
    for (id, l) in frame.lights.iter().enumerate() {
        if !l.position.is_finite()
            || !l.range.is_finite()
            || l.range <= 0.
            || !l.intensity.is_finite()
        {
            return Err("invalid light".into());
        }
        let (axis, cos) = match l.cone {
            Some((dir, a)) => (
                dir.try_normalize().ok_or("invalid spot direction")?,
                (a * 0.5).cos(),
            ),
            None => (Vec3::Z, -1.),
        };
        data.extend(l.position.extend(l.range).to_array());
        data.extend(l.intensity.extend(cos).to_array());
        data.extend(axis.extend(0.).to_array());
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = -min;
        let mut behind = 0;
        for i in 0..8 {
            let sign = |mask| if i & mask == 0 { -1. } else { 1. };
            let clip =
                vp * (l.position + l.range * Vec3::new(sign(1), sign(2), sign(4))).extend(1.);
            if clip.w <= 0. {
                behind += 1;
                continue;
            }
            let pixel = (clip.truncate().truncate() / clip.w * Vec2::new(0.5, -0.5) + 0.5)
                * Vec2::new(w as f32, h as f32);
            min = min.min(pixel);
            max = max.max(pixel);
        }
        if behind == 8 {
            continue;
        }
        if behind > 0 {
            min = Vec2::ZERO;
            max = Vec2::new(w as f32, h as f32);
        }
        if max.x < 0. || max.y < 0. {
            continue;
        }
        for y in min.y as u32 / 32..=(max.y as u32 / 32).min(rows - 1) {
            for x in min.x as u32 / 32..=(max.x as u32 / 32).min(cols - 1) {
                bins[(y * cols + x) as usize].push(id as u32);
            }
        }
    }
    if data.is_empty() {
        data.resize(12, 0.);
    }
    let mut lists = vec![0; bins.len() * 2];
    for (i, bin) in bins.into_iter().enumerate() {
        lists[i * 2] = lists.len() as u32;
        lists[i * 2 + 1] = bin.len() as u32;
        lists.extend(bin);
    }
    Ok((data, lists))
}

#[test]
fn bounds_exclude_distant_tiles() {
    let mut f = Frame::default();
    f.lights.push(Light {
        position: Vec3::new(-0.7, 0., 0.),
        range: 0.1,
        intensity: Vec3::ONE,
        cone: None,
    });
    let (_, lists) = tiles(&f, Mat4::IDENTITY, 128, 32).unwrap();
    assert_eq!(&lists[..8], &[8, 1, 9, 0, 9, 0, 9, 0]);
}
