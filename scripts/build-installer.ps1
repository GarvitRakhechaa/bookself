# Bookself - build the Windows installer
#
#   powershell -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
#
# Windows PowerShell 5.1 is enough: PowerShell 7 (pwsh) is not required.
#
# With Inno Setup 6.3+ installed this produces dist\Bookself-<version>-setup.exe: a
# per-user installer (no admin prompt) that puts the program under
# %LOCALAPPDATA%\Programs\Bookself and leaves the books in %APPDATA%\Bookself alone.
#
# Without Inno Setup it still builds the release binary and tells you how to get one,
# so a plain `cargo build --release` is never blocked by packaging.
#
# CI passes -SkipBuild -TargetDir target\<triple>\release, because the release workflow
# has already built the binary for that target.

param(
    [switch]$SkipBuild,
    [string]$TargetDir = "target\release"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Section($text) { Write-Host "`n== $text" -ForegroundColor Cyan }
function Ok($text)      { Write-Host "   [ok]   $text" -ForegroundColor Green }
function Warn($text)    { Write-Host "   [warn] $text" -ForegroundColor Yellow }

# ---------------------------------------------------------------- version and build
Section "Version"
$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Ok "Bookself $version"

Section "Release build"
if ($SkipBuild) {
    Warn "skipped (-SkipBuild)"
} else {
    cargo build --release -p bookself-app --features gui --bin bookself
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}

$exe = Join-Path $root (Join-Path $TargetDir "bookself.exe")
if (-not (Test-Path $exe)) { throw "missing $exe - build it first, or pass -TargetDir" }
Ok ("{0} ({1:N0} KB)" -f $exe, ((Get-Item $exe).Length / 1KB))

# ---------------------------------------------------------------- Inno Setup
Section "Inno Setup"
$candidates = @(
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
)
$iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

if (-not $iscc) {
    Warn "Inno Setup 6 not found - the release binary is ready at:"
    Warn "  $exe"
    Warn "For the installer:  winget install JRSoftware.InnoSetup   then run this script again"
    exit 0
}
Ok $iscc

# ---------------------------------------------------------------- compile the installer
Section "Installer"
New-Item -ItemType Directory -Force -Path "dist" | Out-Null
& $iscc "/DAppVersion=$version" "/DExePath=$exe" "installer\bookself.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed (exit $LASTEXITCODE)" }

Get-ChildItem "dist\Bookself-*-setup.exe" | ForEach-Object {
    Ok ("{0}  ({1:N1} MB)" -f $_.Name, ($_.Length / 1MB))
}

Write-Host "`nDone. The installer asks for no admin rights and keeps user data on uninstall." `
    -ForegroundColor Green
