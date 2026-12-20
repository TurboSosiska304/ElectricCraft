# Build the Windows x64 MSI installer with WiX Toolset v3 (candle/light).
# Usage: pwsh scripts/package-windows.ps1 -BinDir target\x86_64-pc-windows-msvc\release -OutDir dist\release
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [string]$OutDir = "dist\release",
    [string]$Version = ""
)
$ErrorActionPreference = "Stop"

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if (-not (Test-Path $BinDir)) { throw "bin directory not found: $BinDir" }
$BinDirAbs = (Resolve-Path $BinDir).Path
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Force -Path $OutDir | Out-Null }
$OutDirAbs = (Resolve-Path $OutDir).Path
if (-not $Version) {
    $m = Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $m) { throw "could not read version from Cargo.toml" }
    $Version = $m.Matches[0].Groups[1].Value
}

$AppExe = Join-Path $BinDirAbs "electriccraft.exe"
$CliExe = Join-Path $BinDirAbs "ec.exe"
foreach ($f in @($AppExe, $CliExe)) {
    if (-not (Test-Path $f)) { throw "missing executable: $f" }
}

$Candle = (Get-Command candle.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
$Light = (Get-Command light.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $Candle -or -not $Light) {
    $wixRoot = Get-ChildItem "C:\Program Files (x86)\WiX Toolset v3*\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $wixRoot) { throw "WiX Toolset v3 (candle.exe/light.exe) not found" }
    if (-not $Candle) { $Candle = Join-Path $wixRoot.FullName "candle.exe" }
    if (-not $Light) { $Light = Join-Path $wixRoot.FullName "light.exe" }
}

$TempRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [System.IO.Path]::GetTempPath() }
$Work = Join-Path $TempRoot ("electriccraft-wix-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $Work | Out-Null
$WixObj = Join-Path $Work "product.wixobj"
$Msi = Join-Path $OutDirAbs "ElectricCraft-$Version-windows-x86_64.msi"

$Wxs = Join-Path $Root "installer\windows\product.wxs"
$Icon = Join-Path $Root "assets\icons\electriccraft.ico"
$Readme = Join-Path $Root "README.md"
$License = Join-Path $Root "LICENSE"
$Samples = Join-Path $Root "samples"

& $Candle -nologo -arch x64 `
    "-dVersion=$Version" `
    "-dAppExe=$AppExe" `
    "-dCliExe=$CliExe" `
    "-dIconFile=$Icon" `
    "-dReadme=$Readme" `
    "-dLicense=$License" `
    "-dSamplesDir=$Samples" `
    -out $WixObj $Wxs
if ($LASTEXITCODE -ne 0) { throw "candle.exe failed with exit code $LASTEXITCODE" }

& $Light -nologo -spdb -out $Msi $WixObj
if ($LASTEXITCODE -ne 0) { throw "light.exe failed with exit code $LASTEXITCODE" }
Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
Get-Item $Msi | Select-Object FullName, Length
