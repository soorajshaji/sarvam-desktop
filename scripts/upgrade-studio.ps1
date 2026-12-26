# Move Desktop to another Sarvam Studio release, in one step:
# the Rust crate tag, the npm package, studio.version and the server binaries.
#   ./scripts/upgrade-studio.ps1 0.2.0
# Read Studio's CHANGELOG.md "Upgrading" notes for that version first.
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (Test-Path .local-links) { throw 'Unlink first: ./scripts/link-local.ps1 -Unlink' }

$toml = Get-Content Cargo.toml -Raw
$toml = [regex]::Replace($toml, '(sarvam-studio", tag = )"v[^"]+"', "`${1}""v$Version""")
Set-Content Cargo.toml $toml -NoNewline
$pkg = Get-Content package.json -Raw
$pkg = [regex]::Replace($pkg, 'sarvam-studio/releases/download/v[^/]+/sarvam-studio-[^"]+\.tgz', "sarvam-studio/releases/download/v$Version/sarvam-studio-$Version.tgz")
Set-Content package.json $pkg -NoNewline
Set-Content studio.version $Version

cargo update -p sarvam-studio-tauri
if ($LASTEXITCODE) { throw "cargo update failed. Does https://github.com/soorajshaji/sarvam-studio have the tag v$Version?" }
# Studio and Desktop must share one sarvam-sdk, or the build has two copies.
$sdks = (Select-String -Path Cargo.lock -Pattern '^name = "sarvam-sdk"').Count
if ($sdks -gt 1) {
    throw "Studio v$Version uses another sarvam-sdk tag than Cargo.toml. Set the sarvam-sdk tags in Cargo.toml to the one in Studio's Cargo.toml, then run this again."
}

pnpm install
if ($LASTEXITCODE) { throw 'pnpm install failed.' }
pwsh -NoProfile -File scripts/fetch-studio.ps1
if ($LASTEXITCODE) { throw 'fetching the Studio server failed' }
cargo check --workspace --all-targets
if ($LASTEXITCODE) { throw "Studio v$Version needs code changes here; see its CHANGELOG.md." }
"Now on Studio v$Version. Run the tests, then commit Cargo.toml, Cargo.lock, package.json, pnpm-lock.yaml and studio.version."
