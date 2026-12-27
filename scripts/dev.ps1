$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (Test-Path "$root\.cargo\bin") {
    $env:PATH = "$root\.cargo\bin;$env:PATH"
}
Set-Location $root
& "$root\node_modules\.bin\tauri.cmd" dev
if ($LASTEXITCODE -ne 0) { throw "Tauri dev failed ($LASTEXITCODE)" }
