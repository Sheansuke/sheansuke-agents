param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[1-9][0-9]*\.[0-9]+\.[0-9]+\.0$')]
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$sdkRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$makeAppx = Get-ChildItem $sdkRoot -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\makeappx.exe' } |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $makeAppx) { throw 'Windows SDK MakeAppx.exe was not found.' }
foreach ($part in $Version.Split('.')) {
    if ([int]$part -gt 65535) { throw 'Each version component must be at most 65535.' }
}

Push-Location $root
try {
    & node .\node_modules\@tauri-apps\cli\tauri.js build --no-bundle --features store-distribution
    if ($LASTEXITCODE -ne 0) { throw 'Tauri build failed.' }

    $output = Join-Path $root 'src-tauri\target\store'
    $stage = Join-Path $output ([guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path (Join-Path $stage 'Assets'), (Join-Path $stage 'demo') -Force | Out-Null
    Copy-Item -LiteralPath 'src-tauri\target\release\sheansuke-agents-desktop.exe' -Destination (Join-Path $stage 'SheansukeAgents.exe')
    Copy-Item -LiteralPath 'demo\brief.md', 'demo\mcp.mjs' -Destination (Join-Path $stage 'demo')
    foreach ($name in 'Square44x44Logo.png', 'Square150x150Logo.png', 'StoreLogo.png') {
        Copy-Item -LiteralPath (Join-Path 'src-tauri\icons' $name) -Destination (Join-Path $stage 'Assets')
    }
    $manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap rescap">
  <Identity Name="sheansuke.SheansukeAgents" Publisher="CN=A1343908-E43E-4619-BD5C-7E1221C367D0" Version="$Version" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>Sheansuke Agents</DisplayName>
    <PublisherDisplayName>sheansuke</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.19041.0" />
  </Dependencies>
  <Resources><Resource Language="en-us" /><Resource Language="es-es" /></Resources>
  <Applications>
    <Application Id="App" Executable="SheansukeAgents.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="Sheansuke Agents" Description="AI agent workspace"
          BackgroundColor="transparent" Square150x150Logo="Assets\Square150x150Logo.png"
          Square44x44Logo="Assets\Square44x44Logo.png" />
    </Application>
  </Applications>
  <Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
</Package>
"@
    [System.IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $manifest, [System.Text.UTF8Encoding]::new($false))
    $package = Join-Path $output "SheansukeAgents_${Version}_x64.msix"
    if (Test-Path -LiteralPath $package) { throw "Package already exists: $package" }
    & $makeAppx pack /d $stage /p $package
    if ($LASTEXITCODE -ne 0) { throw 'MakeAppx failed.' }
    Write-Output "Store package: $package"
} finally {
    Pop-Location
}
