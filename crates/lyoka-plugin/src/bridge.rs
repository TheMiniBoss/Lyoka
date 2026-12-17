//! Checked boundary for functions without a safe wrapper in Veka's Rust SDK.
#![allow(unsafe_code)]
use crate::preview::{HEIGHT, WIDTH};
use std::{mem::offset_of, ptr::null_mut};
use veka_plugin::{
    Element, veka,
    veka::{VekaApi, VekaState},
};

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

/// Opaque handle owned by this Veka view. Used only on its UI thread.
#[derive(Clone, Copy)]
pub struct Control(*mut VekaState);
impl Control {
    pub fn new(initial: i64) -> Result<Self, String> {
        let api = veka();
        if !api.has(offset_of!(VekaApi, state_set_int)) {
            return Err("Preview controls need Veka integer states".into());
        }
        // SAFETY: Called in a Veka view in stable order. ABI 1.2 ignores cx.
        let ptr = unsafe { (api.state_new_int)(null_mut(), initial) };
        if ptr.is_null() {
            return Err(Element::last_error());
        }
        Ok(Self(ptr))
    }
    pub fn get(self) -> i64 {
        // SAFETY: Same view and value type as the handle created above.
        unsafe { (veka().state_get_int)(null_mut(), self.0) }
    }
    pub fn set(self, value: i64) {
        // SAFETY: Called only by the owning view's UI actions.
        unsafe { (veka().state_set_int)(null_mut(), self.0, value) }
    }
    pub fn button(self, label: &str, value: i64) -> Element {
        Element::button(label, move || self.set(value))
    }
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
