# Compile PacketBoss, stop the running copy, refresh dist/, then relaunch.
# Compile happens first so mid-match downtime stays short.
$ErrorActionPreference = 'Stop'

$desktop = $PSScriptRoot
$repo = Split-Path -Parent $desktop
$distExe = Join-Path $repo 'dist\PacketBoss.exe'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not [IO.File]::Exists($cargo)) {
    $cargo = 'cargo'
}

function Stop-PacketBoss {
    $procs = @(Get-Process -Name 'PacketBoss' -ErrorAction SilentlyContinue)
    if ($procs.Count -eq 0) {
        return
    }
    Write-Host "Stopping $($procs.Count) PacketBoss process(es)…"
    foreach ($proc in $procs) {
        try {
            $proc.CloseMainWindow() | Out-Null
        } catch {
            # Some instances have no main window.
        }
    }
    $deadline = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $deadline) {
        if (-not (Get-Process -Name 'PacketBoss' -ErrorAction SilentlyContinue)) {
            break
        }
        Start-Sleep -Milliseconds 250
    }
    Get-Process -Name 'PacketBoss' -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Host "Force-stopping PID $($_.Id)…"
        Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 400
}

Write-Host 'Compiling PacketBoss (release)…'
& $cargo build --release --locked --manifest-path (Join-Path $desktop 'Cargo.toml')
if ($LASTEXITCODE -ne 0) {
    throw "PacketBoss build failed with exit code $LASTEXITCODE."
}

Stop-PacketBoss

Write-Host 'Installing dist/PacketBoss.exe…'
& (Join-Path $desktop 'build-windows.ps1')
if (-not [IO.File]::Exists($distExe)) {
    throw "Missing build output at $distExe"
}

Write-Host "Starting $distExe…"
Start-Process -FilePath $distExe
Write-Host 'PacketBoss restarted.'
