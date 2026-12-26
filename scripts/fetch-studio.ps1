# Put the sarvam-studio server where the Desktop build expects it:
#   src-tauri/binaries/sarvam-studio-<target-triple>[.exe]   (Tauri sidecar)
#   dist-linux/sarvam-studio-linux-amd64, -arm64             (for container exports)
#
#   ./scripts/fetch-studio.ps1                       # the release in studio.version, checked against SHA256SUMS
#   ./scripts/fetch-studio.ps1 -FromLocal ../sarvam-studio   # build it from a local checkout instead
param([string]$FromLocal, [switch]$SkipLinux)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Get-Content studio.version -Raw).Trim()
$triple = (rustc -vV | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
$ext = if ($IsWindows -or $env:OS -eq 'Windows_NT') { '.exe' } else { '' }
$sidecar = Join-Path $root "src-tauri/binaries/sarvam-studio-$triple$ext"
$linuxDir = Join-Path $root 'dist-linux'
New-Item -ItemType Directory -Force (Split-Path $sidecar), $linuxDir | Out-Null

if ($FromLocal) {
    $src = (Resolve-Path $FromLocal).Path
    # A separate process, so its Set-Location doesn't move this script.
    pwsh -NoProfile -File "$src/scripts/build-sidecar.ps1"
    if ($LASTEXITCODE) { throw "building the server in $src failed" }
    Copy-Item "$src/target/release/sarvam-studio$ext" $sidecar -Force
    $linux = Get-ChildItem "$src/dist-linux/sarvam-studio-linux-*" -ErrorAction SilentlyContinue
    $linux | Copy-Item -Destination $linuxDir -Force
    "Server built from $src -> $sidecar"
    if (-not $linux) { 'No Linux servers in that checkout (scripts/build-linux.ps1 there); exports will skip container images.' }
    return
}

$base = "https://github.com/soorajshaji/sarvam-studio/releases/download/v$version"
$tmp = Join-Path ([IO.Path]::GetTempPath()) "sarvam-studio-$version"
New-Item -ItemType Directory -Force $tmp | Out-Null
$ProgressPreference = 'SilentlyContinue'
function Get-Asset([string]$name) {
    $out = Join-Path $tmp $name
    try { Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile $out } catch { throw "Couldn't download $name from Studio v$version ($base). Is that release published?" }
    $out
}
$sums = @{}
foreach ($line in Get-Content (Get-Asset 'SHA256SUMS')) {
    if ($line -match '^([0-9a-f]{64})\s+\*?(.+)$') { $sums[$Matches[2].Trim()] = $Matches[1] }
}
function Get-Checked([string]$name, [string]$dest) {
    if (-not $sums.ContainsKey($name)) { throw "$name is not in SHA256SUMS of Studio v$version" }
    $file = Get-Asset $name
    $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne $sums[$name]) { throw "$name does not match SHA256SUMS; not using it." }
    Move-Item $file $dest -Force
    "  $name ok"
}

"Studio v$version from $base"
Get-Checked "sarvam-studio-$triple$ext" $sidecar
if (-not $SkipLinux) {
    foreach ($a in 'amd64', 'arm64') { Get-Checked "sarvam-studio-linux-$a" (Join-Path $linuxDir "sarvam-studio-linux-$a") }
}
Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
