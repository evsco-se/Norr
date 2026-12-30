#requires -Version 5.1
# Förbereder det här PowerShell-fönstret för Blood. Ändrar inget på datorn, bara i fönstret.
#
#   . .\blood\miljo.ps1
#
# Varför det behövs: Clang väljer den Visual Studio-installation som har högst versionsnummer.
# SQL Server Management Studio 21 räknas som en sådan (21 är högre än 18), men saknar C++.
# Därför pekar vi ut den nyaste installation som verkligen har C++-verktygen.
$ErrorActionPreference = 'Stop'

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $vswhere)) { throw 'vswhere.exe saknas. Är Visual Studio installerat?' }
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'Ingen Visual Studio med C++-verktyg (x64) hittades.' }

$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path -LiteralPath $vcvars)) { throw "Saknas: $vcvars" }
if ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
    $env:VSCMD_SKIP_SENDTELEMETRY = '1'
    cmd /d /c "`"$vcvars`" >nul 2>&1 && set" | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { Set-Item -LiteralPath "env:$($Matches[1])" -Value $Matches[2] }
    }
}
if (-not $env:VCToolsInstallDir) { throw 'vcvars64.bat gav ingen C++-miljö.' }

# Ett fönster som öppnades före installationen har inte Blood och LLVM i PATH än.
foreach ($dir in @((Join-Path $env:LOCALAPPDATA 'Programs\Blood\bin'), (Join-Path $env:ProgramFiles 'LLVM\bin'))) {
    if ((Test-Path -LiteralPath $dir) -and (($env:Path -split ';') -notcontains $dir)) { $env:Path = "$dir;$env:Path" }
}

$want = '0.0.28'
$have = ((& blood --version) -split '\s+')[1]
if ($have -ne $want) { Write-Warning "Porten är skriven för Blood $want, men $have är installerat." }
