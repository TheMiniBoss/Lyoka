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

/// A long scene should scroll inside the sidebar, independently of the canvas.
pub fn panel(rows: Vec<Element>) -> Result<Element, String> {
    let api = veka();
    let content = Element::vstack(6., rows);
    if !api.has(offset_of!(VekaApi, scroll_view)) {
        return Ok(content);
    }
    // SAFETY: scroll_view consumes the owned stack and returns an owned view.
    content.map(|p| unsafe { (api.scroll_view)(veka_plugin::veka::VEKA_SCROLL_VERTICAL, p) })
}
