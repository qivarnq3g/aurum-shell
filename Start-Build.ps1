$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$isoPath = Join-Path $root 'iso\Windows11_26H2_x64_en-us.iso'
$peDir = Join-Path $root 'PhoenixPE'
$projFile = Join-Path $peDir 'Projects\PhoenixPE\script.project'
$srcScript = Join-Path $peDir 'Projects\PhoenixPE\100-ConfigSource.script'

$img = Get-DiskImage -ImagePath $isoPath -ErrorAction SilentlyContinue
if (-not $img -or -not $img.Attached) {
    $img = Mount-DiskImage -ImagePath $isoPath -PassThru
}
$drvLetter = ($img | Get-Volume).DriveLetter
if (-not $drvLetter) {
    throw 'Failed to determine mounted ISO drive letter.'
}
$drv = "${drvLetter}:"

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$projText = [System.IO.File]::ReadAllText($projFile)
if ($projText -notmatch "(?m)^%SourceDir%=$drv$") {
    $projText = $projText -replace '(?m)^%SourceDir%=.*$', "%SourceDir%=$drv"
    $projText = $projText -replace '(?m)^%SourceBaseWim%=.*$', "%SourceBaseWim%=$drv\Sources\Boot.wim"
    $projText = $projText -replace '(?m)^%SourceInstallWim%=.*$', "%SourceInstallWim%=$drv\Sources\Install.wim"
    [System.IO.File]::WriteAllText($projFile, $projText, $utf8NoBom)
}

$srcText = [System.IO.File]::ReadAllText($srcScript)
if ($srcText -notmatch "(?m)^fb_SrcPath=$drv\\,") {
    $srcText = $srcText -replace '(?m)^fb_SrcPath=[^,]*,', "fb_SrcPath=$drv\,"
    [System.IO.File]::WriteAllText($srcScript, $srcText, $utf8NoBom)
}

New-Item -ItemType Directory -Force -Path (Join-Path $root 'out') | Out-Null
Start-Process -FilePath (Join-Path $peDir 'PEBakeryLauncher.exe') -WorkingDirectory $peDir
