# Lyoka development roadmap

The first seven steps provide the engine workspace, scene graph, .vk plugin,
CLI, standalone MCP server, GPU preview and packaging. Windows x64 has been
tested locally. Run the package workflow on macOS to validate Metal and the
universal build. Step 8 now provides a native GPU view, declarative playback
and resize, with scene and property panels in Veka Editor. Host-mode GPU views still
require [Veka extensions](VEKA_REQUIREMENTS.md).
The following features work in the offscreen pipeline independently of step 8.

| Step | Available today | Further engine work |
| --- | --- | --- |
| 9 | glTF and GLB opaque, masked and blended triangles, strips, fans, sparse accessors, node hierarchy, UV0, PNG and JPEG | Refraction and additional UV sets |
| 10 | Parallel model preload, session caches and dependency metadata checks | Streaming and budgeted eviction |
| 11 | GGX shading, normal, base color and metallic-roughness textures | More glTF material extensions |
| 12 | Luma directional, point, spot and sampled rectangular lights with color temperature | More accurate area lighting |
| 13 | Two directional shadow cascades with filtered sampling | Local light shadows |
| 14 | Forward+ with CPU light lists for 32 × 32 pixel tiles and GPU shading | GPU list building and depth-aware assignment |
| 15 | HDR sky, approximate environment lighting and manual exposure | Filtered environment maps and adaptive exposure |
| 16 | Clip tracks, trim ranges, crossfades, additive poses, subtree masks, named clip markers, playback controllers, loop and completion events, step, linear and cubic transform and morph clips, authored weights, named per-node overrides, CPU skinning with four influences | GPU skinning and animation retargeting |
| 17 | Incremental Rapier simulation and replay for sharp and rounded cubes, uniformly scaled spheres, fixed planes and terrain | Additional collider types |
| 18 | Terra procedural or image heights, distance-based resolution and instanced vegetation | Chunk streaming and layered surfaces |
| 19 | Deterministic ballistic particles with instanced cubes | GPU simulation and transparent sprites |
| 20 | Tone mapping, bloom, fog, vignette and 4x MSAA | Volumetric scattering and temporal effects |
| 21 | Frustum culling, instancing and GPU geometry reuse | Occlusion queries and indirect submission |
| 22 | CLI and MCP frame timings, scene load time and geometry counters | Per-pass GPU timestamps |
| 23 | Eleven MCP tools including model inspection, simulation, profiling and timed rendering | Integration into Veka MCP when a plugin extension API is available |

## Measurement example

One Windows release run on a GeForce RTX 3080 with DirectX 12, 1280 × 720,
12 timed iterations per scene at time zero. These wall-clock times include
readback of a prepared frame. Scene loading, simulation and PNG encoding
are outside the timed loop. Live view performance needs a separate test.

| Scene | Median | p95 | Main batches before culling |
| --- | ---: | ---: | ---: |
| Gallery | 3.25 ms | 4.35 ms | 4 |
| Valley | 3.44 ms | 4.45 ms | 4 |

See the [examples and commands](README.md) to reproduce the measurements.
