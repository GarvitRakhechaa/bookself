# Bookself - run everything CI runs, in the same order.
#
#   powershell -ExecutionPolicy Bypass -File .\scripts\test.ps1
#   .\scripts\test.ps1 -Quick     # skip clippy (faster inner loop)

param(
    [switch]$Quick
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

function Step($name, $block) {
    Write-Host "`n== $name" -ForegroundColor Cyan
    & $block
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $name" -ForegroundColor Red
        Pop-Location
        exit $LASTEXITCODE
    }
}

try {
    if (-not $Quick) {
        Step "cargo fmt --check" { cargo fmt --all -- --check }
        Step "cargo clippy" { cargo clippy --all-targets --all-features -- -D warnings }
    }
    Step "cargo test" { cargo test --all-features }
    Step "cargo test --doc" { cargo test --doc }

    Write-Host "`nAll checks passed." -ForegroundColor Green
    Write-Host "Next: git add -A ; git commit -m `"feat(core): ...`"" -ForegroundColor White
}
finally {
    Pop-Location
}
