# Build Desktop against local checkouts of Studio and the SDK, to change them together.
#   ./scripts/link-local.ps1                     # ../sarvam-studio and ../sarvam-sdk
#   ./scripts/link-local.ps1 -Unlink             # back to the releases pinned in Cargo.toml and package.json
#
# Rust: writes .cargo/config.toml (git-ignored) with [patch] entries.
# UI: builds and packs ../sarvam-studio's package exactly as a release does, and points package.json at
#     that file. -Unlink restores package.json and pnpm-lock.yaml from git, so don't commit while linked;
#     scripts/release.ps1 and upgrade-studio.ps1 refuse to run until you unlink.
param([string]$Studio = '../sarvam-studio', [string]$Sdk = '../sarvam-sdk', [switch]$Unlink)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

if ($Unlink) {
    Remove-Item .cargo/config.toml, .local-links -ErrorAction SilentlyContinue
    git restore package.json pnpm-lock.yaml 2>$null
    cargo update -p sarvam-studio-tauri -p sarvam-sdk -p sarvam-agent-kit -p sarvam-mock
    pnpm install
    pwsh -NoProfile -File scripts/fetch-studio.ps1
    if ($LASTEXITCODE) { throw 'fetching the Studio server failed' }
    'Using the pinned releases again. ../sarvam-studio is still linked to the local SDK; run its scripts/link-local.ps1 -Unlink when you are done there.'
    return
}

$studioDir = (Resolve-Path $Studio).Path.Replace('\', '/')
$sdkDir = (Resolve-Path $Sdk).Path.Replace('\', '/')
if (-not (Test-Path "$studioDir/crates/sarvam-studio-tauri/Cargo.toml")) { throw "$studioDir is not a sarvam-studio checkout" }
if (-not (Test-Path "$sdkDir/crates/sarvam-sdk/Cargo.toml")) { throw "$sdkDir is not a sarvam-sdk checkout" }

New-Item -ItemType Directory -Force .cargo | Out-Null
@"
# Written by scripts/link-local.ps1. Remove with: ./scripts/link-local.ps1 -Unlink
[patch."https://github.com/soorajshaji/sarvam-studio"]
sarvam-studio-tauri = { path = "$studioDir/crates/sarvam-studio-tauri" }
[patch."https://github.com/soorajshaji/sarvam-sdk"]
sarvam-sdk = { path = "$sdkDir/crates/sarvam-sdk" }
sarvam-agent-kit = { path = "$sdkDir/crates/sarvam-agent-kit" }
sarvam-mock = { path = "$sdkDir/crates/dev/sarvam-mock" }
"@ | Set-Content .cargo/config.toml
# Studio itself must use the same local SDK. (Separate processes, so their Set-Location doesn't move this script.)
pwsh -NoProfile -File "$studioDir/scripts/link-local.ps1" -Sdk $sdkDir
if ($LASTEXITCODE) { throw 'linking Studio to the SDK failed' }

# The npm package, packed as a release packs it.
Push-Location "$studioDir/packages/studio-ui"
pnpm build
if ($LASTEXITCODE) { Pop-Location; throw 'building the Studio package failed' }
New-Item -ItemType Directory -Force "$studioDir/release" | Out-Null
Remove-Item "$studioDir/release/sarvam-studio-*.tgz" -ErrorAction SilentlyContinue
pnpm pack --pack-destination "$studioDir/release"
Pop-Location
$tgz = (Get-ChildItem "$studioDir/release/sarvam-studio-*.tgz" | Select-Object -First 1).FullName.Replace('\', '/')
$pkg = Get-Content package.json -Raw
Set-Content package.json ([regex]::Replace($pkg, '"sarvam-studio":\s*"[^"]+"', """sarvam-studio"": ""file:$tgz""")) -NoNewline
Set-Content .local-links "studio=$studioDir`nsdk=$sdkDir"
pnpm install --no-frozen-lockfile
if ($LASTEXITCODE) { throw 'pnpm install failed' }

pwsh -NoProfile -File scripts/fetch-studio.ps1 -FromLocal $studioDir

if ($LASTEXITCODE) { throw 'fetching the Studio server failed' }
"Linked to $studioDir and $sdkDir. Unlink with: ./scripts/link-local.ps1 -Unlink"
