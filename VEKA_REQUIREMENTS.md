# Veka requirements for Lyoka

## Lyoka 0.2.0 on 2026-12-18

The plugin and test host pin [Veka 0.52.0, ABI 1.4](https://github.com/TheMiniBoss/Veka/blob/01dece839f4d8c3b7afa06a8a96a64963bd1ccd0/Docs/PLUGINS.md).
The migration resolves short names, nested declarations, resource paths
and native view presentation. The manifest declares the macOS CLI as an
executable. The Windows test loads Lyoka's DLL into Veka, renders through
the DX12 compositor and checks orbit, playback, resize and scale. The
plugin's queue and Veka's queue share a device and use GPU fences. Only
the test reads the final composed image back for pixel assertions.

### Remaining requests for the Veka team

- Expose editor panels, selection, document edits and undo support to
  activated plugins. Current controls are part of the rendered view.
- Support GPU views in embedded host mode for Unreal and Unity. The native
  window API is sufficient for the current desktop renderer.
- Expose a supported plugin tool registration path in the Veka MCP server.
  The Lyoka MCP server still runs independently.

Validate the real editor window and the macOS install and Metal path
separately. See [HANDOFF.md](HANDOFF.md) for reproduction steps.

## Historical review before the Lyoka 0.2.0 migration

The remaining sections record findings from Lyoka 0.1.1. They describe the
old dependency and should not be used as current setup instructions.

Lyoka 0.1.1 pinned Veka 0.46.0 (ABI 1.2). The sections below describe
that baseline. [Veka main at 01dece8](https://github.com/TheMiniBoss/Veka/blob/01dece839f4d8c3b7afa06a8a96a64963bd1ccd0/Docs/CHANGELOG.md)
reports 0.52.0 (ABI 1.4). The latest remote tag found was v0.46.0-261214.1.

| Requirement | Status on the reviewed main commit |
| --- | --- |
| Executable helpers | Implemented in 0.46.1. ZIP modes are preserved and the manifest accepts `executables`. macOS installation remains untested here. |
| Nested declarations | Implemented in 0.47.0 through `ChildView::children`. Lyoka must consume the tree and update its static parser. |
| Asset paths | Implemented in 0.47.0 through `ViewCall::source_dir()` and `project_dir()`. Lyoka still needs to use these paths and scope cached requests by directory. |
| Unqualified views | Implemented in 0.52.0. The runtime accepts `use lyoka`. Add manifest view names and resolve short names in Lyoka's static analysis before switching shared examples. |
| GPU handoff | Implemented in 0.51.0 for native windows. Lyoka must opt into `gpu-views` and render on the supplied device and queue. Host mode for game engines remains unsupported. |
| Editor panels and menus | Still listed as future editor extensions in the [plugin guide](https://github.com/TheMiniBoss/Veka/blob/01dece839f4d8c3b7afa06a8a96a64963bd1ccd0/Docs/PLUGINS.md). |

Windows tests against 0.52.0 in an isolated copy:

- The unchanged Lyoka 0.1.1 DLL passed the Showroom RGBA and interaction
  checks on a headless Veka surface with both qualified and short names.
- The shipped CLI rejects `use lyoka`. With the newer SDK the static parser
  still reports no scene. All 31 existing tests passed after initializing
  the new children field in two Rust constructors in the test copy.
- A separate Veka GPU drawing on an RTX 3080 used DirectX 12 and alternated
  two native textures. Composed pixels matched red and green test frames at
  128 × 64 and after scaling to 256 × 128. This exercises the Veka renderer,
  not Lyoka's native GPU bridge. No manual editor or macOS test was run.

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
