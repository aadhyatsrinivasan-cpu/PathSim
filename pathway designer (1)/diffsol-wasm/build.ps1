param(
    [string]$TargetDirectory = (Join-Path $env:LOCALAPPDATA "PathwayDesigner\diffsol-target")
)

$ErrorActionPreference = "Stop"
$manifest = Join-Path $PSScriptRoot "Cargo.toml"
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path $manifest --target-dir $TargetDirectory
if ($LASTEXITCODE -ne 0) { throw "Diffsol WASM build failed." }

$app = Split-Path $PSScriptRoot -Parent
Copy-Item (Join-Path $TargetDirectory "wasm32-unknown-unknown\release\pathway_diffsol.wasm") (Join-Path $app "diffsol.wasm")

$metadata = cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw "Could not read Diffsol dependency licenses." }
$packages = ($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -ne "pathway-diffsol" } | Sort-Object name
$notices = foreach ($package in $packages) {
    "$($package.name) $($package.version)"
    "License: $($package.license)"
    "Source: https://crates.io/crates/$($package.name)/$($package.version)"
    $files = Get-ChildItem (Split-Path $package.manifest_path -Parent) -File | Where-Object { $_.Name -match "^(LICENSE|LICENCE|COPYING|NOTICE)" }
    foreach ($file in $files) {
        "--- $($file.Name) ---"
        Get-Content $file.FullName -Raw
    }
    ""
}
$notices | Set-Content (Join-Path $app "diffsol-licenses.txt") -Encoding UTF8
Write-Output "Built diffsol.wasm and diffsol-licenses.txt."
