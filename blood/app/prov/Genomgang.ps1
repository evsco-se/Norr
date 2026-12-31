#requires -Version 5.1
# Startar Norr-Blood med egna testprofiler och provar det som en människa gör: flikar, adressfält,
# bokmärken, inställningar, annonsblockering, skript, hämtningar och mer. Allt sker mot en server
# på den här datorn. Musen och tangentbordet rörs inte, men fönstren syns medan provet pågår.
#
#   powershell -ExecutionPolicy Bypass -File blood\app\prov\Genomgang.ps1
#
# Bygg först med blood\bygg.ps1. Kräver Node 22 eller senare. Bilderna hamnar i arbetsmappen.
#   -Del 2     bara en av delarna 1-4. De körs annars samtidigt.
param(
    [string]$Program = (Join-Path $PSScriptRoot '..\..\target\norr-blood\norr-blood.exe'),
    [string]$Arbete = (Join-Path $PSScriptRoot '..\..\target\genomgang'),
    [int[]]$Del = @(1, 2, 3, 4)
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Program)) { throw "Programmet finns inte: $Program. Kör blood\bygg.ps1 först." }
if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw 'Node.js saknas.' }
New-Item -ItemType Directory -Force -Path $Arbete | Out-Null
$Program = (Resolve-Path -LiteralPath $Program).Path; $Arbete = (Resolve-Path -LiteralPath $Arbete).Path
$hand = Join-Path $Arbete 'Fonster.exe'
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize+ /platform:x64 "/out:$hand" /r:System.Drawing.dll (Join-Path $PSScriptRoot 'Fonster.cs')
if ($LASTEXITCODE) { throw 'Fönsterhjälpen gick inte att bygga.' }

$prov = foreach ($d in $Del) {
    $svar = Join-Path $Arbete "del$d.txt"
    $p = Start-Process node -ArgumentList "`"$(Join-Path $PSScriptRoot 'genomgang.mjs')`"", "`"$Program`"", "`"$hand`"", "`"$Arbete`"", $d -NoNewWindow -PassThru -RedirectStandardOutput $svar
    $null = $p.Handle   # annars glöms svarskoden
    [pscustomobject]@{ Del = $d; Process = $p; Svar = $svar }
}
$fel = 0
foreach ($p in $prov) {
    $p.Process.WaitForExit()
    "-- del $($p.Del)"; Get-Content -LiteralPath $p.Svar -Encoding UTF8
    if ($p.Process.ExitCode) { $fel++ }
}
if ($fel) { "$fel delar misslyckades."; exit 1 }
'Hela genomgången gick bra.'
