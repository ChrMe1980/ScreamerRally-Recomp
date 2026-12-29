# Build the game and put it into its one folder, game\ (not in the repository):
#
#   game\ScreamerRally.exe        the program, with the developer's tools (--track-editor, --vis-editor)
#   game\crt-shaders.pak          the CRT shader library
#   game\tracks\rally_japan.opus  its music
#   game\tracks\rally_japan.laps  the laps the computer's cars practised on it
#   game\tracks\<track>.laps      those on the original tracks that have new drivers
#   game\tracks\<track>.vis       the view distance edits of six original tracks
#   game\tracks\rally_japan.srts  Rally Japan as the game plays it; "Save to game" in Maya writes it
#   game\data, game\logs          settings, saves, view distance edits: the player's, never touched here
#
# Double click, Maya's "Start game" and the command line all use this folder, so there is one set of
# settings and saves. Players get a package instead (tools\package.ps1).
#
#   -Data FOLDER   the first time: start with a copy of this data folder
#   -Track         take the repository's tracks\rally_japan.srts although the game has another one
#                  (the game's is kept as rally_japan.srts.bak)
#   -To FOLDER     another place than game\

param([string]$To, [string]$Data, [switch]$Track)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')
# (folders given are the caller's, from where the script was started)
if ($To) { $To = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($To) }
if ($Data) { $Data = (Resolve-Path $Data).ProviderPath }
Set-Location $root
if (-not $To) {
    # a worktree is deleted with its branch, and git says nothing of an ignored folder in it
    if (Test-Path -PathType Leaf (Join-Path $root '.git')) {
        throw 'this is a worktree: the saves in its game\ would be deleted with it. Use tools\game.ps1 of the main checkout, or say where with -To'
    }
    $To = Join-Path $root 'game'
}

Invoke-Build @('-p', 'screamer')
Invoke-Build @('-p', 'srtool')
$built = Join-Path $root "target\$target\release"
New-Item -ItemType Directory -Force $To, (Join-Path $To 'tracks') | Out-Null

# a running program cannot be replaced, but renamed: it goes on, the next start is the new one
$exe = Join-Path $To 'ScreamerRally.exe'
$old = "$exe.old"
if (Test-Path $old) { Remove-Item -Force $old -ErrorAction SilentlyContinue }
if (Test-Path $exe) {
    try { Copy-Item -Force "$built\ScreamerRally.exe" $exe }
    catch {
        Move-Item -Force $exe $old
        Copy-Item "$built\ScreamerRally.exe" $exe
        Write-Host 'the game is running: the new version is used from its next start'
    }
} else { Copy-Item "$built\ScreamerRally.exe" $exe }

$ours = Join-Path $root 'tracks\rally_japan.srts'
$theirs = Join-Path $To 'tracks\rally_japan.srts'
$newer = if (Test-Path $theirs) { Compare-Track $ours $theirs } else { 'repository' }
if ($newer -in 'game', 'both' -and -not $Track) {
    Write-Host 'Rally Japan: the game keeps the version saved from Maya (the repository has another one; -Track takes that)'
} else {
    if ($newer -ne 'same') {
        if (Test-Path $theirs) {
            Copy-Item -Force $theirs "$theirs.bak"
            Write-Host "Rally Japan: the repository's version (the game's was kept as rally_japan.srts.bak)"
        }
        Copy-Item -Force $ours $theirs
    }
    Set-TrackBase $ours $theirs
}
# its music, the laps the opponents practised on every track that has new drivers, and the view
# distance edits of the original tracks (data\visibility, the player's own, go before them)
Copy-Item -Force (Join-Path $root 'tracks\rally_japan.opus'), (Join-Path $root 'tracks\*.laps'), (Join-Path $root 'tracks\*.vis') (Join-Path $To 'tracks')
# the program where it was built saves there too, when it was started with the track editor
$other = Join-Path $built 'tracks\rally_japan.srts'
if ((Test-Path $other) -and -not (Test-SameFile $other $theirs)) {
    Write-Host "another Rally Japan is in ${other}: if it was saved from Maya, copy it over $theirs"
}

$pak = Join-Path $To 'crt-shaders.pak'
if (-not (Test-Path $pak)) { New-CrtLibrary "$built\srtool.exe" $pak }

$own = Join-Path $To 'data'
if (Test-Path $own) {
    if ($Data) { Write-Host "$own is there already: $Data is not copied" }
} elseif ($Data) {
    Copy-Item -Recurse $Data $own
    Write-Host "settings and saves copied from $Data"
} else {
    Write-Host "$own does not exist yet: the game starts with new settings and saves. To take over older ones, run this again with -Data FOLDER before the first start"
}
Write-Host "the game: $exe"
