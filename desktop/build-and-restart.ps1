# Bump alpha version, commit + push, compile, stop the running copy, refresh dist/, relaunch.
# Compile happens before stop so mid-match downtime stays short.
param(
    [switch]$SkipGit,
    [switch]$NoBump
)

$ErrorActionPreference = 'Stop'

$desktop = $PSScriptRoot
$repo = Split-Path -Parent $desktop
$manifest = Join-Path $desktop 'Cargo.toml'
$lockfile = Join-Path $desktop 'Cargo.lock'
$distExe = Join-Path $repo 'dist\PacketBoss.exe'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not [IO.File]::Exists($cargo)) {
    $cargo = 'cargo'
}

# Pull MSVC tools into this process when link.exe is missing (fresh shells).
if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if ([IO.File]::Exists($vswhere)) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        $vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
        if ([IO.File]::Exists($vcvars)) {
            cmd /c "`"$vcvars`" >nul && set" | ForEach-Object {
                if ($_ -match '^(.*?)=(.*)$') {
                    Set-Item -Path "Env:$($matches[1])" -Value $matches[2]
                }
            }
        }
    }
}

function Get-PacketBossVersion {
    $text = Get-Content -LiteralPath $manifest -Raw
    if ($text -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw "Could not read version from $manifest"
    }
    $matches[1]
}

function Set-PacketBossVersion([string]$version) {
    $text = Get-Content -LiteralPath $manifest -Raw
    $updated = [regex]::Replace(
        $text,
        '(?m)^version\s*=\s*"[^"]+"',
        "version = `"$version`"",
        1
    )
    if ($updated -eq $text) {
        throw "Could not update version in $manifest"
    }
    Set-Content -LiteralPath $manifest -Value $updated -NoNewline
}

function Bump-PacketBossVersion {
    $current = Get-PacketBossVersion
    if ($current -match '^(.*-alpha\.)(\d+)$') {
        $next = "{0}{1}" -f $matches[1], ([int]$matches[2] + 1)
    } elseif ($current -match '^(\d+)\.(\d+)\.(\d+)$') {
        $next = "{0}.{1}.{2}" -f $matches[1], $matches[2], ([int]$matches[3] + 1)
    } else {
        throw "Unsupported PacketBoss version format: $current"
    }
    Set-PacketBossVersion $next
    # Keep Cargo.lock root package version aligned for --locked builds.
    $lock = Get-Content -LiteralPath $lockfile -Raw
    $updatedLock = [regex]::Replace(
        $lock,
        '(?m)(name = "packetboss"\r?\nversion = ")[^"]+',
        "`${1}$next",
        1
    )
    if ($updatedLock -eq $lock) {
        throw "Could not update packetboss version in $lockfile"
    }
    Set-Content -LiteralPath $lockfile -Value $updatedLock -NoNewline
    return @{ Previous = $current; Next = $next }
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

Push-Location $repo
try {
    $version = Get-PacketBossVersion
    if (-not $NoBump) {
        $bump = Bump-PacketBossVersion
        $version = $bump.Next
        Write-Host "Version $($bump.Previous) → $version"
    } else {
        Write-Host "Building version $version (no bump)"
    }

    if (-not $SkipGit) {
        git add -- $manifest $lockfile
        $pending = git status --porcelain -- $manifest $lockfile
        if ($pending) {
            git commit -m "Bump to $version."
            if ($LASTEXITCODE -ne 0) {
                throw "git commit failed after bumping to $version."
            }
            git push origin HEAD
            if ($LASTEXITCODE -ne 0) {
                throw "git push failed after bumping to $version."
            }
            Write-Host "Committed and pushed $version"
        } else {
            Write-Host 'No version files to commit.'
        }
    }

    Write-Host "Compiling PacketBoss $version (release)…"
    & $cargo build --release --locked --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) {
        throw "PacketBoss build failed with exit code $LASTEXITCODE."
    }

    Stop-PacketBoss

    Write-Host 'Installing dist/PacketBoss.exe…'
    & (Join-Path $desktop 'build-windows.ps1')
    if (-not [IO.File]::Exists($distExe)) {
        throw "Missing build output at $distExe"
    }

    Write-Host "Starting $distExe (v$version)…"
    Start-Process -FilePath $distExe
    Write-Host "PacketBoss $version restarted."
}
finally {
    Pop-Location
}
