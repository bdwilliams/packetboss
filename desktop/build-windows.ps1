$ErrorActionPreference = 'Stop'

$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
& cargo build --release --locked --manifest-path $manifest
if ($LASTEXITCODE -ne 0) {
    throw "PacketBoss build failed with exit code $LASTEXITCODE."
}

$metadataJson = & cargo metadata --no-deps --locked --format-version 1 --manifest-path $manifest
if ($LASTEXITCODE -ne 0) {
    throw "Could not locate PacketBoss build output."
}
$metadata = $metadataJson | ConvertFrom-Json
$source = Join-Path $metadata.target_directory 'release/packetboss.exe'
$repo = Split-Path -Parent $PSScriptRoot
$dist = New-Item -ItemType Directory -Path (Join-Path $repo 'dist') -Force
$destination = Join-Path $dist.FullName 'PacketBoss.exe'
$staged = Join-Path $dist.FullName "PacketBoss-$([Guid]::NewGuid().ToString('N')).tmp"

try {
    [IO.File]::Copy($source, $staged)
    if ([IO.File]::Exists($destination)) {
        try {
            [IO.File]::Replace($staged, $destination, [NullString]::Value)
        } catch [IO.IOException] {
            throw "Could not replace $destination. Close PacketBoss if this copy is running and rerun the build. $($_.Exception.Message)"
        }
    } else {
        [IO.File]::Move($staged, $destination)
    }
} finally {
    if ([IO.File]::Exists($staged)) {
        [IO.File]::Delete($staged)
    }
}

$hash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  PacketBoss.exe" | Set-Content -LiteralPath "$destination.sha256" -Encoding ASCII
Write-Output $destination
