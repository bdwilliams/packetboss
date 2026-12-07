param([string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$src = Join-Path $PSScriptRoot 'src'
$assemblyInfo = Join-Path $src 'AssemblyInfo.cs'
$version = [regex]::Match((Get-Content $assemblyInfo -Raw), 'AssemblyInformationalVersion\("([^"]+)"\)').Groups[1].Value
if (!$version) { throw 'AssemblyInformationalVersion is missing.' }
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (!(Test-Path -LiteralPath $compiler)) { throw 'The .NET Framework C# compiler was not found.' }
$release = if ($OutputDirectory) { $OutputDirectory } else { Join-Path $PSScriptRoot "dist\$version" }
New-Item -ItemType Directory -Path $release -Force | Out-Null
$exe = Join-Path $release 'PacketBoss.exe'
$resources = Get-ChildItem $src -File | Where-Object Extension -in '.cjs','.html' | ForEach-Object {
    "/resource:$($_.FullName),$($_.Name)"
}
$sources = @(Get-ChildItem $src -Filter '*.cs' | ForEach-Object FullName)
& $compiler /nologo /target:winexe /optimize+ /reference:System.Windows.Forms.dll /reference:System.Windows.Forms.DataVisualization.dll /reference:System.Drawing.dll /reference:System.Web.Extensions.dll /reference:Microsoft.CSharp.dll "/out:$exe" @resources @sources | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'PacketBoss build failed.' }
Get-Item -LiteralPath $exe
