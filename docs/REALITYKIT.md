# Lyoka capability map

This map tracks Veka equivalents of the [RealityKit topic groups](https://developer.apple.com/documentation/realitykit).
The Rust API, Veka declarations and MCP are distinct interfaces. Entries describe
source branches. Check the version bundled in Veka before relying on them.
The map groups features by use case and does not claim complete API coverage.

| Area | Available in Lyoka or in review | Remaining work |
| --- | --- | --- |
| Scene management | Entity hierarchy, transforms, cloning, names, active state, typed components and ordered systems in Rust (#8), local subscriptions and named actions | Scene persistence, network delivery |
| Presentation | Native Scene viewport, editor hierarchy and inspector | View attachments, overlays, multiple viewports, 3D UI |
| Input | CPU triangle ray queries, UVs and bounds (#8) | Input targets, hover, selection, gestures, drag constraints, event routing |
| Animation | glTF transform clips, absolute-time group animation, playback and seeking (#8), transform events (#9) | Timelines with multiple tracks, blending, playback controllers and imported clip events |
| Models | glTF and GLB, opaque meshes, primitives, CPU skinning | Additional primitives, editable geometry, morphs, subdivision, USD interchange |
| Materials | PBR and textures, normal mapping, metallic and roughness | Unlit materials, transparency, occlusion, custom shaders, video and image surfaces |
| Lighting | Directional, point, spot, area and environment sources, shadow cascades | Baked lighting, probes, local shadows, exposure adaptation |
| Cameras | Perspective, orthographic, clipping controls, screen projection and camera rays (#8) | Depth of field and stereo |
| Effects | Terrain, instancing, particles, tone mapping, bloom, fog, vignette, MSAA. Particle cones and bursts in #7 | Particle trails, sprite rendering, collision response, extensible postprocessing |
| Physics | Rapier bodies, terrain, restitution, friction. Gravity, damping and spin in #6 | Collision groups, triggers, contact events, joints, force fields, cloth, continuous kinematic targets |
| Characters and navigation | Imported skeletal clips | Character controllers, inverse kinematics, navigation mesh generation and path following |
| Audio and media | No scene audio playback | Spatial sources, listeners, mixing, attenuation, reverb, streaming and video textures |
| Synchronization | Local scene sampling | Network ownership, synchronization of state and events, conflict handling |
| Anchoring and capture | Local parent spaces | Device and world anchors, plane and image tracking, occlusion from depth, object capture |
| Performance | Culling, GPU caches, instancing, profiling | Query acceleration, GPU-driven updates, LOD, resource budgets |

For device tracking, capture and immersive presentation, verify the host API,
device permissions and hardware on each platform. A desktop transform alone
does not establish a tracked anchor. Test native input and graphics on each
supported host. A Linux headless check only covers the staged host path.

## Custom behavior in Rust

Components are cloneable Rust values. Each entity stores one value per type.
Queries return a snapshot of active handles. Use scene accessors to detect
stale handles if a system removes entities. Systems run in insertion order
when the application calls update. The Veka playback loop samples authored
animations separately.

```rust
use lyoka::{Scene, Systems, Vec3};

#[derive(Clone)]
struct Velocity(Vec3);

let mut scene = Scene::new();
let ball = scene.spawn();
scene.set_name(ball, "Ball").unwrap();
scene.insert_component(ball, Velocity(Vec3::X)).unwrap();
let mut systems = Systems::default();
systems.add(|scene, dt| {
    for entity in scene.query::<Velocity>() {
        let v = scene.component::<Velocity>(entity).unwrap().unwrap().0;
        let mut pose = scene.local_transform(entity).unwrap();
        pose.translation += v * dt;
        scene.set_local_transform(entity, pose).unwrap();
    }
});
systems.update(&mut scene, 0.5).unwrap();
assert_eq!(scene.local_transform(ball).unwrap().translation.x, 0.5);
```

## Scene subscriptions in Rust

Call `scene.subscribe(None)` before changing the scene, or pass `Some(entity)`
to follow only that handle. Changes to an ancestor do not synthesize local
events for descendants. Each subscription has its own cursor. Dropping the
subscription releases it. Reads return owned batches, so handlers may mutate
the scene without re-entering the current delivery.

```rust
use lyoka::{Scene, SceneEvent};

let mut scene = Scene::new();
let button = scene.spawn();
let mut clicks = scene.subscribe(Some(button)).unwrap();
scene.send_action(button, "activate").unwrap();
let batch = clicks.read(&scene).unwrap();
assert_eq!(batch.missed, 0);
for event in batch.events {
    if let SceneEvent::Action(target, action) = event
        && action.as_ref() == "activate"
    {
        scene.set_enabled(target, false).unwrap();
    }
}
```

The journal retains the last 4096 events per observed scene. If `missed` is
positive, refresh state before relying on deltas. It counts overwritten
entries across the whole scene. A mutable component borrow counts as a
change even when the caller leaves the value untouched. A clone emits
`Added` with its source. Its copied components do not emit separate insert
events. Recursive removal reports descendants before their parents.
`Systems::update` emits one final update after all callbacks have run.

## Animation transitions

Use `animation_events(since, time)` on the sampled scene or pass `since`
to MCP `simulate_scene`. Times are absolute seconds from 0 to 60. Omitting
the lower bound includes starts at zero. Pass the previous sample time to
exclude already delivered boundaries. A backward seek returns no transitions.
Resume from the new cursor. Omit the lower bound again when restarting.

For example, sampling `Orbit.vk` from 0 to 6 seconds yields one `looped`
entry for Lift with count 2 at time 6. Each cycle includes both legs of its
reversible motion. Each entity contributes at most one loop batch reporting
the last boundary, even when a client skips many cycles. Finite pose changes
send `completed` once. Spin continues until playback stops. These events
describe group transforms, not imported skeletal clips or particle bursts.
