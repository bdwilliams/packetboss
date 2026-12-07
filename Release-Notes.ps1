param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$OutputPath
)

$ErrorActionPreference = 'Stop'
$log = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'CHANGELOG.md') -Raw
$escapedVersion = [regex]::Escape($Version)
$section = [regex]::Match($log, "(?ms)^## \[$escapedVersion\][^\r\n]*\r?\n(?<notes>.*?)(?=^## |\z)")
if (!$section.Success) { throw "CHANGELOG.md has no section for $Version." }
$notes = $section.Groups['notes'].Value.Trim()
if (!$notes) { throw "CHANGELOG.md has empty release notes for $Version." }
Set-Content -LiteralPath $OutputPath -Value $notes -Encoding utf8
