# Kör alla prestandatester. Exempel:
#   powershell -ExecutionPolicy Bypass -File blood\bench\Kor.ps1
#   ... -Tester start,sidor -Varv 10 -Webblasare Chrome,Brave,Norr -Omgang fas2
# Använder bara egna testprofiler i bench\arbete och avslutar bara processer som mätningen har startat.
param(
    [string[]]$Tester = @('fro', 'start', 'sidor', 'speedometer', 'minne', 'motor', 'bygg'),
    [int]$Varv = 10,
    [string[]]$Webblasare = @('Chrome', 'Brave', 'Norr', 'Norr-Blood'),
    [string]$Omgang = (Get-Date -Format 'yyyyMMdd-HHmm'),
    [switch]$TillatLast
)
$ErrorActionPreference = 'Stop'
$har = $PSScriptRoot; $rot = (Resolve-Path "$har\..\..").Path; $arbete = "$har\arbete"; $ut = "$har\radata\$Omgang"
New-Item -ItemType Directory -Force -Path $arbete, $ut, "$arbete\profiler" | Out-Null
$Tester = @($Tester | ForEach-Object { $_ -split ',' }); $Webblasare = @($Webblasare | ForEach-Object { $_ -split ',' })

& "$har\Forbered.ps1"

$chromium = '--user-data-dir="{profil}" --no-first-run --no-default-browser-check {nat} "{url}"'
$norrMiljo = 'NORR_PROFILE={profil}\nWEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS={nat}'
$lista = @(
    @{ n = 'Chrome'; e = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe", "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe"); a = $chromium; m = ''; f = '' }
    @{ n = 'Brave'; e = @("$env:ProgramFiles\BraveSoftware\Brave-Browser\Application\brave.exe", "$env:LOCALAPPDATA\BraveSoftware\Brave-Browser\Application\brave.exe"); a = $chromium; m = ''; f = "$arbete\fro\brave" }
    @{ n = 'Norr'; e = @("$rot\target\release\norr.exe"); a = '"{url}"'; m = $norrMiljo; f = "$arbete\fro\norr-rust" }
    @{ n = 'Norr-Blood'; e = @("$rot\blood\target\norr-blood\norr-blood.exe"); a = '"{url}"'; m = $norrMiljo; f = "$arbete\fro\norr-blood" }
)
$rader = @(); $versioner = [ordered]@{}
foreach ($w in $lista) {
    if ($Webblasare -notcontains $w.n) { continue }
    $exe = $w.e | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $exe) { Write-Host "$($w.n) finns inte och hoppas över."; continue }
    $rader += "$($w.n)`t$exe`t$($w.a)`t$($w.m)`t$($w.f)"
    $versioner[$w.n] = (Get-Item $exe).VersionInfo.ProductVersion
}
[IO.File]::WriteAllLines("$arbete\webblasare.txt", $rader)

$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1; $os = Get-CimInstance Win32_OperatingSystem
$wv = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$schema = ((powercfg /getactivescheme) -split "[()]")[1]
$info = @("omgång: $Omgang", "tester: $($Tester -join ', ')", "varv: $Varv", "processor: $($cpu.Name.Trim())", "RAM: $([math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GB, ledigt $([math]::Round($os.FreePhysicalMemory / 1MB, 1)) GB",
    "Windows: $($os.Caption) $($os.Version)", "WebView2: $((Get-ItemProperty $wv -ErrorAction SilentlyContinue).pv)", "nätström: $(-not (Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Where-Object BatteryStatus -eq 1))",
    "energischema: $schema", "commit: $(git -C $rot rev-parse --short HEAD)")
$info += $versioner.Keys | ForEach-Object { "$($_): $($versioner[$_])" }
[IO.File]::WriteAllLines("$ut\info.txt", $info); $info

$exe = "$arbete\Matare.exe"; $csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /optimize+ /platform:x64 /out:$exe /r:System.Drawing.dll "$har\Matare.cs" "$har\Server.cs"
if ($LASTEXITCODE) { throw 'Mätprogrammet gick inte att bygga.' }
$extra = @(); if ($TillatLast) { $extra += '--tillat-last' }
$prov = @($Tester | Where-Object { $_ -ne 'bygg' }); $kod = 0
if ($prov) { & $exe $har $ut ($prov -join ',') $Varv ($Webblasare -join ',') @extra; $kod = $LASTEXITCODE }
if ($Tester -contains 'bygg') { & "$har\Byggtid.ps1" -Omgang $Omgang -Varv $Varv }
if (Test-Path "$ut\matningar.csv") { & "$har\Rapport.ps1" -Omgang $Omgang }
exit $kod
