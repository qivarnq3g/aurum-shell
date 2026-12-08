param(
    [int]$RamMB = 1536,
    [int]$Cores = 4,
    [switch]$Clean
)

$ErrorActionPreference = 'Stop'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    $pass = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath, '-RamMB', $RamMB, '-Cores', $Cores)
    if ($Clean) { $pass += '-Clean' }
    try {
        Start-Process powershell -Verb RunAs -ArgumentList $pass
    } catch {
        Write-Host "Khong the mo PowerShell voi quyen quan tri: $($_.Exception.Message)" -ForegroundColor Red
        exit 1
    }
    exit 0
}

$root = $PSScriptRoot
$vmName = 'Win11PE-Rescue-Test'
$iso = Join-Path $root 'out\Win11PE_Rescue_x64.iso'
$vmPath = Join-Path $root 'hyperv-tmp'
$log = Join-Path $root 'out\hyperv-test.log'

New-Item -ItemType Directory -Force -Path (Split-Path $log -Parent) | Out-Null
Set-Content -Path $log -Value "=== $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') ===" -Encoding UTF8

function Write-Step([string]$msg) {
    $line = "[$(Get-Date -Format 'HH:mm:ss')] $msg"
    Add-Content -Path $log -Value $line -Encoding UTF8
    Write-Host $line
}

try {
    $os = Get-CimInstance Win32_OperatingSystem
    $freeRam = [math]::Round($os.FreePhysicalMemory / 1024)
    $freeVirt = [math]::Round($os.FreeVirtualMemory / 1024)
    Write-Step "Host FreeRAM=${freeRam}MB FreeVirt=${freeVirt}MB TargetStartupRAM=${RamMB}MB Cores=${Cores}"

    $existing = Get-VM -Name $vmName -ErrorAction SilentlyContinue
    if ($Clean) {
        if ($existing) {
            if ($existing.State -ne 'Off') { Stop-VM -Name $vmName -TurnOff -Force }
            Remove-VM -Name $vmName -Force
        }
        if (Test-Path $vmPath) { Remove-Item $vmPath -Recurse -Force }
        Write-Step "Cleaned up Hyper-V test VM '$vmName'."
        Start-Sleep -Seconds 1
        exit 0
    }

    if ($existing) {
        Write-Step "Removing existing VM '$vmName'..."
        if ($existing.State -ne 'Off') { Stop-VM -Name $vmName -TurnOff -Force }
        Remove-VM -Name $vmName -Force
    }
    $isoNew = Join-Path $root 'out\Win11PE_Rescue_x64.new.iso'
    if (Test-Path $isoNew) {
        Write-Step "Updating ISO from staged build..."
        Start-Sleep -Milliseconds 400
        if (Test-Path $iso) { Remove-Item $iso -Force }
        Move-Item -Path $isoNew -Destination $iso -Force
    }
    if (-not (Test-Path $iso)) { throw "ISO not found: $iso" }
    $vmDir = Join-Path $vmPath $vmName
    if (Test-Path $vmDir) { Remove-Item $vmDir -Recurse -Force -ErrorAction SilentlyContinue }

    New-Item -ItemType Directory -Force -Path $vmPath | Out-Null
    $startupBytes = [int64]$RamMB * 1MB
    $minBytes = [math]::Min([int64]1024MB, $startupBytes)
    $maxBytes = [math]::Max([int64]3072MB, $startupBytes)

    Write-Step "Creating VM '$vmName'..."
    New-VM -Name $vmName -Generation 2 -MemoryStartupBytes $startupBytes -NoVHD -Path $vmPath | Out-Null
    Set-VM -Name $vmName -ProcessorCount $Cores -AutomaticCheckpointsEnabled $false
    Set-VMMemory -VMName $vmName -DynamicMemoryEnabled $true -StartupBytes $startupBytes -MinimumBytes $minBytes -MaximumBytes $maxBytes -Buffer 20
    $dvd = Add-VMDvdDrive -VMName $vmName -Path $iso -Passthru
    Set-VMFirmware -VMName $vmName -EnableSecureBoot Off -FirstBootDevice $dvd

    try {
        $sw = Get-VMSwitch -ErrorAction SilentlyContinue | Where-Object { $_.Name -eq 'Default Switch' } | Select-Object -First 1
        if ($sw) {
            Connect-VMNetworkAdapter -VMName $vmName -SwitchName $sw.Name
            Write-Step "Connected network switch '$($sw.Name)'."
        }
    } catch {
        Write-Step "Warning: could not connect network switch: $($_.Exception.Message)"
    }

    Write-Step "Starting VM '$vmName' with ${RamMB}MB startup RAM (Dynamic up to $([math]::Round($maxBytes / 1MB))MB)..."
    try {
        Start-VM -Name $vmName
    } catch {
        $firstErr = $_.Exception.Message
        Write-Step "Start-VM with ${RamMB}MB failed: $firstErr"
        if ($RamMB -gt 1280) {
            Write-Step "Retrying with 1280MB startup RAM..."
            Set-VMMemory -VMName $vmName -DynamicMemoryEnabled $true -StartupBytes 1280MB -MinimumBytes 1024MB -MaximumBytes $maxBytes -Buffer 20
            Start-VM -Name $vmName
        } else {
            throw
        }
    }

    $vmConnect = Join-Path $env:SystemRoot 'System32\vmconnect.exe'
    Write-Step "Launching $vmConnect..."
    Start-Process -FilePath $vmConnect -ArgumentList @('localhost', $vmName)
    Write-Step "VM '$vmName' is running."
    Start-Sleep -Seconds 1
} catch {
    Write-Step "ERROR: $($_.Exception.Message)"
    if ($_.ScriptStackTrace) { Add-Content -Path $log -Value $_.ScriptStackTrace -Encoding UTF8 }
    Write-Host ""
    Write-Host "LOI: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "Log chi tiet: $log" -ForegroundColor Yellow
    Read-Host "Nhan Enter de dong cua so nay"
    exit 1
}
