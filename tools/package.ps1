# Build a release and pack it for players: dist\ScreamerRally-<version>.zip
#
# The package holds the program, Rally Japan, the documentation and the CRT shader library, each
# from a list below: never game data (the player supplies their own copy of the game), and nothing
# of the folder the game is played from (game\, tools\game.ps1) but the track.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
Set-Location $root

$version = Get-GameVersion
# the player's program: without the developer's tools (the visibility and the track editor, feature
# vis-editor); in a folder of its own, so that it never takes the place of the developer's
# (the libraries' folder on this PC, with the user's name, is not in it: messages say cargo\...)
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# (and Microsoft's C runtime inside the program: not every PC has VCRUNTIME140.dll, and without it
# the program does not start at all)
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo", '-Ctarget-feature=+crt-static' -join [char]0x1f
try { Invoke-Build @('-p', 'screamer', '--no-default-features', '--target-dir', 'target\player') }
finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
Invoke-Build @('-p', 'srtool')

# the track as it was last saved from Maya, also for the repository; a newer one there stays
$track = Join-Path $root 'tracks\rally_japan.srts'
$saved = Join-Path $root 'game\tracks\rally_japan.srts'
$newer = if (Test-Path $saved) { Compare-Track $track $saved } else { 'repository' }
if ($newer -eq 'both') {
    throw "Rally Japan was changed both in the game and in the repository. To pack the repository's: tools\game.ps1 -Track. To pack the game's: copy $saved over $track"
}
if ($newer -eq 'same') { Set-TrackBase $track $saved }
if ($newer -eq 'game') {
    Copy-Item -Force $saved $track
    Set-TrackBase $track $saved
    Write-Host 'Rally Japan: the version saved in the game (tracks\rally_japan.srts is now the same: commit it)'
}

$name = "ScreamerRally-$version"
$crate = Get-ChildItem -Directory (Join-Path $cargoHome 'registry\src\*\opus-pure-*') | Select-Object -Last 1
$opus = Get-Content -Raw (Join-Path $crate.FullName 'LICENSE')
$stage = Join-Path $root "dist\.stage\$name"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, (Join-Path $stage 'tracks') | Out-Null

Copy-Item "target\player\$target\release\ScreamerRally.exe" $stage
Copy-Item $track, (Join-Path $root 'tracks\rally_japan.opus'), (Join-Path $root 'tracks\*.laps'), (Join-Path $root 'tracks\*.vis') (Join-Path $stage 'tracks')
Copy-Item 'docs\USER_GUIDE.md' (Join-Path $stage 'README.md')
Copy-Item 'LICENSE' (Join-Path $stage 'LICENSE.txt')
New-CrtLibrary "target\$target\release\srtool.exe" (Join-Path $stage 'crt-shaders.pak')

@"
Screamer Rally for Windows $version - 30th Anniversary Edition

This program is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License version 3 (LICENSE.txt). It comes with no warranty.
It contains no part of the original game: Screamer Rally and its logo (shown in the first-run
window) are (c) 1997 Milestone / Virgin Interactive; you need your own copy of the game.

Made for this version: the Lancia Stratos, the Subaru Impreza and Rally Japan (tracks\, a scene
the program turns into a track with the generic parts of your copy of the game) with its music,
"Shamisen Breakout", made with Suno.

CRT emulation (the CRT tab) is a port of ShaderGlass, https://github.com/mausimus/ShaderGlass,
Copyright (C) 2021-2025 mausimus (mausimus.net), GNU General Public License v3.0.

crt-shaders.pak holds the RetroArch slang shaders and presets of the crt category
(https://github.com/libretro/slang-shaders, by the libretro community and the many shader
authors credited in each shader's source) as ShaderGlass compiles them, with their lookup
textures. Each shader keeps the licence its authors gave it (most GPL, some MIT, public
domain or other free licences): see its source in the slang-shaders repository for its
authors and terms.

Third-party components compiled into the program (MIT or MIT/Apache-2.0):
windows / windows-sys (Microsoft), iced-x86, and the Rust standard library.
opus-pure (the Opus decoder for the music above), BSD-3-Clause:

$opus
"@ | Set-Content -Encoding utf8 (Join-Path $stage 'NOTICE.txt')

# exactly these files, and no folder names of this PC in the program and the track
$expected = 'LICENSE.txt', 'NOTICE.txt', 'README.md', 'ScreamerRally.exe', 'crt-shaders.pak', 'tracks\rally_japan.laps', 'tracks\rally_japan.opus', 'tracks\rally_japan.srts', 'tracks\sweden.laps', 'tracks\wales.laps', 'tracks\china.laps', 'tracks\canada.laps', 'tracks\italy.laps', 'tracks\arizona.laps', 'tracks\stadium.laps', 'tracks\sweden.vis', 'tracks\wales.vis', 'tracks\china.vis', 'tracks\canada.vis', 'tracks\italy.vis', 'tracks\arizona.vis'
$there = Get-ChildItem -Recurse -File $stage | ForEach-Object { $_.FullName.Substring($stage.Length + 1) }
$other = Compare-Object $expected @($there) | Where-Object { $_.InputObject -ne 'crt-shaders.pak' }
if ($other) { throw "the package is not what it should be: $($other | Out-String)" }
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Join-Path $stage 'ScreamerRally.exe')))
if ($text -match '(?i)(vcruntime|api-ms-win-crt)[\w-]*\.dll') { throw "the program needs $($Matches[0]), which not every PC has" }
if ($text -match '(?i)[\\/]Users[\\/].{0,40}') { throw "the program names a folder of this PC ($($Matches[0]))" }
# (a packed scene names no folder: packing takes them out, and packed again it is the same file)
$shipped = Join-Path $stage 'tracks\rally_japan.srts'
$again = Join-Path $root 'dist\.stage\again.srts'
& "target\$target\release\srtool.exe" track pack $shipped $again
if ($LASTEXITCODE -ne 0 -or -not (Test-SameFile $again $shipped)) {
    throw 'tracks\rally_japan.srts is not a packed scene: save it from the track editor, or pack it with srtool track pack'
}
Remove-Item -Force $again

$zip = Join-Path $root "dist\$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
# (not Compress-Archive: it writes tracks\... with a backslash, which some unzip programs take for a
# part of the file's name)
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
try {
    foreach ($file in $expected | Where-Object { Test-Path (Join-Path $stage $_) }) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $stage $file), $file.Replace('\', '/'), 'Optimal')
    }
} finally { $archive.Dispose() }
Remove-Item -Recurse -Force $stage
Write-Host "created $zip"
