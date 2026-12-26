#requires -Version 7.3
[CmdletBinding()]
param(
    [ValidateSet('Native', 'Build', 'Combine', 'Verify')]
    [string] $Mode = 'Native',
    [string] $Archive
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
$stage = Join-Path $root 'target/package'
$dist = Join-Path $root 'target/dist'
$platform = if ($IsWindows) { 'windows' } elseif ($IsMacOS) { 'macos' } else { throw 'Windows or macOS required.' }
$native = Join-Path $stage $platform
$files = @{
    windows = @('veka_plugin_lyoka.dll', 'lyoka.exe')
    macos = @('libveka_plugin_lyoka.dylib', 'lyoka')
}

function Build-LyokaBinaries {
    New-Item -ItemType Directory -Force -Path $native | Out-Null
    $build = @('build','--release','--locked','--target-dir','target','-p','lyoka-plugin','-p','lyoka-cli')
    if ($IsWindows) {
        if (!(rustc -vV | Select-String '^host: x86_64-pc-windows-msvc$')) {
            throw 'The Windows package requires the x86_64 MSVC toolchain.'
        }
        cargo @build
        foreach ($file in $files.windows) {
            Copy-Item -LiteralPath "target/release/$file" -Destination $native -Force
        }
    } else {
        cargo @build --target aarch64-apple-darwin --target x86_64-apple-darwin
        foreach ($file in $files.macos) {
            $universal = Join-Path $native $file
            lipo -create "target/aarch64-apple-darwin/release/$file" "target/x86_64-apple-darwin/release/$file" -output $universal
            lipo "$universal" -verify_arch arm64 x86_64
            codesign --force --sign - $universal
            codesign --verify $universal
        }
    }
}

function New-LyokaPackage([string[]] $Platforms) {
    $suffix = if ($Platforms.Count -eq 2) { 'windows-macos' } elseif ($IsWindows) { 'windows-x64' } else { 'macos-universal' }
    $path = Join-Path $dist "Lyoka-$version-$suffix.vkplugin"
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $entries = [ordered]@{
        'README.md' = 'docs/INSTALL.md'
        'examples/Mechanisms.vk' = 'examples/Mechanisms.vk'
        'examples/Checkpoint.vk' = 'examples/Checkpoint.vk'
        'examples/Orbit.vk' = 'examples/Orbit.vk'
        'examples/Gallery.vk' = 'examples/Gallery.vk'
        'examples/Valley.vk' = 'examples/Valley.vk'
        'examples/Models/Vase.gltf' = 'examples/Models/Vase.gltf'
        'examples/Models/Vase.bin' = 'examples/Models/Vase.bin'
        'examples/Models/Vase.glb' = 'examples/Models/Vase.glb'
        'examples/Models/Vase.png' = 'examples/Models/Vase.png'
        'Preview.png' = 'examples/Primitives.png'
        'examples/Primitives.vk' = 'examples/Primitives.vk'
        'examples/Showroom/Showroom.veka' = 'examples/Showroom/Showroom.veka'
        'examples/Showroom/Sources/App.vk' = 'examples/Showroom/Sources/App.vk'
    }
    foreach ($asset in @('Gallery.vk','Valley.vk','Primitives.vk','Models/Vase.gltf','Models/Vase.glb','Models/Vase.bin','Models/Vase.png')) {
        $entries["examples/Showroom/Sources/$asset"] = "examples/Showroom/Sources/$asset"
    }
    $manifest = Get-Content -LiteralPath 'plugin.vk' -Raw
    if (!$manifest.Contains(('version: "{0}"' -f $version))) { throw 'Plugin and Cargo versions differ.' }
    foreach ($os in $files.Keys) {
        if ($os -notin $Platforms) {
            $manifest = $manifest -replace "(?m)^[ \t]*${os}:[^\n]*\n", ''
            continue
        }
        foreach ($file in $files[$os]) {
            $entries["bin/$file"] = Join-Path $stage "$os/$file"
        }
    }
    $temp = "$path.$([guid]::NewGuid()).tmp"
    $zip = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $entry = $zip.CreateEntry('plugin.vk')
        $writer = [IO.StreamWriter]::new($entry.Open(), [Text.UTF8Encoding]::new($false))
        try { $writer.Write($manifest.Replace("`r`n","`n")) } finally { $writer.Dispose() }
        foreach ($item in $entries.GetEnumerator()) {
            $src = (Resolve-Path -LiteralPath $item.Value).Path
            $entry = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $src, $item.Key)
            if ($item.Key -eq 'bin/lyoka') { $entry.ExternalAttributes = 0x81ED0000 }
        }
    } finally { $zip.Dispose() }
    Move-Item -LiteralPath $temp -Destination $path -Force
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($path))" | Set-Content -LiteralPath "$path.sha256" -Encoding ascii
    return $path
}

