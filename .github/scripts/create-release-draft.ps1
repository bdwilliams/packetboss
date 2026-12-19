$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REF_NAME -cnotmatch '^desktop-v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
  throw 'Official releases require a stable desktop-vX.Y.Z tag; alpha and other development builds use CI artifacts.'
}
$files = @(Get-ChildItem -File packages)
$checksums = @($files | Where-Object Name -like '*.sha256')
# Three platform packages (+ optional Windows installer) and matching .sha256 sidecars.
$packages = @($files | Where-Object Extension -ne '.sha256')
if ($checksums.Count -lt 3 -or $packages.Count -lt 3) {
  throw "Expected at least three packages and three checksums (got $($packages.Count) / $($checksums.Count))."
}
if ($packages.Count -ne $checksums.Count) {
  throw "Package/checksum count mismatch ($($packages.Count) / $($checksums.Count))."
}
foreach ($checksum in $checksums) {
  $binary = $checksum.FullName.Substring(0, $checksum.FullName.Length - '.sha256'.Length)
  $expected = ((Get-Content $checksum.FullName -Raw).Trim() -split '\s+')[0]
  if ((Get-FileHash $binary -Algorithm SHA256).Hash -ne $expected) { throw "Checksum mismatch for $binary." }
}
$version = $env:GITHUB_REF_NAME.Substring('desktop-v'.Length)
$notes = Join-Path $env:RUNNER_TEMP 'release-notes.md'
./Release-Notes.ps1 -Version $version -OutputPath $notes
$assets = @($files.FullName) + 'CHANGELOG.md'
gh release create $env:GITHUB_REF_NAME @assets --repo $env:GITHUB_REPOSITORY --verify-tag --draft --latest `
  --title "PacketBoss $version" --notes-file $notes
if ($LASTEXITCODE -ne 0) { throw 'Could not create the release draft.' }
