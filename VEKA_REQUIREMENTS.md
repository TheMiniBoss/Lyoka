# GPU textures in Veka runtime plugin views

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
