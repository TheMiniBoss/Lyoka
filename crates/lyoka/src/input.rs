//! Input targets inherit down the scene hierarchy. Untargeted geometry lets input through.
use crate::{
    render::{
        Frame,
        query::{Geometry, Hit},
    },
    scene::Scene,
    timeline,
};
use lyoka_vk::{Value, name};

/// A target and the particular child intersected by the ray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route<'a> {
    /// Name of the InputTarget declaration.
    pub target: &'a str,
    /// Node carrying that input target.
    pub owner: &'a str,
    /// Actual geometry owner.
    pub surface: &'a str,
}

/// Input routing for a single scene sample. Reuse for any number of pointer queries.
pub struct InputMap<'a> {
    frame: &'a Frame,
    objects: Vec<Option<Route<'a>>>,
    meshes: Vec<Option<Route<'a>>>,
}
impl<'a> InputMap<'a> {
    /// Build from the matching pair returned by Playback::sample.
    pub fn new(frame: &'a Frame, scene: &'a Scene) -> Result<Self, String> {
        let (order, parents) = timeline::hierarchy(scene)?;
        let mut routes = vec![None; scene.nodes.len()];
        let mut explicit = vec![false; scene.nodes.len()];
        for (i, node) in scene.nodes.iter().enumerate() {
            let d = &node.declaration;
            if d.name != "lyoka.InputTarget" {
                continue;
            }
            let parent = parents[i].ok_or("InputTarget needs a parent")?;
            explicit[parent] = true;
            if !matches!(d.arg("acceptsInput"), Some(Value::Bool(false))) {
                let owner = name(&scene.nodes[parent].declaration)?;
                routes[parent] = Some(Route {
                    target: name(d)?,
                    owner,
                    surface: owner,
                });
            }
        }
        let mut map = Self {
            frame,
            objects: vec![None; frame.objects.len()],
            meshes: vec![None; frame.meshes.len()],
        };
        for i in order {
            let node = &scene.nodes[i];
            if !explicit[i]
                && let Some(parent) = parents[i]
            {
                routes[i] = routes[parent];
            }
            let Some(mut route) = routes[i] else { continue };
            route.surface = name(&node.declaration)?;
            map.objects
                .get_mut(node.objects.clone())
                .ok_or("unmatched object range")?
                .fill(Some(route));
            map.meshes
                .get_mut(node.meshes.clone())
                .ok_or("unmatched mesh range")?
                .fill(Some(route));
            if let Some(idx) = node.terrain {
                *map.meshes.get_mut(idx).ok_or("unmatched terrain")? = Some(route);
            }
        }
        Ok(map)
    }
    /// Resolve a hit from this frame, including a world ray cast.
    pub fn route(&self, geometry: Geometry) -> Option<Route<'a>> {
        match geometry {
            Geometry::Object(i) => self.objects.get(i),
            Geometry::Mesh(i) => self.meshes.get(i),
        }
        .copied()
        .flatten()
    }
    /// Pick the closest eligible surface in normalized viewport coordinates.
    pub fn pick(&self, x: f32, y: f32, aspect: f32) -> Result<Option<(Route<'a>, Hit)>, String> {
        let hit = self
            .frame
            .pick_where(x, y, aspect, |g| self.route(g).is_some())?;
        Ok(hit.and_then(|h| self.route(h.geometry).map(|r| (r, h))))
    }
}

/// State for one pointer. Store separately from the transient frame and input map.
#[derive(Default)]
pub struct Pointer {
    hovered: Option<String>,
    pressed: Option<String>,
}

/// Host input, using a fresh pick for each move, press or release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Update hover.
    Move,
    /// Capture the current target until release or cancellation.
    Press,
    /// Send release to the captured target.
    Release,
    /// Clear hover and capture, for instance on focus loss.
    Cancel,
}

/// Changes reported in order, keyed by InputTarget name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerEvent {
    /// Entered a target.
    Enter(String),
    /// Left a target.
    Exit(String),
    /// The pointer was pressed.
    Press(String),
    /// The pointer was released after a press on this target.
    Release(String),
    /// Press and release hit the same target.
    Activate(String),
    /// The host cancelled the press.
    Cancel(String),
}

impl Pointer {
    /// The target under the pointer.
    pub fn hovered(&self) -> Option<&str> {
        self.hovered.as_deref()
    }
    /// The target where the press began, even if the pointer has moved away.
    pub fn captured(&self) -> Option<&str> {
        self.pressed.as_deref()
    }
    /// Supply the current route or None over empty space. Cancel ignores the route.
    pub fn update(&mut self, phase: Phase, route: Option<Route<'_>>) -> Vec<PointerEvent> {
        use PointerEvent as E;
        let target = route.filter(|_| phase != Phase::Cancel).map(|r| r.target);
        let mut events = Vec::new();
        if self.hovered() != target {
            if let Some(old) = self.hovered.take() {
                events.push(E::Exit(old));
            }
            self.hovered = target.map(str::to_owned);
            if let Some(new) = target {
                events.push(E::Enter(new.into()));
            }
        }
        match phase {
            Phase::Press if self.pressed.is_none() => {
                self.pressed = self.hovered.clone();
                if let Some(new) = target {
                    events.push(E::Press(new.into()));
                }
            }
            Phase::Release => {
                if let Some(old) = self.pressed.take() {
                    events.push(E::Release(old.clone()));
                    if Some(old.as_str()) == target {
                        events.push(E::Activate(old));
                    }
                }
            }
            Phase::Cancel => {
                if let Some(old) = self.pressed.take() {
                    events.push(E::Cancel(old));
                }
            }
            _ => {}
        }
        events
    }
}

