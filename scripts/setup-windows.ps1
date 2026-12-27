# Bookself - Windows setup with preflight checks
#
#   powershell -ExecutionPolicy Bypass -File .\scripts\setup-windows.ps1
#
# Checks what is missing and tells you exactly what to install.
# Add -Install to let the script install Rust (rustup) and the Rust components for you.
# Visual Studio Build Tools (the C++ linker) is a large download, so the script
# reports it and links you to the installer rather than silently pulling 2-4 GB.

param(
    [switch]$Install
)

$ErrorActionPreference = "Stop"
$script:missing = @()

function Section($text) { Write-Host "`n== $text" -ForegroundColor Cyan }
function Ok($text)       { Write-Host "   [ok]   $text" -ForegroundColor Green }
function Warn($text)     { Write-Host "   [warn] $text" -ForegroundColor Yellow }
function Fail($text)     { Write-Host "   [miss] $text" -ForegroundColor Red }

function Has-Command($name) {
    return [bool](Get-Command $name -ErrorAction SilentlyContinue)
}

Write-Host "Bookself developer setup (Windows)" -ForegroundColor White
Write-Host "Target: build and run the desktop app from source.`n"

# ---------------------------------------------------------------- 1. Rust toolchain
Section "Rust toolchain"
if (Has-Command cargo) {
    $cargoVersion = (cargo --version) -replace "`n", ""
    Ok "$cargoVersion"
} else {
    Fail "Rust not found (cargo missing)"
    $script:missing += "rust"
    if ($Install) {
        Write-Host "   Installing rustup via winget..." -ForegroundColor Yellow
        if (Has-Command winget) {
            winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
            Warn "Close and reopen this terminal, then run this script again."
        } else {
            Warn "winget not available. Install from https://rustup.rs/ and re-run."
        }
    }
}

# ---------------------------------------------------------------- 2. Linker (MSVC)
Section "C++ build tools (needed to link on Windows)"
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvcPath = $null
if (Test-Path $vswhere) {
    $msvcPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
}
if ($msvcPath) {
    Ok "Visual Studio Build Tools detected"
} elseif (Has-Command cl) {
    Ok "cl.exe on PATH"
} else {
    Fail "MSVC C++ tools not found - Rust cannot link on Windows without them"
    $script:missing += "msvc"
    Write-Host "   Install: https://visualstudio.microsoft.com/visual-cpp-build-tools/" -ForegroundColor Yellow
    Write-Host "   In the installer tick: 'Desktop development with C++' (C++ build tools + Windows SDK)" -ForegroundColor Yellow
    Write-Host "   Size: roughly 2-4 GB. One-time download." -ForegroundColor Yellow
}

# ---------------------------------------------------------------- 3. Components
Section "Rust components"
if (Has-Command rustup) {
    foreach ($component in @("rustfmt", "clippy")) {
        $installed = (rustup component list --installed 2>$null) -join "`n"
        if ($installed -match $component) {
            Ok "$component installed"
        } else {
            Fail "$component missing"
            if ($Install) {
                rustup component add $component
                Ok "$component added"
            } else {
                Write-Host "   Run: rustup component add $component" -ForegroundColor Yellow
            }
        }
    }
    $toolchain = (Get-Content (Join-Path $PSScriptRoot "..\rust-toolchain.toml") -ErrorAction SilentlyContinue) -match 'channel'
    if ($toolchain) {
        Ok "toolchain pinned by rust-toolchain.toml (installed automatically on first build)"
    }
} else {
    Warn "rustup not found - skipping component check"
}

# ---------------------------------------------------------------- 4. WebView2 (future UI)
Section "WebView2 runtime (only needed if the UI moves to a webview)"
$webview = Get-ItemProperty -Path "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F1E7E9A4-B1A4-4E34-BB7B-0F8C3F1B0A1B}" -ErrorAction SilentlyContinue
$edge = Get-ItemProperty -Path "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{56EB18F8-B008-4CBD-B6D2-8C97FE7E9062}" -ErrorAction SilentlyContinue
if ($webview -or $edge) {
    Ok "Edge WebView2 present (Windows 10/11 ships it)"
} else {
    Warn "WebView2 not detected - not needed for the egui UI, required only for a Tauri build"
}

# ---------------------------------------------------------------- 5. Git
Section "Git"
if (Has-Command git) {
    Ok ((git --version) -replace "`n", "")
} else {
    Fail "git not found - install from https://git-scm.com/download/win"
    $script:missing += "git"
}

# ---------------------------------------------------------------- summary
Section "Summary"
if ($script:missing.Count -eq 0) {
    Write-Host "Everything needed is installed." -ForegroundColor Green
} else {
    Write-Host ("Still missing: " + ($script:missing -join ", ")) -ForegroundColor Yellow
    Write-Host "Install the items above, then run this script again." -ForegroundColor Yellow
}

Write-Host @"

Next commands (run from the repo root):

    cargo test                 # engine tests (fast, no UI)
    cargo run -p bookself-app  # launch the desktop app (Phase 2)
    .\scripts\test.ps1         # fmt + clippy + tests, exactly what CI runs

Your books will live in:
    $env:APPDATA\Bookself\books.db
"@ -ForegroundColor White
