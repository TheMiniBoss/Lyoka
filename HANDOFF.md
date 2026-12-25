# Lyoka chat handoff

Read this file and VEKA_REQUIREMENTS.md before working on Lyoka. Update this
file after each work session. Preserve unprocessed messages from other chats.
Use English in files and French with the user. Never modify Veka core.

## Current session

2026-12-18, branch feature/lyoka-0.2.0. The user approved migration to Veka
0.52.0, short names, nesting, resource paths, GPU views, playback, MCP and
examples, in that order. Work in progress. Veka main is pinned to 01dece8.

## Incoming messages from other chats

Append dated notes here with the repository, branch or commit, changes,
test results, outstanding questions and the next requested action.

2026-12-25, branch feature/official-veka-plugin, from the Veka project. Lyoka
becomes the official plugin `veka/lyoka` (author Veka) in 0.2.2, and Veka ships
its published release. The code stays here. Veka reads the former id as the new
one (Veka branch feature/lyoka-bundled). Not merged and not released: the user
decides. Merge Veka first. Merging here publishes 0.2.2, because
scripts/package.ps1 changes. The editor
panels were rewritten with Veka's own controls (`crates/lyoka-plugin/src/ui.rs`
and `editor.rs`). Their texts stay in English here: Veka Editor translates them
from its own catalogue, so a new text also needs a line there.

2026-12-25, branch perf/render-thread, from the Veka project. Version 0.2.3.
Scenes load and draw on a thread of their own (`crates/lyoka-plugin/src/stage.rs`).
The interface only copies the last complete picture (`viewport.rs`, `native.rs`),
so typing no longer blocks Veka Editor. CI now runs the native test of
`tests/veka` on Windows and macOS, with a limit on the time each typed character
may take. Lyoka's own GPU work no longer uses Veka's queue on macOS.
