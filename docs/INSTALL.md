# Install Lyoka

Lyoka is a native Veka runtime plugin with a companion command-line tool.
The same executable serves MCP clients. The plugin requires Veka plugin ABI
1.5 for editor panels. This build targets Veka 0.113.13 at revision
09e9e19809dd05ea526ad85fa8bdfda7b5fc6af8. Earlier ABI 1.4 hosts cannot load it.

Lyoka ships with Veka from 0.114.0, like Dock: activate `veka/lyoka` in the
project, there is nothing to install. The steps below are for another version
or an older Veka. Lyoka was `theminiboss/lyoka` before 0.2.2. Veka 0.114.0 and
later read that id as `veka/lyoka`. An older Veka needs the id changed by hand
in the .veka manifest.

## Choose and verify a package

Use the combined Windows and macOS package, or the native package matching
your computer. Windows builds target x64. macOS builds target Apple silicon
and Intel. The package is a development build compiled with Rust's release
profile. It has no publisher certificate or notarization.

Compare the archive SHA-256 with the accompanying .sha256 file from a trusted
source. On Windows use `Get-FileHash -Algorithm SHA256 <archive>`. On macOS
run `shasum -a 256 -c <archive>.sha256` in the download directory. Veka may
show a different digest because it hashes the extracted files.

## Install and activate

1. Open a project in Veka Editor. In Library choose Install and select the
   .vkplugin archive. Leave Copy into the project unchecked for a user install.
2. Verify the author and plugin ID `veka/lyoka`. Installing the same
   version replaces the installed copy. Keep your own scenes outside it.
3. Activate Lyoka for the project and restart the editor. For manual project
   configuration, add `{ id: "veka/lyoka", version: "^0.2.2" }` to the
   `plugins` list in the .veka manifest.
4. Open the bundled Showroom project or copy its view into your project.
   Select the App view. Activate the new build and restart the editor
   if Showroom still has a local copy of an earlier plugin.

Open a Lyoka source file to display the cube tabs. Use Lyoka Scene on the
left to select a declaration and Lyoka Properties on the right to edit it.
Use Undo to revert an adjustment. These panels belong to the editor only.

## Native 3D view

Open App.vk in Showroom for particles, Gallery.vk for a skinned model
or Valley.vk for terrain and physics. The view displays just the scene.
Use `Scene(autoplay: true, speed: 0.5)` for half speed or `Scene()` for
a still image. Playback loops after 60 seconds of simulation. Speed
defaults to 1 and ranges from 0 (paused) to 4. The legacy boolean
`preview` has no effect.

Native views use the compositor's BGRA8 textures on DirectX 12 or Metal.
The viewport follows layout and display scale up to 4096 pixels per axis
and 8,388,608 total pixels. For diagnostics set `LYOKA_CPU_PREVIEW=1`
before launching Veka for the fixed 576 × 324 readback path at time zero. Both paths need a GPU.

Keep assets inside the project. Paths use forward slashes relative to
the declaring file. When Veka supplies no file directory, Lyoka falls
back to LYOKA_ASSET_ROOT or the process working directory. Reopen the project
after changing textures, models or height maps.

## Find the CLI

The package directory is `Plugins/veka/lyoka/0.2.2` under the library.
The default user library is `%LOCALAPPDATA%\Veka\Library` on Windows and
`~/Library/Application Support/Veka/Library` on macOS. A custom `VEKA_LIBRARY`
overrides that location. For a project install, use the project directory
as the library root.

Windows PowerShell

```powershell
$pkg = Join-Path $env:LOCALAPPDATA 'Veka/Library/Plugins/veka/lyoka/0.2.2'
& "$pkg/bin/lyoka.exe" --version
& "$pkg/bin/lyoka.exe" check "$pkg/examples/Primitives.vk"
& "$pkg/bin/lyoka.exe" render "$pkg/examples/Primitives.vk" preview.png
```

macOS Terminal

```sh
pkg="$HOME/Library/Application Support/Veka/Library/Plugins/veka/lyoka/0.2.2"
"$pkg/bin/lyoka" --version
"$pkg/bin/lyoka" check "$pkg/examples/Primitives.vk"
"$pkg/bin/lyoka" render "$pkg/examples/Primitives.vk" preview.png
```

The manifest declares bin/lyoka as an executable. The renderer requires DirectX 12
or Metal. For the animated example keep the Models directory beside Gallery.vk.
Run these commands from a writable directory with the installed CLI on PATH.

```sh
lyoka render examples/Gallery.vk gallery.png 1280 720 --time 0.6
lyoka render examples/Valley.vk valley.png 1280 720 --time 1
lyoka profile examples/Valley.vk 12
```

These relative paths assume you copied the examples directory here. Time is
in seconds from 0 to 60. Each render samples a single frame.

## Connect MCP

In the client's MCP configuration, replace both absolute paths below.
Use `bin/lyoka` on macOS. Point the root at a project directory containing
your own copies of the scenes you want the agent to read or edit.

```json
{
  "mcpServers": {
    "lyoka": {
      "command": "C:/path/to/installed/package/bin/lyoka.exe",
      "args": ["mcp", "--root", "C:/Projects/MyApp"]
    }
  }
}
```

The client starts the server over standard input and output. Try
`list_components`, then `render_scene` with a relative path to a copy of
`Primitives.vk`. The server returns a PNG directly to the client.
Use `inspect_model` with `Models/Vase.glb`, `simulate_scene` with
`Valley.vk` and time 1, or `profile_scene` to measure a prepared frame.
