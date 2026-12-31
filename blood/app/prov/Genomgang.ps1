#requires -Version 5.1
# Startar Norr-Blood med egna testprofiler och provar det som en människa gör: flikar, adressfält,
# bokmärken, inställningar, annonsblockering, skript, hämtningar och mer. Allt sker mot en server
# på den här datorn. Musen och tangentbordet rörs inte, men fönstren syns medan provet pågår.
#
#   powershell -ExecutionPolicy Bypass -File blood\app\prov\Genomgang.ps1
#
# Bygg först med blood\bygg.ps1. Kräver Node 22 eller senare. Bilderna hamnar i arbetsmappen.
#   -Del 2     bara en av delarna 1-4, 6, 7, 8 och 10. Del 5 kräver särskilt bygge.
# Del 10 startar egna låtsasservrar på 127.0.0.1. Inga modellfiler behövs eller hämtas.
# Del 7 kräver att datorn är upplåst och att fönstren inte skyms av andra program.
#   -Del 9 -WindowsHello    enbart det manuella provet med två verifieringar.
#   -Del 11 -ProvCast -Program ...   kräver särskilt bygge för den lokala låtsas-tv:n.
param(
    [string]$Program = (Join-Path $PSScriptRoot '..\..\target\norr-blood\norr-blood.exe'),
    [string]$Arbete = (Join-Path $PSScriptRoot '..\..\target\genomgang'),
    [int[]]$Del = @(1, 2, 3, 4, 6, 7, 8, 10),
    [switch]$WindowsHello,
    [switch]$ProvCast
)
$ErrorActionPreference = 'Stop'
if ($ProvCast -or $Del -contains 11) {
    if (!$ProvCast -or $WindowsHello -or $Del.Count -ne 1 -or $Del[0] -ne 11) {
        throw 'TV-provet kräver både -Del 11 och -ProvCast och körs separat.'
    }
}
if ($WindowsHello -or $Del -contains 9) {
    if (!$WindowsHello -or $Del.Count -ne 1 -or $Del[0] -ne 9) {
        throw 'Det manuella provet kräver både -Del 9 och -WindowsHello och körs separat.'
    }
    Write-Host 'Windows Hello kommer att be dig verifiera dig två gånger.'
    Write-Host 'Först visas ett slumpat provlösenord i 15 sekunder. Sedan låses provets lista Alltid inkognito upp.'
    Write-Host 'Låt Norr vara i förgrunden och svara själv i Windows båda dialogrutor. Avbryt om du inte vill fortsätta.'
}
if (-not (Test-Path -LiteralPath $Program)) { throw "Programmet finns inte: $Program. Kör blood\bygg.ps1 först." }
if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw 'Node.js saknas.' }
New-Item -ItemType Directory -Force -Path $Arbete | Out-Null
$Program = (Resolve-Path -LiteralPath $Program).Path; $Arbete = (Resolve-Path -LiteralPath $Arbete).Path
$hand = Join-Path $Arbete 'Fonster.exe'
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize+ /platform:x64 "/out:$hand" /r:System.Drawing.dll (Join-Path $PSScriptRoot 'Fonster.cs')
if ($LASTEXITCODE) { throw 'Fönsterhjälpen gick inte att bygga.' }

$prov = @()
foreach ($d in ($Del | Sort-Object { [int]($_ -ge 6) })) {
    # När vi dockar en flik får de andra provens fönster inte skymma målet.
    if ($d -ge 6) { foreach ($annat in $prov) { $annat.Process.WaitForExit() } }
    $svar = Join-Path $Arbete "del$d.txt"
    $parametrar = @("`"$(Join-Path $PSScriptRoot 'genomgang.mjs')`"", "`"$Program`"", "`"$hand`"", "`"$Arbete`"", $d)
    if ($d -eq 9) { $parametrar += '-WindowsHello' }
    if ($d -eq 11) { $parametrar += '-ProvCast' }
    $p = Start-Process node -ArgumentList $parametrar -NoNewWindow -PassThru -RedirectStandardOutput $svar
    $null = $p.Handle   # annars glöms svarskoden
    $prov += [pscustomobject]@{ Del = $d; Process = $p; Svar = $svar }
}
$fel = 0
foreach ($p in $prov) {
    $p.Process.WaitForExit()
    "-- del $($p.Del)"; Get-Content -LiteralPath $p.Svar -Encoding UTF8
    if ($p.Process.ExitCode) { $fel++ }
}
if ($fel) { "$fel delar misslyckades."; exit 1 }
'Hela genomgången gick bra.'
