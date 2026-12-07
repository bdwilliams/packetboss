param([string]$ExpectedTag)

$ErrorActionPreference = 'Stop'
$exe = & (Join-Path $PSScriptRoot 'Build.ps1') -OutputDirectory (Join-Path $PSScriptRoot 'dist\release-build')
$version = $exe.VersionInfo.ProductVersion
if ($version -cnotmatch '^\d+\.\d+\.\d+$') { throw "Invalid executable version: $version" }
$tag = "v$version"
if ($ExpectedTag -and $ExpectedTag -cne $tag) {
    throw "Tag $ExpectedTag does not match executable version $version."
}

$previousWorkspace = $env:PACKETBOSS_WORKSPACE
$testWorkspace = Join-Path ([IO.Path]::GetTempPath()) ("PacketBoss-release-" + [guid]::NewGuid())
try {
    $env:PACKETBOSS_WORKSPACE = $testWorkspace
    $test = Start-Process -FilePath $exe.FullName -ArgumentList '--self-test' -Wait -PassThru
    if ($test.ExitCode -ne 0) { throw "PacketBoss self-test failed with exit code $($test.ExitCode)." }
} finally {
    $env:PACKETBOSS_WORKSPACE = $previousWorkspace
    if (Test-Path -LiteralPath $testWorkspace) {
        $history = Join-Path $testWorkspace 'work\dashboard-history.json'
        if (Test-Path -LiteralPath $history) { Remove-Item -LiteralPath $history }
        foreach ($name in 'work','outputs') {
            $directory = Join-Path $testWorkspace $name
            if (Test-Path -LiteralPath $directory) { [IO.Directory]::Delete($directory) }
        }
        [IO.Directory]::Delete($testWorkspace)
    }
}

$destination = Join-Path $PSScriptRoot "dist\$version"
New-Item -ItemType Directory -Path $destination -Force | Out-Null
$asset = Join-Path $destination "PacketBoss-$version-win.exe"
Copy-Item -LiteralPath $exe.FullName -Destination $asset -Force
$checksum = "$asset.sha256"
$sha256 = (Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash.ToLowerInvariant()
"$sha256  $([IO.Path]::GetFileName($asset))" | Set-Content -LiteralPath $checksum -Encoding ASCII

[pscustomobject]@{ Tag = $tag; Version = $version; Asset = $asset; Checksum = $checksum }
