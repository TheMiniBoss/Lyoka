//! Scene storage independent of the renderer and the Veka plugin.

use bevy_ecs::{
    hierarchy::{ChildOf, Children},
    world::{World, WorldId},
};

mod components;
mod events;
pub use components::Systems;
pub use events::{EVENT_CAPACITY, EventBatch, SceneEvent, Subscription};
mod spatial;
mod transform;
pub use glam::{Mat4, Quat, Vec3};
pub use transform::Transform;

/// A rejected scene operation leaves the scene unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneError {
    /// The handle belongs to another scene or has expired.
    InvalidEntity,
    /// The proposed parent is the entity itself or one of its descendants.
    Cycle,
    /// A component is non-finite or the rotation is not a unit quaternion.
    InvalidTransform,
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidEntity => "entity is not alive in this scene",
            Self::Cycle => "parenting would create a cycle",
            Self::InvalidTransform => "expected finite values and a unit quaternion",
        })
    }
}

impl std::error::Error for SceneError {}

/// A runtime handle valid only in its original scene.
/// Do not use it as a persistent identifier in scene files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entity {
    scene: WorldId,
    id: bevy_ecs::entity::Entity,
}

/// An independent collection of entities.
#[derive(Default)]
pub struct Scene {
    world: World,
    journal: events::Journal,
}

impl Scene {
    /// Creates an empty scene without a window or GPU.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a root entity with an identity transform.
    pub fn spawn(&mut self) -> Entity {
        self.spawn_from(None)
    }

    fn spawn_from(&mut self, source: Option<Entity>) -> Entity {
        let entity = Entity {
            scene: self.world.id(),
            id: self.world.spawn(Transform::IDENTITY).id(),
        };
        self.journal.push(SceneEvent::Added(entity, source));
        entity
    }

    /// Returns whether this entity is alive in this scene.
    pub fn contains(&self, entity: Entity) -> bool {
        entity.scene == self.world.id() && self.world.get_entity(entity.id).is_ok()
    }

    fn check(&self, entity: Entity) -> Result<(), SceneError> {
        self.contains(entity)
            .then_some(())
            .ok_or(SceneError::InvalidEntity)
    }

    fn parent_of(&self, entity: Entity) -> Option<Entity> {
        self.world.get::<ChildOf>(entity.id).map(|link| Entity {
            scene: entity.scene,
            id: link.parent(),
        })
    }

    /// Returns the immediate parent, or None for a root.
    pub fn parent(&self, entity: Entity) -> Result<Option<Entity>, SceneError> {
        self.check(entity)?;
        Ok(self.parent_of(entity))
    }

    /// Iterates over direct children in attachment order.
    pub fn children(
        &self,
        entity: Entity,
    ) -> Result<impl Iterator<Item = Entity> + '_, SceneError> {
        self.check(entity)?;
        Ok(self
            .world
            .get::<Children>(entity.id)
            .into_iter()
            .flat_map(|children| children.iter().copied())
            .map(move |id| Entity {
                scene: entity.scene,
                id,
            }))
    }

    /// Keeps the local transform when attaching to a parent or detaching to a root.
    pub fn set_parent(&mut self, entity: Entity, parent: Option<Entity>) -> Result<(), SceneError> {
        self.check(entity)?;
        if let Some(parent) = parent {
            self.check(parent)?;
        }
        if self.parent_of(entity) == parent {
            return Ok(());
        }
        if let Some(parent) = parent {
            let mut cursor = Some(parent);
            while let Some(ancestor) = cursor {
                if ancestor == entity {
                    return Err(SceneError::Cycle);
                }
                cursor = self.parent_of(ancestor);
            }
            self.world.entity_mut(entity.id).insert(ChildOf(parent.id));
        } else {
            self.world.entity_mut(entity.id).remove::<ChildOf>();
        }
        self.journal.push(SceneEvent::ParentChanged(entity, parent));
        Ok(())
    }

    /// Reads the transform relative to the parent.
    pub fn local_transform(&self, entity: Entity) -> Result<Transform, SceneError> {
        self.check(entity)?;
        Ok(*self
            .world
            .get::<Transform>(entity.id)
            .expect("every entity has a transform"))
    }

    /// Replaces the local transform. Zero and negative scales are allowed.
    pub fn set_local_transform(
        &mut self,
        entity: Entity,
        transform: Transform,
    ) -> Result<(), SceneError> {
        self.check(entity)?;
        if !transform.is_valid() {
            return Err(SceneError::InvalidTransform);
        }
        if self.local_transform(entity)? != transform {
            self.world.entity_mut(entity.id).insert(transform);
            self.journal.push(SceneEvent::TransformChanged(entity));
        }
        Ok(())
    }

    /// Computes the current local-to-world matrix, preserving shear from scaled ancestors.
    pub fn global_transform(&self, entity: Entity) -> Result<Mat4, SceneError> {
        let mut matrix = self.local_transform(entity)?.matrix();
        let mut cursor = self.parent_of(entity);
        while let Some(parent) = cursor {
            matrix = self.local_transform(parent)?.matrix() * matrix;
            cursor = self.parent_of(parent);
        }
        Ok(matrix)
    }

    /// Removes only this entity. Direct children become roots with unchanged local transforms.
    /// Returns false for stale or foreign handles.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let Ok(children) = self.children(entity) else {
            return false;
        };
        // Detach first because Bevy would otherwise despawn the entire subtree.
        let children: Vec<_> = children.collect();
        for child in children {
            self.world.entity_mut(child.id).remove::<ChildOf>();
            self.journal.push(SceneEvent::ParentChanged(child, None));
        }
        self.journal.push(SceneEvent::Removed(entity));
        self.world.despawn(entity.id)
    }
}
