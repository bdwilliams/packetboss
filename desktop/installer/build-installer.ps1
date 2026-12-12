$ErrorActionPreference = 'Stop'

$installerDir = $PSScriptRoot
$desktop = Split-Path -Parent $installerDir
$repo = Split-Path -Parent $desktop

# Prefer an already-built dist package; otherwise build it.
$dist = Join-Path $repo 'dist'
$exe = Join-Path $dist 'PacketBoss.exe'
if (-not [IO.File]::Exists($exe)) {
    & (Join-Path $desktop 'build-windows.ps1')
}

$version = (
    Select-String -Path (Join-Path $desktop 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' |
        Select-Object -First 1
).Matches.Groups[1].Value
if (-not $version) { throw 'Could not read version from desktop/Cargo.toml.' }

$iscc = $env:ISCC
if (-not $iscc) {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        'ISCC.exe'
    )
    foreach ($candidate in $candidates) {
        if (Get-Command $candidate -ErrorAction SilentlyContinue) {
            $iscc = (Get-Command $candidate).Source
            break
        }
        if ([IO.File]::Exists($candidate)) {
            $iscc = $candidate
            break
        }
    }
}
if (-not $iscc) {
    throw 'Inno Setup 6 ISCC.exe not found. Install Inno Setup 6 or set ISCC to the compiler path.'
}

$outDir = Join-Path $dist 'installer'
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

$iss = Join-Path $installerDir 'packetboss.iss'
& $iscc `
    "/DAppVersion=$version" `
    "/DSourceDir=$dist" `
    "/DDesktopDir=$desktop" `
    "/DOutputDir=$outDir" `
    $iss
if ($LASTEXITCODE -ne 0) {
    throw "ISCC failed with exit code $LASTEXITCODE."
}

$setup = Get-ChildItem -File $outDir -Filter "PacketBoss-$version-windows-x64-setup.exe" |
    Select-Object -First 1
if (-not $setup) {
    throw "Installer was not produced in $outDir."
}

$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $($setup.Name)" | Set-Content "$($setup.FullName).sha256" -Encoding ascii
Write-Host "Built $($setup.FullName)"
