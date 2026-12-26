#![doc = include_str!("../../../README.md")]

pub use lyoka_assets as assets;
pub use lyoka_core::{
    EVENT_CAPACITY, Entity, EventBatch, Mat4, Quat, Scene, SceneError, SceneEvent, Subscription,
    Systems, Transform, Vec3,
};
pub use lyoka_render as render;
pub use lyoka_vk as vk;
mod particles;
mod physics;
/// Offscreen performance measurements.
pub mod profile;
/// Load and sample authored scenes.
pub mod runtime;
/// Static Veka scene analysis.
pub mod scene;
mod terra;
mod timeline;
pub use timeline::{AnimationEvent, AnimationTransition};
