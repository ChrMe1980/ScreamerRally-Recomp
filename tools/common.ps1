# What tools\game.ps1 and tools\package.ps1 share (dot-sourced by them).

$root = Split-Path -Parent $PSScriptRoot
$target = 'i686-pc-windows-msvc'

# The version in Cargo.toml.
function Get-GameVersion {
    (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}

# cargo build --release with these arguments; stops the script when it fails.
function Invoke-Build([string[]]$Arguments) {
    cargo build --release --target $target @Arguments
    if ($LASTEXITCODE -ne 0) { throw "build failed: cargo build $Arguments" }
}

# The CRT shader library (crt-shaders.pak), generated from a ShaderGlass checkout
# (https://github.com/mausimus/ShaderGlass; its generated headers hold the RetroArch shaders as
# precompiled DXBC): $env:SHADERGLASS, or work\thirdparty\ShaderGlass in the main checkout. It is
# not in the repository (large, third-party). Without a checkout there is no library, and the CRT
# tab says so.
function New-CrtLibrary([string]$Srtool, [string]$Out) {
    $places = @($env:SHADERGLASS, (Join-Path $root 'work\thirdparty\ShaderGlass'))
    # a worktree: the checkout is in the main working tree's work folder
    # (sources without git, or no git: Windows PowerShell takes its message for an error)
    $ErrorActionPreference = 'Continue'
    $git = try { git rev-parse --path-format=absolute --git-common-dir 2>$null } catch { }
    $ErrorActionPreference = 'Stop'
    if ($git) { $places += Join-Path (Split-Path -Parent $git) 'work\thirdparty\ShaderGlass' }
    $sg = $places | Where-Object { $_ -and (Test-Path (Join-Path $_ 'ShaderGlass\Shaders\RetroArch.h')) } | Select-Object -First 1
    if (-not $sg) {
        Write-Warning 'no ShaderGlass checkout (set SHADERGLASS): no CRT shader library'
        return
    }
    # RetroArch's crt category alone (108 presets, about 9 MB; the whole library is 70 MB)
    & $Srtool crt-pack $sg $Out crt
    if ($LASTEXITCODE -ne 0) { throw 'crt-pack failed' }
}

function Test-SameFile([string]$A, [string]$B) {
    (Test-Path $A) -and (Test-Path $B) -and ((Get-FileHash $A).Hash -eq (Get-FileHash $B).Hash)
}

# Rally Japan is in two places: the repository (tracks\) and the game's folder, where "Save to game"
# in Maya writes it. <the game's file>.base holds the hash of the last version both had, which tells
# who has the newer one: 'same', 'repository', 'game', or 'both' when each has another one since.
function Compare-Track([string]$Ours, [string]$Theirs) {
    if (Test-SameFile $Ours $Theirs) { return 'same' }
    $base = if (Test-Path "$Theirs.base") { Get-Content "$Theirs.base" -TotalCount 1 }
    if ($base -eq (Get-FileHash $Theirs).Hash) { return 'repository' }
    if ($base -eq (Get-FileHash $Ours).Hash) { return 'game' }
    'both'
}

function Set-TrackBase([string]$Ours, [string]$Theirs) {
    (Get-FileHash $Ours).Hash | Set-Content -Encoding ascii "$Theirs.base"
}
