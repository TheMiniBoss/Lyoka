# Veka requirements for Lyoka

## Veka Editor integration

**Status** Project previews can call runtime views. Dedicated editor panels
and menus are listed as v2 features in the [plugin guide](https://github.com/TheMiniBoss/Veka/blob/4fe399f1f52891672a2b473f0bd3dc3041bf3012/docs/PLUGINS.md).
Reviewed against Veka 0.46.0 on 2026-12-17.

Keep Lyoka's runtime views available in exported apps. Allow the same
package to register editor-only controls for a 3D viewport, hierarchy,
inspector and timeline. Provide the active document, project-relative
asset resolution, selection events and edits through the editor's undo
stack. Release subscriptions and GPU resources when the project closes.

Lyoka 0.1.1 uses image_rgba in the project view. The Windows integration
test checks the pixel buffer and control actions on a headless Veka surface.
Readback and upload are still required. The preview controls belong to the
view, so they also appear in exported applications when explicitly enabled.
The plugin currently uses LYOKA_ASSET_ROOT or the process working directory
because it cannot query the source file directory from a view call.

Acceptance test: activate Lyoka in a project, open a scene and select a
model. Changing its position in the inspector should update the preview
and source in one undoable operation. Export the project and verify only
runtime views are present.

## Executable helpers installed from a .vkplugin on macOS

**Status** Automatic preservation of CLI execution permissions is blocked.
Source inspection on 2026-12-17, pending a macOS runtime check.

Veka's [ZIP installer](https://github.com/TheMiniBoss/Veka/blob/4fe399f1f52891672a2b473f0bd3dc3041bf3012/crates/veka-project/src/packages.rs)
creates ordinary files and copies the contents without restoring the Unix
executable bit. This affects the bundled Lyoka CLI and its MCP subcommand.
The package records mode 0755 for the macOS CLI. Until Veka supports this
case, the owner can explicitly enable execution on the installed bin/lyoka.

Please support an explicit executable helper declaration or preserve owner
execute permission on trusted plugin executables. Verify a fresh installation
in both the user and project libraries by launching the CLI directly.

## Unqualified plugin views in .vk files

**Status** Direct unqualified plugin calls are blocked. Reviewed on 2026-12-17 by source inspection.

Lyoka registers all views under one plugin prefix, including lighting (Luma)
and terrain (Terra). Authors should be able to write `Scene`, `Camera`,
`DirectionalLight` and `Landscape` without repeating `lyoka.`.

The [plugin registry](https://github.com/TheMiniBoss/Veka/blob/main/crates/veka-app/src/plugins.rs)
stores qualified names. The [evaluator](https://github.com/TheMiniBoss/Veka/blob/main/crates/veka-lang/src/eval.rs)
recognizes plugin views through a member expression with a registered prefix.
Omitting the manifest prefix defaults to the plugin name.

Requested behavior: allow a file to opt into short names for an activated
plugin. Keep qualified calls available to resolve ambiguity. Resolve names
consistently in the editor, checker and runtime. Preserve the canonical name
and arguments in the plugin's child view API.

Acceptance test: compare a scene with short names against its qualified
equivalent. Verify identical nested plugin calls and diagnostics for ambiguous
names. Files without the opt-in must retain their existing behavior.

## Nested scene declarations

**Status** Blocked for recursive declaration inspection in ABI 1.2. Direct
children were verified on Windows with Veka 0.46.0 on 2026-12-17.

The [host's Call::declared](https://github.com/TheMiniBoss/Veka/blob/4fe399f1f52891672a2b473f0bd3dc3041bf3012/crates/veka-app/src/plugins.rs)
copies only the name and arguments. The [Rust SDK](https://github.com/TheMiniBoss/Veka/blob/4fe399f1f52891672a2b473f0bd3dc3041bf3012/crates/veka-plugin/src/lib.rs)
exposes no descendants on ChildView. The parent cannot distinguish a leaf
from a declaration whose children were omitted.

Please expose ordered descendants through both the plugin ABI and Rust SDK
without requiring a child to be rendered. Verify that Scene can inspect
Entity → Model → Material, including evaluated arguments, and detect
unsupported children. Until then Lyoka uses direct declarations with explicit
parent references. Nested declarations can be silently lost.

## GPU textures in Veka runtime plugin views

**Status** Blocked on the public Veka plugin ABI 1.2. Reviewed on 2026-12-16 by source inspection. No runtime test has been performed.

## Required behavior

An ordinary Veka application must be able to display a Lyoka runtime plugin view on Windows and macOS. Lyoka renders into a GPU texture and Veka samples the same allocation during composition. No CPU readback, pixel upload or intermediate texture copy should be required for handoff.

## Where the public API stops

1. [The plugin ABI](https://github.com/TheMiniBoss/Veka/blob/main/crates/veka-plugin/include/veka_plugin.h) supports view registration and access to the Veka function table. The opaque VekaPluginHost is a plugin service handle. Neither it nor the view call exposes the active rendering host.
2. [The Veka function table](https://github.com/TheMiniBoss/Veka/blob/main/crates/veka-ffi/include/veka_api.h) exposes texture_from_native, image_texture, texture_changed and texture_free. Import requires a VekaHost. There is no equivalent import scoped to the current native application view.
3. [Host::add_texture_now](https://github.com/TheMiniBoss/Veka/blob/main/crates/veka-app/src/host.rs) registers the texture with that host's painters and renderer. Creating another host inside the plugin would register it with a different renderer. Casting a VekaPluginHost to a VekaHost is invalid.

## Requested Veka capability

Provide a supported way for a runtime plugin view to render into a texture owned by the active compositor or import a compatible native texture into it. A view-scoped API would avoid exposing the entire host. Please specify the following guarantees.

- Device or adapter compatibility, supported formats, color space, alpha convention and physical pixel dimensions.
- How rendering is scheduled, how a completed frame requests a redraw and when the producer may safely reuse each texture. Prefer GPU synchronization without a CPU wait per frame.
- Ownership and retirement of in-flight textures during resize, scale changes, view removal and device loss.

If an existing public path already meets these requirements, a minimal documented example would resolve the API question.

## Acceptance test after a Veka update

Load a runtime plugin in a native Veka window on each platform. Draw a changing pattern under a translucent Veka control. Resize the view, change display scale, then remove and recreate it. Verify correct colors, ordering and resource release. Use a GPU capture to confirm the compositor samples the rendered allocation directly and check for per-frame blocking waits.
