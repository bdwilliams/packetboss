$ErrorActionPreference = 'Stop'
$createDraft = Join-Path $PSScriptRoot 'create-release-draft.ps1'
$releaseNotes = Join-Path $PSScriptRoot '../../Release-Notes.ps1'
$fixture = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$originalRef = $env:GITHUB_REF_NAME
$originalRepo = $env:GITHUB_REPOSITORY
$originalTemp = $env:RUNNER_TEMP

# Capture the actual argument expansion without creating a GitHub release.
function gh {
    $global:releaseArguments = @($args)
    $global:LASTEXITCODE = 0
}

New-Item -ItemType Directory -Path "$fixture/packages" -Force | Out-Null
Push-Location $fixture
try {
    Copy-Item $releaseNotes './Release-Notes.ps1'
    $env:GITHUB_REPOSITORY = 'fixture/packetboss'
    $env:RUNNER_TEMP = $fixture
    foreach ($version in @('3.0.0', '3.0.1')) {
        Set-Content CHANGELOG.md "## [$version]`n`nRelease fixture."
        $env:GITHUB_REF_NAME = "desktop-v$version"
        foreach ($platform in @('windows', 'linux', 'macos')) {
            $asset = "packages/$platform.zip"
            Set-Content $asset "fixture $platform"
            $hash = (Get-FileHash $asset -Algorithm SHA256).Hash.ToLowerInvariant()
            Set-Content "$asset.sha256" "$hash  $platform.zip"
        }
        $global:releaseArguments = @()
        & $createDraft
        $expected = @('release', 'create', "desktop-v$version") +
            @(Get-ChildItem -File packages | ForEach-Object FullName) +
            @('CHANGELOG.md', '--repo', 'fixture/packetboss', '--verify-tag', '--draft', '--latest',
              '--title', "PacketBoss $version", '--notes-file', (Join-Path $fixture 'release-notes.md'))
        if (($global:releaseArguments | ConvertTo-Json -Compress) -cne ($expected | ConvertTo-Json -Compress)) {
            throw "Incorrect gh arguments for ${version}: $($global:releaseArguments | ConvertTo-Json -Compress)"
        }
        if ((Get-Content release-notes.md -Raw).Trim() -ne 'Release fixture.') {
            throw 'Release notes were not generated.'
        }
        Write-Host "PASS: $version release arguments and notes"
    }
    foreach ($tag in @('desktop-v3.0.1-alpha.1', 'desktop-v3.0.1-beta.1', 'desktop-v3.0.1-rc.1', 'desktop-v3.0.1+build.1', 'desktop-v03.0.1', 'main')) {
        $env:GITHUB_REF_NAME = $tag
        $global:releaseArguments = @()
        try {
            & $createDraft
            throw "Development or malformed tag was accepted: $tag"
        } catch {
            if ($_.Exception.Message -notlike 'Official releases require a stable desktop-vX.Y.Z tag*') { throw }
        }
        if ($global:releaseArguments.Count -ne 0) { throw "gh was called for $tag" }
        Write-Host "PASS: $tag cannot create a release"
    }
    $env:GITHUB_REF_NAME = 'desktop-v3.0.1'
    Set-Content packages/windows.zip 'corrupted package'
    $global:releaseArguments = @()
    try {
        & $createDraft
        throw 'Corrupted package was accepted.'
    } catch {
        if ($_.Exception.Message -notlike 'Checksum mismatch for *') { throw }
    }
    if ($global:releaseArguments.Count -ne 0) { throw 'gh was called with a corrupted package.' }
    Write-Host 'PASS: checksum mismatch blocks release creation'
} finally {
    Pop-Location
    $env:GITHUB_REF_NAME = $originalRef
    $env:GITHUB_REPOSITORY = $originalRepo
    $env:RUNNER_TEMP = $originalTemp
    Remove-Item $fixture -Recurse -Force
    Remove-Item Function:gh
    Remove-Variable releaseArguments -Scope Global -ErrorAction SilentlyContinue
}
