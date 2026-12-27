$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (Test-Path "$root\.cargo\bin") {
    $env:PATH = "$root\.cargo\bin;$env:PATH"
}
Set-Location $root
npm.cmd run build
if ($LASTEXITCODE -ne 0) { throw "Frontend build failed ($LASTEXITCODE)" }
cargo build --locked --release --features custom-protocol --manifest-path "$root\src-tauri\Cargo.toml"
if ($LASTEXITCODE -ne 0) { throw "Rust build failed ($LASTEXITCODE)" }

$releaseDir = "$root\src-tauri\target\release"
Write-Host "Built standalone release binary at: $releaseDir\lrc-studio.exe" -ForegroundColor Green
if (Test-Path "$releaseDir\WebView2Loader.dll") {
    Write-Host "Note (windows-gnu): Copy WebView2Loader.dll alongside lrc-studio.exe:" -ForegroundColor Yellow
    Write-Host "  $releaseDir\WebView2Loader.dll" -ForegroundColor Yellow
}
