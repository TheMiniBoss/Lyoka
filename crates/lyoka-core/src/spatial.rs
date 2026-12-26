use crate::{Entity, Mat4, Quat, Scene, SceneError, Transform, Vec3};

fn inverse(matrix: Mat4) -> Result<Mat4, SceneError> {
    if !matrix.is_finite() || matrix.determinant() == 0. {
        return Err(SceneError::InvalidTransform);
    }
    let result = matrix.inverse();
    result
        .is_finite()
        .then_some(result)
        .ok_or(SceneError::InvalidTransform)
}

fn checked(v: Vec3) -> Result<Vec3, SceneError> {
    v.is_finite()
        .then_some(v)
        .ok_or(SceneError::InvalidTransform)
}

impl Scene {
    fn space(&self, entity: Option<Entity>) -> Result<Mat4, SceneError> {
        entity.map_or(Ok(Mat4::IDENTITY), |e| self.global_transform(e))
    }

    /// Convert between coordinate systems. None denotes world space.
    pub fn relative_transform(
        &self,
        from: Option<Entity>,
        to: Option<Entity>,
    ) -> Result<Mat4, SceneError> {
        let m = inverse(self.space(to)?)? * self.space(from)?;
        m.is_finite()
            .then_some(m)
            .ok_or(SceneError::InvalidTransform)
    }

    /// Convert a point, including translation.
    pub fn convert_position(
        &self,
        point: Vec3,
        from: Option<Entity>,
        to: Option<Entity>,
    ) -> Result<Vec3, SceneError> {
        checked(self.relative_transform(from, to)?.transform_point3(point))
    }

    /// Convert a displacement without applying translation.
    pub fn convert_direction(
        &self,
        vector: Vec3,
        from: Option<Entity>,
        to: Option<Entity>,
    ) -> Result<Vec3, SceneError> {
        checked(self.relative_transform(from, to)?.transform_vector3(vector))
    }

    /// Convert a surface normal with the inverse transpose and normalize it.
    pub fn convert_normal(
        &self,
        normal: Vec3,
        from: Option<Entity>,
        to: Option<Entity>,
    ) -> Result<Vec3, SceneError> {
        inverse(self.relative_transform(from, to)?)?
            .transpose()
            .transform_vector3(normal)
            .try_normalize()
            .ok_or(SceneError::InvalidTransform)
    }

    /// Place the entity relative to another entity or the world.
    pub fn set_position(
        &mut self,
        entity: Entity,
        point: Vec3,
        relative_to: Option<Entity>,
    ) -> Result<(), SceneError> {
        let mut pose = self.local_transform(entity)?;
        pose.translation = self.convert_position(point, relative_to, self.parent_of(entity))?;
        self.set_local_transform(entity, pose)
    }

    /// Aim local -Z at a world point using a world up vector.
    pub fn look_at(&mut self, entity: Entity, target: Vec3, up: Vec3) -> Result<(), SceneError> {
        let mut pose = self.local_transform(entity)?;
        let parent = self.parent_of(entity);
        let direction = self.convert_position(target, None, parent)? - pose.translation;
        let up = self.convert_direction(up, None, parent)?;
        let z = (-direction * pose.scale.z.signum())
            .try_normalize()
            .ok_or(SceneError::InvalidTransform)?;
        let x = up
            .cross(z)
            .try_normalize()
            .ok_or(SceneError::InvalidTransform)?;
        if pose.scale.z == 0. {
            return Err(SceneError::InvalidTransform);
        }
        pose.rotation = Quat::from_mat3(&glam::Mat3::from_cols(x, z.cross(x), z)).normalize();
        self.set_local_transform(entity, pose)
    }

    /// Move a subtree without changing its world pose. Reject singular or sheared local poses atomically.
    pub fn reparent_preserving_world(
        &mut self,
        entity: Entity,
        parent: Option<Entity>,
    ) -> Result<(), SceneError> {
        if self.parent(entity)? == parent {
            return Ok(());
        }
        let m = self.relative_transform(Some(entity), parent)?;
        if m.determinant() == 0. {
            return Err(SceneError::InvalidTransform);
        }
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        let pose = Transform {
            scale,
            rotation,
            translation,
        };
        if !pose.is_valid() || !pose.matrix().abs_diff_eq(m, 1e-4) {
            return Err(SceneError::InvalidTransform);
        }
        self.set_parent(entity, parent)?;
        self.set_local_transform(entity, pose)
    }

    /// Copy the entity as a root, optionally copying all descendants in attachment order.
    pub fn clone_entity(&mut self, source: Entity, recursive: bool) -> Result<Entity, SceneError> {
        self.check(source)?;
        let root = self.spawn_from(Some(source));
        let mut pending = vec![(source, root)];
        while let Some((original, copy)) = pending.pop() {
            self.world
                .entity_mut(original.id)
                .clone_with_opt_out(copy.id, |builder| {
                    builder.deny::<(bevy_ecs::hierarchy::ChildOf, bevy_ecs::hierarchy::Children)>();
                });
            if recursive {
                let children: Vec<_> = self.children(original)?.collect();
                for child in children {
                    let cloned = self.spawn_from(Some(child));
                    self.set_parent(cloned, Some(copy))?;
                    pending.push((child, cloned));
                }
            }
        }
        Ok(root)
    }

    /// Remove an entity together with its entire subtree.
    pub fn despawn_recursive(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        if self.journal.observed() {
            let mut pending = vec![entity];
            let mut i = 0;
            while i < pending.len() {
                let current = pending[i];
                pending.extend(self.children(current).expect("live subtree"));
                i += 1;
            }
            for e in pending.into_iter().rev() {
                self.journal.push(crate::SceneEvent::Removed(e));
            }
        }
        self.world.despawn(entity.id)
    }
}
