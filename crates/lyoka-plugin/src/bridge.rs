//! Checked boundary for functions without a safe wrapper in Veka's Rust SDK.
#![allow(unsafe_code)]
use crate::preview::{HEIGHT, WIDTH};
use std::mem::offset_of;
use veka_plugin::{Element, veka, veka::VekaApi};

pub fn image(bytes: &[u8]) -> Result<Element, String> {
    let api = veka();
    if !api.has(offset_of!(VekaApi, image_rgba)) || bytes.len() != (WIDTH * HEIGHT * 4) as usize {
        return Err("RGBA preview unavailable".into());
    }
    // SAFETY: Veka copies exactly the checked RGBA8 slice before returning.
    // The returned element transfers ownership to this wrapper.
    unsafe { Element::from_raw((api.image_rgba)(WIDTH, HEIGHT, bytes.as_ptr())) }
        .ok_or_else(Element::last_error)
}

/// Veka preserves this integer across evaluations of the same view.
#[cfg(any(windows, target_os = "macos"))]
pub fn view_id(initial: i64) -> Result<i64, String> {
    let api = veka();
    if !api.has(offset_of!(VekaApi, state_get_int)) {
        return Err("Native views need Veka integer states".into());
    }
    // SAFETY: Called in a Veka view in stable order. ABI 1.2 ignores cx.
    let ptr = unsafe { (api.state_new_int)(std::ptr::null_mut(), initial) };
    if ptr.is_null() {
        return Err(Element::last_error());
    }
    // SAFETY: Read the integer in its owning view on the same thread.
    Ok(unsafe { (api.state_get_int)(std::ptr::null_mut(), ptr) })
}

/// Reserve the same display area while the worker is preparing an image.
pub fn placeholder(text: &str) -> Result<Element, String> {
    let api = veka();
    if !api.has(offset_of!(VekaApi, frame)) {
        return Ok(Element::text(text));
    }
    // SAFETY: The modifier consumes this owned text and returns a new element.
    Element::text(text).map(|p| unsafe { (api.frame)(p, WIDTH as f32, HEIGHT as f32) })
}

/// Register only explicitly requested gestures. The cookie is a numeric key, never a pointer to Rust data.
#[cfg(any(windows, target_os = "macos"))]
pub fn gestures(mut scene: Element, id: i64, click: bool, motion: bool) -> Result<Element, String> {
    use std::ffi::c_void;
    use veka_plugin::veka::{VekaContext, VekaGesturePriority};
    unsafe extern "C" fn tap(_: *mut VekaContext, x: f32, y: f32, _: u32, user: *mut c_void) {
        let _ = std::panic::catch_unwind(|| {
            crate::viewport::pointer(user.addr() as i64, false, Some((x, y)))
        });
    }
    unsafe extern "C" fn hover(
        _: *mut VekaContext,
        active: bool,
        x: f32,
        y: f32,
        user: *mut c_void,
    ) {
        let _ = std::panic::catch_unwind(|| {
            crate::viewport::pointer(user.addr() as i64, true, active.then_some((x, y)))
        });
    }
    let api = veka();
    let user = std::ptr::without_provenance_mut(id as usize);
    if click {
        if !api.has(offset_of!(VekaApi, spatial_tap_gesture)) {
            return Err("Veka cannot attach click gestures".into());
        }
        // SAFETY: map supplies an owned element, and the callback only looks up the numeric ID.
        scene = scene.map(|p| unsafe {
            (api.spatial_tap_gesture)(p, 1, Some(tap), VekaGesturePriority::Simultaneous, user)
        })?;
    }
    if motion {
        if !api.has(offset_of!(VekaApi, on_continuous_hover)) {
            return Err("Veka cannot attach hover gestures".into());
        }
        // SAFETY: same ownership as tap. A stale ID has no live view and is ignored.
        scene = scene.map(|p| unsafe { (api.on_continuous_hover)(p, Some(hover), user) })?;
    }
    Ok(scene)
}
