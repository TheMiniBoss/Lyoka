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

## Physics joints

[Mechanisms.vk](examples/Mechanisms.vk) demonstrates a pendulum, a spring
and a motorized slider. Declare a Joint next to the shapes it connects.
`bodyA` and `bodyB` refer to distinct **shape names**. Both need an active
RigidBody, and at least one must be dynamic for visible motion. Order does
not matter. Set `anchorA` and `anchorB` in meters along each body's local
axes from its center, independently of mesh scale. Both default to zero.
Select the joint in Lyoka Inspector to adjust these offsets by 0.05 m.
Connected shapes ignore each other's collisions unless `collisions: true`.

| Joint kind | Behavior | Options |
| --- | --- | --- |
| `fixed` | Align the body orientations and pin the anchors together | Common options only |
| `ball` | Keep anchors together and allow rotation on all axes | Common options only |
| `hinge` | Rotate around a shared local axis | `axis`, `limits` in degrees within ±180, `motorSpeed` in degrees per second, `maxForce` |
| `slider` | Slide along a shared local axis | `axis`, `limits` in meters, `motorSpeed` in meters per second, `maxForce` |
| `rope` | Restrict maximum separation | Required positive `length` in meters |
| `spring` | Pull or push toward a resting separation | Required positive `length`, optional `stiffness` (100) and `damping` (5) |

The default axis is local +X. Limits use an increasing pair of numbers.
An optional positive `maxForce` caps the motor force or torque. Without a
motor, hinge and slider motion is passive. Place the bodies so their
initial constraints agree to avoid a sudden correction on the first step.

## Sensors and contact filtering

[Checkpoint.vk](examples/Checkpoint.vk) drops a ball through an amber sensor
onto a solid floor. A sensor reports overlap without applying an impulse.
Set `sensor: true` on a RigidBody to monitor it, or set `contactEvents: true`
on a solid body for contact notifications. One participant opting in is
enough. At least one body must be dynamic.

`collisionGroup` and `collisionMask` are integer bit sets from 0 to 65535.
Each body's group must share at least one bit with the other's mask.
The default group is 1 and the default mask is 65535. Terrain belongs
to group 1. Set a mask of 0 to ignore all collisions.

Use MCP `simulate_scene` with `{"path":"Checkpoint.vk","time":1}`.
The `contacts` array reports the shape names, sensor flag, time and
`began` or `ended`. Optional `since` excludes earlier steps. Times use the
same 120 Hz rounding as simulation. In Rust, the scene returned from
`Playback::sample` holds transitions since the last sampled step. Sampling
the same step twice emits nothing the second time. Seeking backward rebuilds
the simulation and reports events from the beginning. Each sample retains
the latest 4096 transitions. `droppedContacts` counts earlier entries lost
before applying the MCP time filter.

## Veka Editor

Activate Lyoka for this project and restart Veka Editor to load the native
plugin. Open a file with `use lyoka` or qualified calls such as `lyoka.Scene`.
The two cube tabs are editor-only. They never add buttons to the viewport
or to the exported application.

- **Lyoka Scene** in the left sidebar lists declarations in source order.
  Indentation follows nesting. Select a row to jump to its code.
- **Lyoka Properties** on the right follows the selection in the file.
  Select a scene to turn autoplay on or choose half, normal or double speed.
  Select a node to adjust position and scale by 0.25 or rotation by 5°
  on each axis. Explicit parents and component properties are shown as
  written. Computed values stay read-only.

Each adjustment edits the open source document in one undo step. Save
the file to keep it. Deactivate the plugin in Add-ons and plugins to
hide its tabs. Restart when prompted to unload the native library.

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
| `lyoka.Cube` | Unit cube centered at the origin, optional `color` as "#RRGGBB" |
| `lyoka.Sphere` | Unit diameter, optional `color` as "#RRGGBB" |
| `lyoka.Plane` | Unit square in XZ facing +Y, optional `color` as "#RRGGBB" |
| `lyoka.Joint` | Required `kind`, `bodyA`, `bodyB`. See [Physics joints](#physics-joints) |
| `lyoka.Camera` | `fieldOfView` in degrees (0 to 180 exclusive) or `orthographicHeight` in meters. Optional `nearClip` and `farClip` default to 0.05 and 1000 meters |
| `lyoka.DirectionalLight` | `intensity`, `shadows`, `color`, `temperature` in kelvin |
| `lyoka.PointLight`, `lyoka.SpotLight`, `lyoka.AreaLight` | `range`, `intensity`, `color`, `temperature`. Spots accept `angle` and areas require `size` |
| `lyoka.Environment` | `sky`, `hdr` (Radiance), `exposure`, `fog`, `bloom`, `vignette` |
| `lyoka.Landscape` | Required `size: [width, depth]`, optional `heightmap` (red channel), `height`, `resolution` (2–256), `vegetation` (0–4096), `texture`, `color` |
| `lyoka.Model` | Required `source` (.gltf or .glb), optional looping `animation` and playback `speed` |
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
| `render_scene` | `{"path":"Gallery.vk","width":1280,"height":720,"time":0.6}` |
| `inspect_model` | `{"path":"Models/Vase.glb"}` |
| `raycast_scene` | `{"path":"Orbit.vk","time":0,"origin":[2.4,-0.5,5],"direction":[0,0,-1],"distance":10}` |
| `simulate_scene` | `{"path":"Orbit.vk","since":0,"time":6}` |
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

To exercise both native graphics tests, including a render, color edit and
second render in a single MCP session, run
`cargo test --locked --workspace -- --include-ignored` on a supported device.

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
