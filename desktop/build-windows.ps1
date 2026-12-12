$ErrorActionPreference = 'Stop'

# Prefer a user cargo install; fall back to PATH for CI / custom toolchains.
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not [IO.File]::Exists($cargo)) {
    $cargo = 'cargo'
}

$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
$messages = & $cargo build --release --locked --manifest-path $manifest --message-format=json-render-diagnostics
if ($LASTEXITCODE -ne 0) {
    throw "PacketBoss build failed with exit code $LASTEXITCODE."
}

$artifacts = $messages | ForEach-Object { ConvertFrom-Json -InputObject $_ }
$source = $artifacts | Where-Object {
    $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'packetboss' -and $_.executable
} | Select-Object -Last 1 -ExpandProperty executable
if (!$source -or ![IO.File]::Exists($source)) {
    throw "Could not locate PacketBoss build output."
}

# Cargo identifies the loader directory for the architecture it just built.
$loader = $artifacts | Where-Object {
    $_.reason -eq 'build-script-executed' -and $_.package_id -match '(?:^|[#/])webview2-com-sys(?:[@ ]|$)'
} | ForEach-Object {
    foreach ($linkedPath in $_.linked_paths) {
        if ($linkedPath.StartsWith('native=')) {
            $path = Join-Path $linkedPath.Substring(7) 'WebView2Loader.dll'
            if ([IO.File]::Exists($path)) { $path }
        }
    }
} | Select-Object -First 1
if (!$loader) {
    throw "Could not locate the WebView2 loader for the PacketBoss build."
}

$repo = Split-Path -Parent $PSScriptRoot
$dist = New-Item -ItemType Directory -Path (Join-Path $repo 'dist') -Force
$destination = Join-Path $dist.FullName 'PacketBoss.exe'

function Install-BuildFile($inputFile, $outputFile) {
    if ([IO.File]::Exists($outputFile) -and
        (Get-FileHash -LiteralPath $inputFile).Hash -eq (Get-FileHash -LiteralPath $outputFile).Hash) {
        return
    }
    $staged = Join-Path (Split-Path -Parent $outputFile) "PacketBoss-$([Guid]::NewGuid().ToString('N')).tmp"
    try {
        [IO.File]::Copy($inputFile, $staged)
        if ([IO.File]::Exists($outputFile)) {
            [IO.File]::Replace($staged, $outputFile, [NullString]::Value)
        } else {
            [IO.File]::Move($staged, $outputFile)
        }
    } catch [IO.IOException] {
        throw "Could not install $outputFile. Close PacketBoss if it is running and rerun the build. $($_.Exception.Message)"
    } finally {
        if ([IO.File]::Exists($staged)) {
            [IO.File]::Delete($staged)
        }
    }
}

Install-BuildFile $loader (Join-Path $dist.FullName 'WebView2Loader.dll')
Install-BuildFile $source $destination

$hash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  PacketBoss.exe" | Set-Content -LiteralPath "$destination.sha256" -Encoding ASCII
Write-Output $destination
