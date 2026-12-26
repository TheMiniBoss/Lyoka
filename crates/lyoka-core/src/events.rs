//! Pull-based scene notifications. Readers never run user code during a mutation.
use super::{Entity, Scene, SceneError};
use bevy_ecs::world::WorldId;
use std::{
    any::TypeId,
    collections::VecDeque,
    sync::{Arc, Weak},
};

/// Maximum number of notifications retained per observed scene.
pub const EVENT_CAPACITY: usize = 4096;

/// Events are emitted in mutation order. Removed handles identify former entities.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneEvent {
    /// A new entity, optionally copied from another entity.
    Added(Entity, Option<Entity>),
    /// An entity has left the scene.
    Removed(Entity),
    /// The new parent, or None when detached.
    ParentChanged(Entity, Option<Entity>),
    /// Local transform changed.
    TransformChanged(Entity),
    /// Local enabled state changed.
    EnabledChanged(Entity, bool),
    /// The entity's name changed.
    Renamed(Entity),
    /// New custom component.
    ComponentAdded(Entity, TypeId),
    /// A custom component was replaced or borrowed for mutation.
    ComponentChanged(Entity, TypeId),
    /// Explicit removal of a custom component.
    ComponentRemoved(Entity, TypeId),
    /// Named application action sent to an active entity.
    Action(Entity, Arc<str>),
    /// Seconds advanced after a successful system update.
    Update(f32),
}

impl SceneEvent {
    /// Entity associated with this notification. Updates concern the whole scene.
    pub fn entity(&self) -> Option<Entity> {
        match *self {
            Self::Update(_) => None,
            Self::Added(e, _)
            | Self::Removed(e)
            | Self::ParentChanged(e, _)
            | Self::TransformChanged(e)
            | Self::EnabledChanged(e, _)
            | Self::Renamed(e)
            | Self::ComponentAdded(e, _)
            | Self::ComponentChanged(e, _)
            | Self::ComponentRemoved(e, _)
            | Self::Action(e, _) => Some(e),
        }
    }
}

#[derive(Default)]
pub(crate) struct Journal {
    listeners: Weak<()>,
    entries: VecDeque<SceneEvent>,
    end: u64,
}

impl Journal {
    pub(crate) fn observed(&self) -> bool {
        self.listeners.strong_count() > 0
    }
    pub(crate) fn push(&mut self, event: SceneEvent) {
        if !self.observed() {
            self.entries.clear();
            return;
        }
        if self.entries.len() == EVENT_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(event);
        self.end += 1;
    }
}

/// A cursor into one scene's bounded event history. Drop to unsubscribe.
pub struct Subscription {
    scene: WorldId,
    _listener: Arc<()>,
    next: u64,
    filter: Option<Entity>,
}

/// A snapshot of pending events. Consumers may now freely modify the scene.
#[derive(Debug)]
pub struct EventBatch {
    /// Number of overwritten journal entries before applying the entity filter.
    pub missed: u64,
    /// Matching events since the previous read.
    pub events: Vec<SceneEvent>,
}

impl Subscription {
    /// Advance this cursor independently. A foreign scene leaves the cursor unchanged.
    pub fn read(&mut self, scene: &Scene) -> Result<EventBatch, SceneError> {
        if self.scene != scene.world.id() {
            return Err(SceneError::InvalidEntity);
        }
        let journal = &scene.journal;
        let first = journal.end - journal.entries.len() as u64;
        let missed = first.saturating_sub(self.next);
        let events = journal
            .entries
            .iter()
            .skip(self.next.saturating_sub(first) as usize)
            .filter(|event| self.filter.is_none() || event.entity() == self.filter)
            .cloned()
            .collect();
        self.next = journal.end;
        Ok(EventBatch { missed, events })
    }
}

impl Scene {
    /// Observe future events for one exact handle, or the whole scene with None.
    pub fn subscribe(&mut self, filter: Option<Entity>) -> Result<Subscription, SceneError> {
        if let Some(e) = filter {
            self.check(e)?;
        }
        let listener = self.journal.listeners.upgrade().unwrap_or_else(|| {
            let token = Arc::new(());
            self.journal.listeners = Arc::downgrade(&token);
            self.journal.entries.clear();
            token
        });
        Ok(Subscription {
            scene: self.world.id(),
            _listener: listener,
            next: self.journal.end,
            filter,
        })
    }

    /// Queue a named event for an active target. Disabled targets ignore actions.
    pub fn send_action(
        &mut self,
        target: Entity,
        action: impl Into<Arc<str>>,
    ) -> Result<bool, SceneError> {
        if !self.is_active(target)? {
            return Ok(false);
        }
        if self.journal.observed() {
            self.journal.push(SceneEvent::Action(target, action.into()));
        }
        Ok(true)
    }
}
