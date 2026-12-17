# Install Lyoka

Lyoka is a native Veka runtime plugin with a companion command-line tool.
The same executable serves MCP clients. The plugin requires Veka plugin ABI
1.2 with view support. The integration tests use Veka 0.46.0.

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
2. Verify the author and plugin ID `theminiboss/lyoka`. Installing the same
   version replaces the installed copy. Keep your own scenes outside it.
3. Activate Lyoka for the project and restart the editor. For manual project
   configuration, add `{ id: "theminiboss/lyoka", version: "^0.1.1" }` to the
   `plugins` list in the .veka manifest.
4. Open the bundled Showroom project or copy its view into your project.
   Select the App view and enable interaction in the preview. The initial
   selection is Camera Main at [2, 1, 5]. If your project has a local
   0.1.0 copy, activate 0.1.1 and restart the editor.

## Inline 3D preview

Use `lyoka.Scene(preview: true)` to show orbit, zoom, time, reload and
selection controls above the image. Orbit rotates around the world Y axis.
Previous and Next cycle through declarations and show the parent and world
position. Reset restores the authored camera and time zero. These actions
change the preview only. Edit the .vk source to persist scene changes.

Use `lyoka.Scene` to show only the image. The preview flag also applies in
a running application. Remove it before exporting if you want no controls.
The preview renders one 576 × 324 frame per request on a background thread,
then transfers RGBA pixels through the CPU. A GPU with DX12 or Metal is required.

The plugin API does not expose the active file directory. Set the environment
variable LYOKA_ASSET_ROOT to the directory containing the scene's assets before
launching Veka Editor. The default is the process working directory. Reload
assets after editing textures or models. Showroom's App needs no asset files.

## Find the CLI

The package directory is `Plugins/theminiboss/lyoka/0.1.1` under the library.
The default user library is `%LOCALAPPDATA%\Veka\Library` on Windows and
`~/Library/Application Support/Veka/Library` on macOS. A custom `VEKA_LIBRARY`
overrides that location. For a project install, use the project directory
as the library root.

Windows PowerShell

```powershell
$pkg = Join-Path $env:LOCALAPPDATA 'Veka/Library/Plugins/theminiboss/lyoka/0.1.1'
& "$pkg/bin/lyoka.exe" --version
& "$pkg/bin/lyoka.exe" check "$pkg/examples/Primitives.vk"
& "$pkg/bin/lyoka.exe" render "$pkg/examples/Primitives.vk" preview.png
```

macOS Terminal

```sh
pkg="$HOME/Library/Application Support/Veka/Library/Plugins/theminiboss/lyoka/0.1.1"
chmod u+x "$pkg/bin/lyoka"
"$pkg/bin/lyoka" --version
"$pkg/bin/lyoka" check "$pkg/examples/Primitives.vk"
"$pkg/bin/lyoka" render "$pkg/examples/Primitives.vk" preview.png
```

Veka's ZIP installer can omit the executable bit on macOS. The command above
restores it for the owner of the CLI only. The renderer requires DirectX 12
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
