#requires -Version 5.1
# Bygger Norr-Blood: programmet och de färdiga filterlistorna bredvid det.
#
#   powershell -ExecutionPolicy Bypass -File blood\bygg.ps1
#
# Resultatet hamnar i blood\target\norr-blood om inget annat anges. Inget laddas ned.
#   -Ut MAPP   en annan mapp
#   -Snabb     ett bygge utan full optimering, för provkörning
#   -Minneskontroll   ett bygge som avbryter vid minnesfel (AddressSanitizer), för genomgången
param([string]$Ut = (Join-Path $PSScriptRoot 'target\norr-blood'), [switch]$Snabb, [switch]$Minneskontroll)
. (Join-Path $PSScriptRoot 'miljo.ps1')
if (-not (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'app\vendor\include\WebView2.h'))) { & (Join-Path $PSScriptRoot 'hamta-webview2.ps1') }

New-Item -ItemType Directory -Force -Path $Ut | Out-Null
$Ut = (Resolve-Path -LiteralPath $Ut).Path
$exe = Join-Path $Ut 'norr-blood.exe'
$klocka = [Diagnostics.Stopwatch]::StartNew()
Push-Location (Join-Path $PSScriptRoot 'app')
try {
    # Release är den blandning av optimering och säkerhetskontroller som Blood själv väljer.
    [string[]]$val = if ($Minneskontroll) { '--asan' } elseif (-not $Snabb) { '--release' }
    & blood build main.blood -o $exe @val
    if ($LASTEXITCODE) { throw 'Bygget misslyckades.' }
} finally { Pop-Location }
"Programmet: {0:n0} byte på {1:n1} s" -f (Get-Item -LiteralPath $exe).Length, $klocka.Elapsed.TotalSeconds

if ($Minneskontroll) {
    # Kontrollens egen DLL följer med Clang och måste ligga bredvid programmet.
    Get-ChildItem (Join-Path $env:ProgramFiles 'LLVM\lib\clang') -Recurse -Filter 'clang_rt.asan_dynamic-x86_64.dll' | Select-Object -First 1 | Copy-Item -Destination $Ut
}

# Filterlistorna görs om till den form som programmet läser direkt från disken.
$klocka.Restart()
$dat = Join-Path $Ut 'filter.dat'
$svar = Start-Process -FilePath $exe -ArgumentList '--build-filters', "`"$((Resolve-Path (Join-Path $PSScriptRoot '..\filters')).Path)`"", "`"$dat`"" -Wait -PassThru
if ($svar.ExitCode -or -not (Test-Path -LiteralPath $dat)) { throw 'Filterlistorna gick inte att bygga.' }
"Filterlistorna: {0:n0} byte på {1:n1} s" -f (Get-Item -LiteralPath $dat).Length, $klocka.Elapsed.TotalSeconds
"Klart: $exe"