function Test-LyokaPackage([string] $Path) {
    $expected = ((Get-Content -LiteralPath "$Path.sha256" -Raw) -split '\s+')[0]
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $expected) { throw 'Archive checksum mismatch.' }
    $test = Join-Path $root "target/veka-test/package-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Path $test | Out-Null
    $previous = $env:VEKA_LIBRARY
    try {
        $env:VEKA_LIBRARY = Join-Path $test 'Library'
        cargo run --locked --manifest-path tests/veka/Cargo.toml --target-dir target/veka-test -- $Path
        $installed = Join-Path $env:VEKA_LIBRARY "Plugins/veka/lyoka/$version"
        $cli = Join-Path $installed "bin/$($files[$platform][1])"
        if ($IsMacOS) {
            test -x $cli
            if ($LASTEXITCODE) { throw 'Veka did not preserve the CLI execute bit.' }
        }
        if ((& $cli --version) -ne "lyoka $version") { throw 'CLI version mismatch.' }
        $examples = Join-Path $installed 'examples'
        & $cli check (Join-Path $examples 'Primitives.vk')
        & $cli check (Join-Path $examples 'Gallery.vk')
        & $cli check (Join-Path $examples 'Valley.vk')
        $messages = @(
            '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"package-test","version":"1"}}}'
            '{"jsonrpc":"2.0","method":"notifications/initialized"}'
            '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_scene_stats","arguments":{"path":"Primitives.vk"}}}'
            '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_scene_stats","arguments":{"path":"Gallery.vk"}}}'
        )
        $responses = $messages | & $cli mcp --root $examples | ForEach-Object { ConvertFrom-Json -InputObject $_ }
        if ($responses[0].result.serverInfo.name -ne 'lyoka-mcp' -or
            ($responses[1].result.content[0].text | ConvertFrom-Json).nodeCount -ne 8) { throw 'MCP smoke test failed.' }
        $gallery = $responses[2].result.content[0].text | ConvertFrom-Json
        if ($gallery.loadErrors.Count -ne 0 -or $gallery.geometry.triangles -le 0) { throw 'Installed model loading failed.' }
        Write-Host "Verified plugin, CLI and MCP in $installed"
    } finally { $env:VEKA_LIBRARY = $previous }
}

Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'lyoka-plugin').version
    if (!$version) { throw 'Missing plugin version.' }
    if ($Mode -in 'Native','Build') { Build-LyokaBinaries }
    if ($Mode -eq 'Native') { $Archive = New-LyokaPackage @($platform) }
    if ($Mode -eq 'Combine') { $Archive = New-LyokaPackage @('windows','macos') }
    if ($Mode -in 'Native','Verify') {
        if (!$Archive) { throw 'Specify -Archive with -Mode Verify.' }
        Test-LyokaPackage (Resolve-Path -LiteralPath $Archive).Path
    }
    if ($Archive) { Write-Host $Archive }
} finally { Pop-Location }