/// Optional visual response to pointer state. Empty names mean no target.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Feedback {
    /// Last target selected by the host.
    pub selection: String,
    /// Target currently under the pointer.
    pub hovered: String,
}

impl Feedback {
    /// Apply to a freshly sampled frame. A selected color takes precedence
    /// over hover, leaving textures, opacity and lighting parameters intact.
    pub fn apply(&self, frame: &mut Frame, scene: &Scene) -> Result<(), String> {
        if self.selection.is_empty() && self.hovered.is_empty() {
            return Ok(());
        }
        let mut colors = std::collections::HashMap::new();
        for node in &scene.nodes {
            let d = &node.declaration;
            if d.name != "lyoka.InputTarget" {
                continue;
            }
            let key = name(d)?;
            let selected = (key == self.selection)
                .then(|| d.arg("selectedColor"))
                .flatten();
            let hover = (key == self.hovered).then(|| d.arg("hoverColor")).flatten();
            if let Some(hex) = selected.or(hover).and_then(Value::as_str) {
                colors.insert(key, crate::runtime::linear(hex));
            }
        }
        if colors.is_empty() {
            return Ok(());
        }
        let map = InputMap::new(frame, scene)?;
        let changes = |routes: &[Option<Route<'_>>]| {
            routes
                .iter()
                .enumerate()
                .filter_map(|(i, route)| {
                    colors.get(route.as_ref()?.target).map(|color| (i, *color))
                })
                .collect::<Vec<_>>()
        };
        let objects = changes(&map.objects);
        let meshes = changes(&map.meshes);
        for (i, color) in objects {
            frame.objects[i].color = color;
            if let Some(material) = frame.materials.get_mut(&i) {
                material.color = color;
            }
        }
        for (i, color) in meshes {
            frame.meshes[i].material.color = color;
        }
        Ok(())
    }
}

use crate::Vec3;

/// Motion limits in world meters, relative to the pose at press time.
#[derive(Clone, Copy, Debug, Default)]
pub struct DragLimits {
    /// Positive grid spacing. Snapping precedes clamping.
    pub grid: Option<f32>,
    /// Inclusive ranges containing zero. Use zero at both ends to lock an axis.
    pub bounds: Option<(Vec3, Vec3)>,
}

/// One captured target. The projection at press time stays fixed across samples.
#[derive(Debug)]
pub struct Drag {
    /// InputTarget that received the initial press.
    pub target: String,
    /// Node to translate, which may be an ancestor of the hit surface.
    pub owner: String,
    start: [f32; 2],
    right: Vec3,
    down: Vec3,
    limits: DragLimits,
}
impl InputMap<'_> {
    /// Capture the first eligible hit and a camera-facing plane through it.
    pub fn begin_drag(
        &self,
        x: f32,
        y: f32,
        aspect: f32,
        limits: DragLimits,
    ) -> Result<Option<Drag>, String> {
        if limits.grid.is_some_and(|g| !g.is_finite() || g <= 0.) {
            return Err("grid must be positive and finite".into());
        }
        if let Some((lo, hi)) = limits.bounds
            && (!lo.is_finite()
                || !hi.is_finite()
                || lo.max_element() > 0.
                || hi.min_element() < 0.)
        {
            return Err("drag bounds must be finite and include zero".into());
        }
        let Some((route, hit)) = self.pick(x, y, aspect)? else {
            return Ok(None);
        };
        let depth = self
            .frame
            .project(hit.position, aspect)
            .ok_or("invalid drag depth")?
            .z;
        let point = |u, v| {
            self.frame
                .unproject(Vec3::new(u, v, depth), aspect)
                .ok_or("invalid drag plane")
        };
        let center = point(0.5, 0.5)?;
        Ok(Some(Drag {
            target: route.target.into(),
            owner: route.owner.into(),
            start: [x, y],
            right: (point(1., 0.5)? - center) * 2.,
            down: (point(0.5, 1.)? - center) * 2.,
            limits,
        }))
    }
}
impl Drag {
    /// Total world translation since press, including moves outside the viewport.
    /// Apply to the original pose, never accumulate successive results.
    pub fn translation(&self, x: f32, y: f32) -> Result<Vec3, String> {
        let mut delta = self.right * (x - self.start[0]) + self.down * (y - self.start[1]);
        if let Some(grid) = self.limits.grid {
            delta = (delta / grid).round() * grid;
        }
        if !delta.is_finite() {
            return Err("invalid drag displacement".into());
        }
        if let Some((lo, hi)) = self.limits.bounds {
            delta = delta.clamp(lo, hi);
        }
        Ok(delta)
    }
}
