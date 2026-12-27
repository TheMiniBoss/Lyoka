# Lyoka capability map

This map tracks Veka equivalents of the [RealityKit topic groups](https://developer.apple.com/documentation/realitykit).
The Rust API, Veka declarations and MCP are distinct interfaces. Entries describe
source branches. Check the version bundled in Veka before relying on them.
The map groups features by use case and does not claim complete API coverage.

## Generating geometry

[Round.vk](../examples/Round.vk) uses shared Y-axis meshes. For the equivalent
of RealityKit’s [cylinder](https://developer.apple.com/documentation/realitykit/meshresource/generatecylinder%28height%3Aradius%3A%29)
and [cone](https://developer.apple.com/documentation/realitykit/meshresource/generatecone%28height%3Aradius%3A%29)
with radius r and height h, use scale [2r, h, 2r]. The renderer and ray queries
use 96 sides. Rapier uses analytic colliders. Capsule3D has a fixed 2:1 ratio
of total height to diameter for physics. Nonuniform visual scaling also
stretches its end caps. All three support color and Material children.

For a [box with rounded corners](https://developer.apple.com/documentation/realitykit/meshresource/generatebox%28size%3Acornerradius%3A%29),
use [Cube with cornerRadius](../examples/Rounded.vk). The radius is local
to the unit cube. Nonuniform scaling produces elliptical corners.

## Coverage

| Area | Available in Lyoka or in review | Remaining work |
| --- | --- | --- |
| Scene management | Entity hierarchy, transforms, cloning, names, active state, typed components and ordered systems in Rust (#8), local subscriptions and named actions | Scene persistence, network delivery |
| Presentation | Native Scene viewport, editor hierarchy and inspector | View attachments, overlays, multiple viewports, 3D UI |
| Input | CPU triangle ray queries, UVs and bounds (#8), [inherited input targets](https://developer.apple.com/documentation/realitykit/inputtargetcomponent), MCP picking, Rust hover, press capture and activation, [Veka click and hover bindings](../examples/Selection.vk), hover and selection colors, constrained [translation](https://developer.apple.com/documentation/realitykit/hastransform) with grid snapping and axis locks in Rust and MCP | Veka drag bindings, animated hover effects |
| Animation | glTF transform clips, absolute-time group animation, playback and seeking (#8), transform events (#9), [clip controllers](https://developer.apple.com/documentation/realitykit/animationplaybackcontroller), completion and loop events, [trimmed playback ranges](https://developer.apple.com/documentation/realitykit/animationdefinition/trimend), model tracks, crossfades, keyed overlays, [additive layers](https://developer.apple.com/documentation/realitykit/animationgroup/additive) with rest or sampled references and subtree masks, [named clip markers](../examples/Markers.vk) with directional counts in Rust and MCP | Script bindings for marker actions, cross-model retargeting |
| Models | glTF and GLB triangle lists, strips and fans, sparse accessors, CPU skinning and morph targets | Editable geometry, subdivision, additional UV sets, USD interchange |
| [Blend shapes](https://developer.apple.com/documentation/realitykit/blendshapeweightscomponent) | Dense and sparse indexed position and normal deltas, per-instance weights, step, linear and cubic tracks before skinning, [named per-node controls](https://developer.apple.com/documentation/realitykit/blendshapeweightsset) and inspector editing | Tangent deltas |
| Materials | [Opacity threshold](https://developer.apple.com/documentation/realitykit/physicallybasedmaterial/opacitythreshold), glTF MASK and BLEND, [transparent layers](https://developer.apple.com/documentation/realitykit/physicallybasedmaterial/blending-swift.enum), PBR, unlit, HDR emission, texture-based ambient occlusion, normal strength, metallic and roughness | Order-independent transparency, refraction, custom shaders, video and image surfaces |
| Mesh generation | Cube, sphere, plane, cylinder, cone, capsule, rounded boxes | Extruded text |
| Lighting | Directional, point, spot, area and environment sources, shadow cascades | Baked lighting, probes, local shadows, exposure adaptation |
| Cameras | Perspective, orthographic, clipping controls, screen projection and camera rays (#8) | Depth of field |
| Effects | Terrain, instancing, particles, tone mapping, bloom, fog, vignette, MSAA. Particle cones and bursts in #7 | Particle trails, sprite rendering, collision response, extensible postprocessing |
| Physics | Rapier bodies, terrain, restitution, friction. Collision groups, triggers and contact events. Gravity, damping and spin in #6. Fixed, ball, hinge, slider, rope and spring joints with local anchors | Per-axis pin frames, force fields, cloth, continuous kinematic targets |
| Characters and navigation | Imported skeletal clips | Character controllers, inverse kinematics, navigation mesh generation and path following |
| Audio and media | No scene audio playback | Spatial sources, listeners, mixing, attenuation, reverb, streaming and video textures |
| Synchronization | Local scene sampling | Network ownership, synchronization of state and events, conflict handling |
| Performance | Culling, GPU caches, instancing, profiling | Query acceleration, GPU-driven updates, LOD, resource budgets |

The scope is desktop 3D on Windows and macOS. AR, VR, headset rendering,
tracked anchors and real-world capture are excluded. Test native input and
graphics on each supported host. A Linux headless check only covers the staged
host path.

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
