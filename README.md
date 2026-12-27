# Lyoka

Lyoka is a Rust 3D engine for Windows and macOS, designed for distribution as a
[Veka](https://github.com/TheMiniBoss/Veka) runtime plugin (`.vkplugin`). It is
an official plugin, `veka/lyoka`: Veka ships the releases of this repository.

## Current API

The runtime plugin, CLI and standalone MCP server share one renderer.
Open [Showroom](examples/Showroom/Showroom.veka) with Lyoka 0.2.3 active
to inspect a scene in Veka Editor. See the [roadmap](ROADMAP.md) for limits.

![Valley rendered by Lyoka](examples/Valley.png)

## Distribution

See the [installation guide](docs/INSTALL.md) for Veka activation, CLI
locations and MCP configuration. The CLI and MCP share one executable.

To build and test a native package locally, run the following command at
the repository root with PowerShell 7.3 or later and stable Rust. On macOS
install Xcode command line tools and run
`rustup target add aarch64-apple-darwin x86_64-apple-darwin` first.

```powershell
pwsh -File scripts/package.ps1
```

The script compiles optimized binaries, writes a native archive and a
SHA-256 sidecar under `target/dist`, then installs the archive in a fresh
test library under `target/veka-test`. It checks Veka's package hash,
loads the installed plugin and runs the bundled CLI and MCP server.
To repeat the test on a downloaded package, keep the checksum beside it
and pass `-Mode Verify -Archive <path>` to the script.

The **Package Lyoka** workflow runs manually or on version tags. It builds
Windows x64 and macOS universal binaries, combines them into one archive,
then tests that same archive on both operating systems. After both checks
pass, download the **Lyoka-windows-macos** artifact and extract the outer
ZIP. The workflow does not publish a GitHub Release.

## First render

Run from the repository root on Windows or macOS with a DirectX 12 or
Metal device. The output path is replaced if it already exists.

```sh
cargo run --locked -p lyoka-cli -- render examples/Primitives.vk target/preview.png 1920 1080
```

[Primitives.vk](examples/Primitives.vk) demonstrates a parent transform,
a perspective camera and a directional light. Supply exactly one scene and
one camera. The default resolution is 1280 × 720. Each dimension is limited
to 4096 and the pixel count to 8,388,608. The vertical field of view defaults
to 60 degrees. The clipping range is 0.05 to 1000 meters.

[Gallery](examples/Gallery.vk) compares a static glTF asset with its skinned
GLB counterpart. [Valley](examples/Valley.vk) combines a procedural landscape,
vegetation, physics and particles. Sample one frame at a time from 0 to 60
seconds. Rapier replays from the initial pose in 1/120 s steps.

```sh
cargo run --release --locked -p lyoka-cli -- render examples/Gallery.vk target/gallery.png 1280 720 --time 0.6
cargo run --release --locked -p lyoka-cli -- render examples/Valley.vk target/valley.png 1280 720 --time 1
cargo run --release --locked -p lyoka-cli -- profile examples/Valley.vk 12
```

![Gallery at 0.6 seconds](examples/Gallery.png)

Use one directional light or the default studio light. Local -Z points
along light rays. Only the directional light casts shadows. Local lights
use tiled assignment with a limit of 256 samples including nine per area light.
Use nonzero scales for drawable objects and cameras.

Rust callers can reuse `lyoka::assets::Assets` across `lyoka::runtime::load`
calls. Pass the resulting frame to `lyoka::render::Renderer` for offscreen
rendering. The pipeline uses a floating-point HDR target and 4x MSAA.
PNG export and profiling request CPU readback.

```rust
use lyoka::Scene;

let mut scene = Scene::new();
let rig = scene.spawn();
let camera = scene.spawn();
scene.set_parent(camera, Some(rig))?;
scene.set_local_transform(rig, lyoka::Transform {
    translation: lyoka::Vec3::Y,
    rotation: lyoka::Quat::from_rotation_y(90_f32.to_radians()),
    ..Default::default()
})?;
let world = scene.global_transform(camera)?;
assert_eq!(world.transform_point3(lyoka::Vec3::ZERO), lyoka::Vec3::Y);
# Ok::<(), lyoka::SceneError>(())
```

Applications depend on `lyoka`. The internal `lyoka-core` crate owns the
`bevy_ecs` world. Handles are scoped to one scene and cannot be reused as
identifiers in saved files.

## Coordinates and hierarchy

Lyoka uses right-handed coordinates, meters, +Y up and -Z forward. Angles
use radians. Convert with `f32::to_radians` and `f32::to_degrees`.
Local transforms apply scale, then quaternion rotation, then translation.
Global matrices are computed on demand by walking up the hierarchy. They
preserve shear when rotations and nonuniform scales interact.

Reparenting preserves local coordinates, so world coordinates may change.
Pass `None` to detach. Removing a parent makes its direct children roots
and keeps their subtrees intact. Cycles and foreign handles are rejected.

## Spatial operations

See the [capability map and Rust systems example](docs/REALITYKIT.md).

`Scene` converts positions, directions and surface normals between entity
spaces. Pass `None` for the world. `set_position` uses the same convention.
`look_at` aims local −Z at a world target. `reparent_preserving_world`
returns an error without changing the hierarchy if the new local transform
would require shear or an inverse of a singular matrix. `clone_entity`
creates a detached copy, optionally with its descendants. Use
`despawn_recursive` to remove a subtree.

[Orbit.vk](examples/Orbit.vk) combines continuous spin with a reversible
translation. An entity animates from its authored pose toward absolute
targets in parent space. Angles are in degrees. Rotation takes the shortest
quaternion path. Use `spin` in degrees per second for continuous turns.
`delay` defaults to zero seconds and `duration` to one second per leg.
`smooth` eases each leg, `autoreverses` adds a return leg and `looping`
repeats the sequence. Spin runs independently after the delay. All flags
default to false except `enabled`. A disabled group omits its descendants
from playback, including asset loading. Static inspection keeps the source.
Animated groups may follow simulated bodies but cannot drive colliders
or terrain.

For a parallel view, use `Camera("Plan", position: [0, 0, 8], orthographicHeight: 6)`.
Objects keep the same apparent size at every depth. `Frame::project` and
`Frame::unproject` map between world positions and normalized viewport
coordinates plus camera-space depth. `Frame::pick` returns the nearest
surface inside the clip planes.

Use `Frame::camera_ray` with normalized coordinates (top left at zero)
and viewport aspect ratio. `Frame::raycast` tests both sides of the submitted
triangles and returns the nearest surface of each intersected instance
in distance order. `Scene::owner` on the paired runtime scene resolves
the source node. `Frame::visual_bounds` includes off-screen geometry.
CPU queries scan the triangles and are intended for occasional picks.

## Veka Editor

Activate Lyoka for this project and restart Veka Editor to load the native
plugin. Open a file with `use lyoka` or qualified calls such as `lyoka.Scene`.
The two cube tabs are editor-only. They never add buttons to the viewport
or to the exported application.

- **Lyoka Scene** in the left sidebar lists declarations in source order.
  Indentation follows nesting. Select a row to jump to its code.
- **Lyoka Properties** on the right follows the selection in the file.
  Select a scene to turn autoplay on or choose half, normal or double speed.
  Select an animated Model or ClipTrack to set speed, looping and auto-reverse.
  Select a node to adjust position and scale by 0.25 or rotation by 5°
  on each axis. Explicit parents and component properties are shown as
  written. Computed values stay read-only.

Each adjustment edits the open source document in one undo step. Save
the file to keep it. Deactivate the plugin in Add-ons and plugins to
hide its tabs. Restart when prompted to unload the native library.

## Imported clip playback

[Clips.vk](examples/Clips.vk) runs three independent copies of one model.
Choose a clip by name or zero-based index. MCP `inspect_model` returns the
one-way lengths in seconds in `animationDurations`, parallel to `animations`.

```vk
Model("Lift", source: "Models/Gem.gltf", animation: "Pulse",
      delay: 1, speed: 0.5, looping: false, autoreverses: true)
```

The cursor is `timeOffset + max(0, sceneTime - delay) * speed`. Before
the delay the model holds its starting pose. Both time arguments default to
zero. A speed of zero holds the pose at `timeOffset`. Looping defaults to
true for imported clips. Set `looping: false` to hold the last key until
the scene restarts. With `autoreverses: true`, one cycle includes both
directions and a finite clip ends at its first key.

Set `trimStart` and `trimEnd` on a Model or ClipTrack to play just a range
of the source animation. The bounds are absolute clip seconds and default
to zero and the full length. The end must follow the start. In
[Trim.vk](examples/Trim.vk) the model plays seconds 1–2 back and forth
while a later track uses seconds 1.5–2 at half speed. Seeking and
`timeOffset` are relative to the selected start. Markers and additive
references keep their original source times. Cues outside the range
stay silent. The track's `duration` still limits activity in scene seconds.

In Rust, `model.play("Pulse", ClipMode::Once)` returns a controller with
its own clock. Call `advance(delta_seconds)` and then `sample(world, None)`.
Use `pause`, `resume`, `set_speed`, `seek`, `stop` and `restart` to control it.
Seek uses unscaled clip seconds and emits no events. Stop rewinds and holds.
Use `set_range(start, end)` to restart within a source interval.
`duration()` gives its length, `source_duration()` the original length
and `time()` the absolute sample position. Restart returns to the selected start. A completed clip holds its endpoint.

`advance` reports `ClipEvent::Completed` once or `ClipEvent::Looped(count)`
for all cycles crossed. For authored scenes, reuse a `runtime::Playback`
and read `clip_events()` after each successful sample for model names and
transitions. The first sample, scene changes and backward seeks establish
a baseline without replaying old events. Events follow model order, then
the base clip and each track in declaration order.

## Layering animations

[Tracks.vk](examples/Tracks.vk) combines a fixed starting pose with two
overlapping tracks. For a permanent crossfade to a second clip, leave out
the duration of the new track.

```vk
Model("Crystal", source: "Models/Gem.gltf", animation: "Steps") {
    ClipTrack("Change", animation: "Pulse", delay: 1, fadeIn: 0.75)
}
```

Each track targets its parent Model. An explicit `parent` can refer to a
later declaration. Start with the model's animation or its rest pose and
mix tracks from top to bottom in source order. Each new track blends into
the result so far. A weight of 1 replaces that result. A weight of 0 keeps
it unchanged. A track's timing is independent of the model's speed.

| Track control | Behavior |
| --- | --- |
| `delay`, `duration` | Start in scene seconds and optional active length. The end time is exclusive. |
| `timeOffset`, `speed`, `looping`, `autoreverses` | Follow the imported clip rules above. Use speed 0 to mix in a fixed pose. |
| `weight` | Peak influence from 0 to 1. Defaults to 1. |
| `fadeIn`, `fadeOut` | Linear ramps in scene seconds, default 0. A fade-out needs a duration. Both ramps must fit inside the active interval. |
| `additive` | Add weighted changes on keyed channels only. The default is false. When enabled, this takes precedence over `keyedOnly`. |
| `referenceTime` | Optional absolute time in seconds within the additive clip. Omit to use the model's rest pose. Requires `additive: true`. |
| `maskRoot` | Limit any track to one uniquely named glTF node and its descendants. Use `inspect_model` to list valid names in `maskRoots`. |
| `keyedOnly` | If true, preserve channels absent from this track. Otherwise blend those channels toward the model's rest pose. |
| `enabled` | Set false to remove a track from playback and event reporting. |

Tracks emit loop and completion events under their own names while their
clocks advance, even at zero weight. Ending the active interval does not
synthesize a clip completion. In Rust, capture controller poses with
`layer(weight)`, optionally call `keyed_only()`, then pass the snapshots to
`Model::sample_layers`. All controllers must reference the same model.
Translations, scales and morph weights interpolate linearly. Rotations use
shortest-path quaternion interpolation. Mixing precedes skinning and explicit
model weights still take precedence.

[Additive.vk](examples/Additive.vk) plays the same bend on two vases.
The second adds half of the change since the first key on the Base subtree.
In Rust, use `layer(0.5)?.additive_from(0.)?.subtree("Base")?` or
`additive()` for a rest reference. Translation, scale and morph weights
add weighted differences. Rotation composes a weighted local quaternion
delta. A mask selects local channels, so a moving parent still carries its
children. The inspector lets you toggle additive mode on a clip track.
If you set a reference time in source, remove it before turning the mode off.

### Named clip markers

A `ClipMarker` under an animated `Model` or `ClipTrack` names a time in the
source clip, before speed, delay and offset. See [Markers.vk](examples/Markers.vk).

```vk
Model("Vase", source: "Models/Vase.gltf", animation: "Bend", autoreverses: true) {
    ClipMarker("Midpoint", time: 1)
    ClipMarker("Turn", time: 2)
}
```

After each successful `Playback::sample`, read `playback.marker_events()`.
Each entry gives an owner, a marker name and separate `crossings.forward` and
`crossings.reverse` counts. A long step yields one entry per crossed marker
in declaration order within each track. Counts cover the interval after the
previous sample through the current sample, including the track's final
instant. Turnarounds count on arrival only. A marker at zero fires on a
loop wrap or a return to the start. Initial samples, rewinds and scene edits
establish a silent baseline. Set `enabled: false` on a cue to mute it.

In MCP, call `inspect_clip_events` with a scene path and an ending `time`
in seconds. The optional `since` defaults to zero. Each request independently
reports `clipEvents` for loops and completions, plus `markerEvents` for
directional cue counts. The lower bound is excluded and the upper bound is
included. Both must be in the range 0–60 seconds. No GPU is required.

Rust controllers expose the same counts through
`marker_between(at, from, to)` with unwrapped clip times. These notifications
are for host code. Veka does not automatically invoke a script for a cue.

## Blend shapes and clips

[BlendShapes.vk](examples/BlendShapes.vk) displays two instances of one
indexed gem. The left gem follows a four-second cubic clip. The right gem
uses fixed weights for the same two targets, stretch and width.

```vk
Model("Animated", source: "Models/Gem.gltf", animation: "Pulse")
Model("Pose", source: "Models/Gem.gltf", blendShapeWeights: [0.5, 0.25])
```

Weights are additive in glTF target order. Negative values and values above
one allow extrapolation. Node defaults take precedence over mesh defaults.
A clip can animate weights, translation, scale and rotation with STEP, LINEAR
or CUBICSPLINE interpolation. Explicit weights override just the weight tracks.
Provide one finite value per target on every morphable mesh in the model.
Meshes without targets stay unchanged. A model with no targets rejects an
explicit list. Rust clients can use `Model::sample_with_weights`.

Lyoka applies position and normal deltas before skinning. Geometry without
base normals gets new face normals. Picking and bounds use the deformed
vertices. The shader derives its tangent basis from UVs. Tangent deltas
are unsupported.

### Named blend shapes

[Expressions.vk](examples/Expressions.vk) holds one weight while the other
continues to follow its clip. Select the BlendShape in the Lyoka inspector
to adjust a literal weight by 0.05. Expressions remain read-only.

```vk
Model("Gem", source: "Models/Gem.gltf", animation: "Linear") {
    BlendShape("FixHeight", node: "Crystal", target: "Height", weight: 0.5)
}
```

Use MCP `inspect_model` and read `blendShapeSets` to discover morphable
nodes and their targets. Names come from the glTF node and the optional
mesh `extras.targetNames` array. Use `node: "#0"` for glTF node zero and
`target: "#1"` for the second target when names are missing, ambiguous
or start with a hash. The target array must match the target count for
its names to be used. Unnamed entries appear as null.

A named weight overrides the corresponding `blendShapeWeights` value,
animated value or asset default before skinning. Each node and target
pair accepts one active override. Use `enabled: false` to release it.
Rust callers can inspect `Model::blend_shape_sets()` and pass a slice of
`BlendShapeOverride` values to `Model::sample_with_controls`.

## glTF geometry

The importer reads glTF and GLB triangles, triangle strips and triangle fans.
It expands strips with alternating winding and fans around their first
vertex, preserving the source indices for normals, UVs, skinning and morphs.
Points and lines are unsupported. Each primitive is limited to six million
expanded triangle vertices.

Sparse accessors can replace entries in an existing array or start from
zeros. For example, the stretch target in [Gem.gltf](examples/Models/Gem.gltf)
stores only the two moving tips. Its width target uses a dense array.
Replacement indices must increase strictly and fit the base count. The loader
accepts unsigned 8-, 16- and 32-bit indices and validates the ranges before
decoding. The limit of 12 million position and normal delta vectors per model
applies after expansion.

## Pointer targets

[Targets.vk](examples/Targets.vk) gives a panel one shared target, a
separate button and a decorative dot that lets the pointer pass through.

```vk
Entity("Panel") {
    InputTarget("SelectPanel")
    Cube("Tile")
    Cube("Button", position: [1.25, 0, 0]) {
        InputTarget("Open")
    }
}
```

Attach one InputTarget to an Entity or geometry node. Descendants inherit
the nearest target. Use `acceptsInput: false` on a child target to exclude
its subtree. A deeper target can opt back in. Other areas with no target
let the pointer pass through. These rules leave regular ray casts unchanged.

Build `lyoka::input::InputMap::new(&frame, &scene)` from the same sample.
Call `pick(x, y, aspect)` with normalized coordinates from the top left
and viewport width divided by height. A hit includes the target name,
the node carrying it, the intersected surface and triangle hit data.
Keep a `Pointer` per pointer across frames. Pass its `update` method the
phase and current route. It sends a release to the pressed target and
activates it only when released over that target. Cancel on focus loss.

### Native Veka bindings

[Selection.vk](examples/Selection.vk) displays the clicked and hovered
target names in two text views. Either binding is optional.

```vk
@State var selected = ""
@State var hovered = ""
Scene(selection: $selected, hoveredTarget: $hovered) {
    Camera("Eye", position: [0, 0, 5])
    Cube("Tile") {
        InputTarget("Mint")
    }
}
```

A click writes the InputTarget name to `selection`. Moving the pointer
updates `hoveredTarget`. An empty area returns an empty string and leaving
the viewport clears hover. Picking uses the last presented picture, including
its animation pose and viewport scale. The native Windows and macOS views
register only the gestures requested by the scene. The static CPU fallback
does not send pointer events. CLI inspection accepts binding syntax without
executing the app.

InputTarget accepts optional `hoverColor` and `selectedColor` in #RRGGBB.
Selection takes priority when both colors apply. Feedback replaces the
base color on routed surfaces, keeping textures, opacity and lighting.
Nested targets and excluded decorations keep their own colors. A state
change redraws the frame without restarting playback. In Rust, apply
`lyoka::input::Feedback` once per freshly sampled frame.

MCP `render_scene` accepts optional `selection` and `hoveredTarget`
strings for previewing either state without sending pointer events.

### Constrained translation

Call `InputMap::begin_drag(x, y, aspect, limits)` at press time. Store the
returned Drag until release or cancellation. Each `translation(x, y)`
gives the total world offset in meters from the press, at the original hit
depth. Apply it to the owner's starting world position. For a transformed
parent, convert that offset through the inverse parent transform as a
vector before adding it to the starting local position. Discard the drag
on resize or camera changes to start with a new projection.

MCP `drag_scene` computes the same offset without changing the source.
With the examples directory as root, try these arguments.

```json
{"path":"Targets.vk","x":0.5,"y":0.5,"aspect":1,"endX":0.81,"endY":0.8,"min":[-2,0,0],"max":[2,0,0],"grid":0.5}
```

This moves Panel by [1, 0, 0] in the calculation. The grid rounds each
world component before optional bounds clamp it. Supply both bounds or
neither. Identical zero limits lock an axis. A miss returns a null drag.
The endpoint can leave the viewport. Native Veka drag bindings are pending.

## Rounded boxes

[Rounded.vk](examples/Rounded.vk) demonstrates rounded cubes on a tray.
`Cube("Tile", cornerRadius: 0.15)` rounds all edges in local units before
applying scale. At zero the cube keeps its original geometry. A radius of
0.5 produces a sphere with six UV faces. Nonuniform scale stretches the
curves. Rounded cubes of equal radius reuse the same vertex data during
playback. Ray queries use the rendered triangles. Uniform rigid bodies use
a rounded cuboid or ball, while stretched ones use a convex hull.

## Surface lighting

[Surfaces.vk](examples/Surfaces.vk) compares satin, flat color and emission
under a moving light. Add a Material under a shape or Model to override its
surface. Imported values persist for unspecified properties.

| Property | Behavior |
| --- | --- |
| `opacityThreshold` | Discard samples whose texture alpha times opacity is below this value (0 to 1). Default 0 keeps the entire surface. |
| `transparent` | Blend with the scene behind the surface. Defaults to false for new materials and true for imported glTF BLEND. |
| `opacity` | Multiply texture alpha by this value (0 to 1, default 1) when blending or testing a threshold. |
| `unlit` | Use base color and texture without direct light, sky light or emission. Fog, exposure and display effects still apply. |
| `emissiveColor` | RGB color in `#RRGGBB`. Defaults to black. |
| `emissiveIntensity` | Nonnegative multiplier in linear color space. Defaults to 1. Values above 1 can trigger bloom. |
| `emissiveTexture` | sRGB map multiplied by emission color. A new texture on a black emitter defaults to white tint unless a color is specified. |
| `occlusionTexture` | Red channel controls indirect lighting. A value of zero blocks sky lighting at full strength. |
| `occlusionStrength` | Fraction from 0 to 1. Defaults to 1. |
| `normalScale` | Nonnegative scale of the tangent-space normal X and Y channels. Zero disables normal mapping. |

Emission brightens the surface itself. Add a light to illuminate nearby
objects. glTF and GLB imports read the emission factor, emission and
occlusion maps, occlusion strength, normal scale, `KHR_materials_unlit`
and `KHR_materials_emissive_strength`. Textures use the first UV set.

For a cutout, add `Material("Leaves", texture:"leaves.png", opacityThreshold:0.5)`
to a shape. Use a PNG with an alpha channel. This produces solid pixels and
holes in the color pass, directional shadows and visual picking. Physics
colliders keep their original shape. glTF MASK uses the base color factor's
alpha and defaults to a cutoff of 0.5. OPAQUE ignores alpha.

[Layers.vk](examples/Layers.vk) slides a translucent panel over a second
panel and a solid sphere. Use `Material("Tint", transparent:true, opacity:0.4)`
for a 40% layer. The renderer draws opaque and masked objects first, then
blends transparent instances from far to near in linear HDR, before tone
mapping. Transparent surfaces receive lighting and shadows, but do not
cast solid shadows or write depth. Picking skips zero-alpha samples.
With a threshold, surviving samples still blend.

Sorting uses the view depth of each instance’s bounds center. Intersecting
objects and triangles within one mesh can appear in the wrong order. Both
faces of a closed mesh contribute. Use a single plane for a thin pane.
Refraction and colored shadow transmission are unsupported.

## Veka scenes

See the [Showroom example](examples/Showroom/Sources/App.vk). The plugin
targets Veka 0.113.13 and plugin ABI 1.5. Short names require `use lyoka` at file
scope. Qualified calls still work. Give every node a unique, nonempty
name. Nest children under their parent or set `parent: "Rig"` explicitly,
including forward references. Conflicting parents and cycles are errors.

```swift
use lyoka

view Studio {
    Scene(autoplay: true) {
        Entity("Rig") {
            Camera("Eye", position: [0, 1, 5])
        }
        Cube("Box") {
            Material("Clay", color: "#EB7355", roughness: 0.7)
        }
    }
}
```

Every node accepts optional `position`, `rotation` and `scale` triples.
In .vk files rotation uses degrees applied around fixed X, Y, then Z axes.
The Rust API uses radians. The initial local transform is the identity.

| Declaration | Additional properties |
| --- | --- |
| `lyoka.Entity` | `enabled`, `moveTo`, `rotateTo`, `scaleTo`, `spin`, `duration`, `delay`, `looping`, `autoreverses`, `smooth` |
| `lyoka.Cube` | Unit cube centered at the origin, optional `color` as "#RRGGBB" and `cornerRadius` from 0 to 0.5 |
| `lyoka.Sphere` | Unit diameter, optional `color` as "#RRGGBB" |
| `lyoka.Cylinder` | Closed Y cylinder, height and diameter 1. Rigid bodies require equal X and Z scales |
| `lyoka.Cone` | Closed cone pointing up, height and base diameter 1. Rigid bodies require equal X and Z scales |
| `lyoka.Capsule3D` | Y capsule, total height 1 and diameter 0.5. Rigid bodies require uniform scale. The name keeps Veka’s built-in `Capsule` available |
| `lyoka.Plane` | Unit square in XZ facing +Y, optional `color` as "#RRGGBB" |
| `lyoka.Camera` | `fieldOfView` in degrees (0 to 180 exclusive) or `orthographicHeight` in meters. Optional `nearClip` and `farClip` default to 0.05 and 1000 meters |
| `lyoka.DirectionalLight` | `intensity`, `shadows`, `color`, `temperature` in kelvin |
| `lyoka.PointLight`, `lyoka.SpotLight`, `lyoka.AreaLight` | `range`, `intensity`, `color`, `temperature`. Spots accept `angle` and areas require `size` |
| `lyoka.Environment` | `sky`, `hdr` (Radiance), `exposure`, `fog`, `bloom`, `vignette` |
| `lyoka.Landscape` | Required `size: [width, depth]`, optional `heightmap` (red channel), `height`, `resolution` (2–256), `vegetation` (0–4096), `texture`, `color` |
| `lyoka.ClipTrack` | Required `animation` and Model parent. Supports independent playback, fades, weight and keyed-only overlays |
| `lyoka.Model` | Required `source` (.gltf or .glb), optional `animation`, `speed`, `looping`, `autoreverses`, `delay`, `timeOffset`, `trimStart`, `trimEnd` and `blendShapeWeights` |
| `lyoka.Material` | Required `parent`, optional `color`, `metallic`, `roughness`, `texture`, `metallicRoughnessTexture`, `normalTexture` |
| `lyoka.RigidBody` | Required `parent`, optional `dynamic`, `mass`, `velocity`, `restitution`, `friction` |
| `lyoka.Particles` | `count` (0–4096), `speed`, `lifetime`, `radius`, `color` |

Asset paths use forward slashes relative to the scene. Keep dependencies
inside its directory for CLI rendering and inside the configured root for MCP.

Veka supplies the source directory and project root. The native viewport
fills the available space without buttons or inspector rows. Use
`Scene(autoplay: true, speed: 0.5)` for half-speed playback in Veka.
Playback defaults to off, speed defaults to 1 and accepts 0 through 4.
Zero pauses the clock. Playback loops after 60 simulation seconds.
The legacy boolean `preview` is accepted and ignored. CLI and MCP renders
continue to sample the requested time independently of playback.

Scenes load and render on a thread of their own, with their own queue on the
device of the window, so Veka stays responsive. The interface shows the last
complete picture and asks for the next one. While the code is incomplete, the
last picture stays with the error over it. On D3D12, fences order the short
copy to the compositor texture with Veka's queue. Metal uses Veka's queue.
There is no pixel readback. Set `LYOKA_CPU_PREVIEW=1` for the
fixed-size RGBA preview at time zero.

The [catalog](crates/lyoka-vk/src/catalog.rs) drives registration,
validation and MCP component descriptions.

## CLI and MCP

Build from the repository root with stable Rust. On Windows the binary
has an additional `.exe` extension.

```sh
cargo build --locked -p lyoka-cli
./target/debug/lyoka check examples/Showroom/Sources/App.vk
./target/debug/lyoka inspect examples/Showroom/Sources/App.vk
./target/debug/lyoka mcp --root examples
```

`check` returns a nonzero exit code on failure. `inspect` writes JSON with
view names, declaration locations, parent links, properties, local transforms
and world positions and matrices. Quaternions use XYZW order. Matrices use
column-major order. Showroom's Main camera has world position [2, 1, 5].

Static analysis with `check` or `inspect` uses Veka's parser and the plugin's scene builder. It reads a single
file, walks view bodies and container blocks, and checks both branches of
outer conditionals. It does not execute the app, resolve imported scenes,
type-check unrelated UI, or load assets. Scene declarations use literal arguments. Dynamic expressions inside scenes
produce diagnostics. Use Veka's own project checks alongside these tools.

### Connect a client

The server reads one JSON-RPC message per line from stdin and replies on
stdout. Configure a client with absolute paths appropriate to your checkout.
The example uses Windows paths. On macOS use the executable without `.exe`.

```json
{
  "mcpServers": {
    "lyoka": {
      "command": "C:/Projects/Lyoka/target/debug/lyoka.exe",
      "args": ["mcp", "--root", "C:/Projects/Lyoka/examples"]
    }
  }
}
```

The root defaults to the current working directory. File tools take a
relative path inside this directory. Scene files must be UTF-8 `.vk` files.

| Tool | Example arguments |
| --- | --- |
| `list_components` | `{}` |
| `describe_component` | `{"name":"lyoka.Camera"}` |
| `check_scene` | `{"path":"Showroom/Sources/App.vk"}` |
| `inspect_scene` | `{"path":"Primitives.vk"}` |
| `edit_scene` | `{"path":"Primitives.vk","old":"#FF7945","new":"#1133FF"}` |
| `get_gpu_info` | `{}` |
| `get_scene_stats` | `{"path":"Primitives.vk"}` |
| `pick_scene` | `{"path":"Targets.vk","x":0.5,"y":0.5,"aspect":1,"time":0}` |
| `inspect_clip_events` | `{"path":"Markers.vk","since":1,"time":4}` |
| `render_scene` | `{"path":"Gallery.vk","width":1280,"height":720,"time":0.6}` |
| `inspect_model` | `{"path":"Models/Vase.glb"}` |
| `raycast_scene` | `{"path":"Orbit.vk","time":0,"origin":[2.4,-0.5,5],"direction":[0,0,-1],"distance":10}` |
| `simulate_scene` | `{"path":"Valley.vk","time":1}` |
| `profile_scene` | `{"path":"Valley.vk","iterations":12}` |

`edit_scene` previews an exact text replacement and returns the resulting
inspection. The old text must match once. To save, repeat the call with
`"apply": true`. The match can be anywhere in the file, including UI code.
The server checks the updated file, writes a temporary sibling and replaces
the original only after checking for concurrent changes.

### Preview a scene

Call `render_scene` on `Primitives.vk` to receive an MCP image block with
MIME type `image/png` and base64 data. No output file is created. The server
reads the saved scene on every call and reuses the GPU device and pipeline
within a session. The default resolution, size limits and supported nodes
match the CLI renderer. The server caches assets between calls.

`get_gpu_info` describes the selected adapter, backend and driver.
`get_scene_stats` reports geometry, estimated main-pass batches before
culling and load errors without a GPU. `simulate_scene` returns sampled
node transforms. Profiling times a prepared frame with readback, excluding
PNG encoding. Use 1–60 iterations.

On Windows and macOS, `cargo test --locked --workspace` includes the native
graphics tests. They require DirectX 12 or Metal. The tests cover depth,
surface lighting, transparency, edits in one MCP session, animation seeks,
profiling and rounded box rendering. Other platforms skip these tests.

## Development

Use stable Rust with rustfmt and Clippy. Run these checks from the repository root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked -p lyoka-plugin
cargo run --locked --manifest-path tests/veka/Cargo.toml --target-dir target/veka-test
```

The last command stages the example and the native plugin in
`target/veka-test/Showroom`, loads the library with Veka and checks that
the scene has no buttons. Set `LYOKA_TEST_GPU=1` to check animation,
resizing and scale, or also set `LYOKA_CPU_PREVIEW=1` for image readback. Set `VEKA_LIBRARY` to an
isolated test directory to keep the test separate from your Veka library.

Use English for code, documentation and GitHub contributions. Name branches
`type/topic` and delete them after merging.

## Veka integration

[Veka requirements](VEKA_REQUIREMENTS.md) tracks remaining host and editor
integration work. Lyoka currently runs its own MCP server. See the
[chat handoff](HANDOFF.md) for recent changes and test commands.
