use bevy_ecs::component::Component;
use glam::{Mat4, Quat, Vec3};

/// Local pose in a right-handed coordinate system with +Y up and -Z forward.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Offset in meters relative to the parent.
    pub translation: Vec3,
    /// Unit quaternion. Rotation constructors take radians.
    pub rotation: Quat,
    /// Scale along the local axes before rotation.
    pub scale: Vec3,
}

impl Transform {
    /// No translation or rotation and unit scale.
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Returns the local-to-parent matrix for a valid transform.
    pub fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    pub(crate) fn is_valid(self) -> bool {
        self.translation.is_finite() && self.scale.is_finite() && self.rotation.is_normalized()
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}
