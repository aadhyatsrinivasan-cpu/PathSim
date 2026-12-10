param(
    [string]$TargetDirectory = (Join-Path $env:LOCALAPPDATA "PathwayDesigner\egui-target"),
    [string]$WasmBindgen = "wasm-bindgen"
)
$ErrorActionPreference = "Stop"
$manifest = Join-Path $PSScriptRoot "Cargo.toml"
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path $manifest --target-dir $TargetDirectory
if ($LASTEXITCODE -ne 0) { throw "egui build failed." }
$app = Split-Path $PSScriptRoot -Parent
& $WasmBindgen (Join-Path $TargetDirectory "wasm32-unknown-unknown\release\pathway_egui.wasm") --target web --out-dir (Join-Path $app "egui") --out-name pathway_egui --no-typescript
if ($LASTEXITCODE -ne 0) { throw "wasm-bindgen failed. Use wasm-bindgen-cli 0.2.130." }
$metadata = cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw "Cannot read dependency license metadata." }
$packages = ($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -ne "pathway-egui" } | Sort-Object name
$notices = foreach ($package in $packages) {
    "$($package.name) $($package.version)"
    "License: $($package.license)"
    "Source: https://crates.io/crates/$($package.name)/$($package.version)"
    $files = Get-ChildItem (Split-Path $package.manifest_path -Parent) -File | Where-Object { $_.Name -match "^(LICENSE|LICENCE|COPYING|NOTICE)" }
    foreach ($file in $files) { "--- $($file.Name) ---"; Get-Content $file.FullName -Raw }
    ""
}
$notices | Set-Content (Join-Path $app "egui-licenses.txt") -Encoding UTF8
Write-Output "Built the browser egui app and dependency notices."
