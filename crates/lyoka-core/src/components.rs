use crate::SceneEvent;
use crate::{Entity, Scene, SceneError, Transform};
use bevy_ecs::component::Component;
use std::any::TypeId;

// Wrap application data to isolate it from the engine's transform and hierarchy.
#[derive(Component, Clone)]
struct Custom<T: Clone + Send + Sync + 'static>(T);
#[derive(Component, Clone)]
struct Label(String);
#[derive(Component, Clone)]
struct Inactive;

impl Scene {
    /// Insert or replace application data. Each entity has at most one value per type.
    pub fn insert_component<T: Clone + Send + Sync + 'static>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<(), SceneError> {
        self.check(entity)?;
        let existed = self.world.get::<Custom<T>>(entity.id).is_some();
        self.world.entity_mut(entity.id).insert(Custom(value));
        self.journal.push(if existed {
            SceneEvent::ComponentChanged(entity, TypeId::of::<T>())
        } else {
            SceneEvent::ComponentAdded(entity, TypeId::of::<T>())
        });
        Ok(())
    }

    /// Borrow an application component without exposing the underlying ECS.
    pub fn component<T: Clone + Send + Sync + 'static>(
        &self,
        entity: Entity,
    ) -> Result<Option<&T>, SceneError> {
        self.check(entity)?;
        Ok(self.world.get::<Custom<T>>(entity.id).map(|v| &v.0))
    }

    /// Mutably borrow an application component.
    pub fn component_mut<T: Clone + Send + Sync + 'static>(
        &mut self,
        entity: Entity,
    ) -> Result<Option<&mut T>, SceneError> {
        self.check(entity)?;
        let Some(value) = self.world.get_mut::<Custom<T>>(entity.id) else {
            return Ok(None);
        };
        self.journal
            .push(SceneEvent::ComponentChanged(entity, TypeId::of::<T>()));
        Ok(Some(&mut value.into_inner().0))
    }

    /// Take an application component, returning None if it was absent.
    pub fn remove_component<T: Clone + Send + Sync + 'static>(
        &mut self,
        entity: Entity,
    ) -> Result<Option<T>, SceneError> {
        self.check(entity)?;
        let removed = self.world.entity_mut(entity.id).take::<Custom<T>>();
        if removed.is_some() {
            self.journal
                .push(SceneEvent::ComponentRemoved(entity, TypeId::of::<T>()));
        }
        Ok(removed.map(|v| v.0))
    }

    /// Snapshot matching active handles so systems can mutate the scene while iterating.
    pub fn query<T: Clone + Send + Sync + 'static>(&self) -> Vec<Entity> {
        self.world
            .iter_entities()
            .filter(|e| e.contains::<Custom<T>>())
            .map(|e| Entity {
                scene: self.world.id(),
                id: e.id(),
            })
            .filter(|&e| self.is_active(e) == Ok(true))
            .collect()
    }

    /// Assign a label. Labels do not replace handles and may be shared by clones.
    pub fn set_name(&mut self, entity: Entity, name: impl Into<String>) -> Result<(), SceneError> {
        self.check(entity)?;
        let name = name.into();
        if self.name(entity)? != Some(name.as_str()) {
            self.world.entity_mut(entity.id).insert(Label(name));
            self.journal.push(SceneEvent::Renamed(entity));
        }
        Ok(())
    }

    /// Read an optional label.
    pub fn name(&self, entity: Entity) -> Result<Option<&str>, SceneError> {
        self.check(entity)?;
        Ok(self
            .world
            .get::<Label>(entity.id)
            .map(|label| label.0.as_str()))
    }

    /// Find a named entity, including disabled ones. Order is unspecified for duplicate labels.
    pub fn find(&self, name: &str) -> Option<Entity> {
        self.world
            .iter_entities()
            .find(|e| e.get::<Label>().is_some_and(|label| label.0 == name))
            .map(|e| Entity {
                scene: self.world.id(),
                id: e.id(),
            })
    }

    /// Enable or disable a subtree without changing the local flags of its descendants.
    pub fn set_enabled(&mut self, entity: Entity, enabled: bool) -> Result<(), SceneError> {
        self.check(entity)?;
        if enabled == self.is_enabled(entity)? {
            return Ok(());
        }
        self.journal
            .push(SceneEvent::EnabledChanged(entity, enabled));
        let mut entry = self.world.entity_mut(entity.id);
        if enabled {
            entry.remove::<Inactive>();
        } else {
            entry.insert(Inactive);
        }
        Ok(())
    }

    /// Read the local enabled flag.
    pub fn is_enabled(&self, entity: Entity) -> Result<bool, SceneError> {
        self.check(entity)?;
        Ok(self.world.get::<Inactive>(entity.id).is_none())
    }

    /// True only when this entity and every ancestor are enabled.
    pub fn is_active(&self, entity: Entity) -> Result<bool, SceneError> {
        let mut next = Some(entity);
        while let Some(e) = next {
            if !self.is_enabled(e)? {
                return Ok(false);
            }
            next = self.parent_of(e);
        }
        Ok(true)
    }

    /// Iterate over roots, including disabled entities.
    pub fn roots(&self) -> impl Iterator<Item = Entity> + '_ {
        self.world
            .iter_entities()
            .filter(|e| e.contains::<Transform>() && !e.contains::<bevy_ecs::hierarchy::ChildOf>())
            .map(|e| Entity {
                scene: self.world.id(),
                id: e.id(),
            })
    }
}

type Update = Box<dyn FnMut(&mut Scene, f32) + Send + Sync>;

/// Ordered application systems driven by an explicit frame clock.
#[derive(Default)]
pub struct Systems {
    updates: Vec<Update>,
}

impl Systems {
    /// Append a stateful callback. Updates run in insertion order.
    pub fn add(&mut self, update: impl FnMut(&mut Scene, f32) + Send + Sync + 'static) {
        self.updates.push(Box::new(update));
    }
    /// Run one frame in seconds. Invalid time steps leave the scene untouched.
    pub fn update(&mut self, scene: &mut Scene, seconds: f32) -> Result<(), &'static str> {
        if !seconds.is_finite() || seconds < 0. {
            return Err("expected a nonnegative finite time step");
        }
        for update in &mut self.updates {
            update(scene, seconds);
        }
        scene.journal.push(SceneEvent::Update(seconds));
        Ok(())
    }
}
