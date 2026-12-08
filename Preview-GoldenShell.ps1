$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$exe = Join-Path $root 'golden-shell\target\release\golden-shell.exe'
$wall = Join-Path $root 'assets\golden-gate-wallpaper.jpg'
if (-not (Test-Path $exe)) {
    throw "GoldenShell binary not found: $exe"
}
Start-Process -FilePath $exe -ArgumentList @('--preview', '--wallpaper', $wall)
