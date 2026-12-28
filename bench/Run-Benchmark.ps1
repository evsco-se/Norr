<#  Jämför minne och fart i Chrome, Brave och Norr. Alla testsidor kommer från den här datorn.
    Före ändringar:  .\Run-Benchmark.ps1 -Label before
    Efter ändringar: .\Run-Benchmark.ps1 -Label after -NorrExe ..\target\release\norr.exe
#>
param(
    [Parameter(Mandatory = $true)][ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Label,
    [ValidateRange(1, 20)][int]$Rounds = 6,
    [ValidateRange(0, 30)][int]$Tabs = 8,
    [string[]]$Only,
    [string]$NorrExe,
    [int]$Port = 8765,
    [int]$SettleSeconds = 20
)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'Platform.ps1')
Add-Type -Path (Join-Path $here 'Server.cs')
$config = Get-Content (Join-Path $here 'browsers.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$ProgressPreference = 'SilentlyContinue'

function Median($v) { $s = @($v | Where-Object { $null -ne $_ } | Sort-Object); if (!$s.Count) { return $null }; $m = [math]::Floor($s.Count / 2); if ($s.Count % 2) { return [double]$s[$m] } ; return ([double]$s[$m - 1] + [double]$s[$m]) / 2 }

# A process belongs to a test run if it is a child of the program we started, or carries our private profile folder on its command line.
function Get-Tree($ctx) {
    $all = @(Get-ProcTable); $set = @{}
    foreach ($p in $all) {
        if ($p.Id -eq $ctx.Pid -and $p.Created -ge $ctx.Since) { $set[$p.Id] = $p }
        elseif ($ctx.Profile -and $p.Cmd -and $p.Id -ne $PID -and $p.Cmd.IndexOf($ctx.Profile, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $set[$p.Id] = $p }
        elseif ($ctx.MatchExe -and $p.Exe -and $p.Exe -ieq $ctx.Exe -and $p.Created -ge $ctx.Since) { $set[$p.Id] = $p }
    }
    do { $n = $set.Count; foreach ($p in $all) { if (!$set.ContainsKey($p.Id) -and $set.ContainsKey($p.Parent) -and $p.Created -ge $set[$p.Parent].Created) { $set[$p.Id] = $p } } } while ($set.Count -ne $n)
    return @($set.Values)
}
function Measure-Memory($ctx) {
    $mb = @(); $count = 0
    foreach ($i in 1..3) { $t = @(Get-Tree $ctx); $mb += ($t | Measure-Object Bytes -Sum).Sum / 1MB; $count = $t.Count; Start-Sleep -Milliseconds 700 }
    return @{ mb = (Median $mb); processes = $count }
}
function Stop-Run($ctx) {
    # Closing politely may fail; the forced stop below is what guarantees that nothing is left for the next browser.
    try { Close-Windows (@(Get-Tree $ctx) | ForEach-Object { $_.Id }) } catch { }
    $end = (Get-Date).AddSeconds(8); $left = $true
    while ($left -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 400; try { $left = [bool]@(Get-Tree $ctx).Count } catch { } }
    foreach ($try in 1..3) {
        try { $t = @(Get-Tree $ctx); if (!$t.Count) { break }; foreach ($p in $t) { try { Stop-Process -Id $p.Id -Force -ErrorAction Stop } catch { } } } catch { }
        Start-Sleep -Milliseconds 500
    }
    Start-Sleep -Seconds 2
}
function Start-Browser($b, $url, $prof) {
    $a = $b.args.Replace('{profile}', $prof).Replace('{url}', $url)
    if ($b.env) { foreach ($e in $b.env.PSObject.Properties) { [Environment]::SetEnvironmentVariable($e.Name, ([string]$e.Value).Replace('{profile}', $prof), 'Process') } }
    try { $psi = New-Object System.Diagnostics.ProcessStartInfo $b.path, $a; $psi.UseShellExecute = $false; return [System.Diagnostics.Process]::Start($psi) }
    finally { if ($b.env) { foreach ($e in $b.env.PSObject.Properties) { [Environment]::SetEnvironmentVariable($e.Name, $null, 'Process') } } }
}
function Invoke-Run($b, $round) {
    $run = '{0}-{1}-{2}' -f $b.name.ToLower(), $round, ([guid]::NewGuid().ToString('N').Substring(0, 6))
    $prof = Join-Path ([IO.Path]::GetTempPath()) "norr-bench-$run"; [void][IO.Directory]::CreateDirectory($prof)
    if ($b.seed) { Copy-Item $b.seed (Join-Path $prof (Split-Path -Leaf $b.seed)) -Recurse -Force }
    $base = "http://localhost:$Port"; $r = [ordered]@{ browser = $b.name; round = $round }
    $since = (Get-Date).AddSeconds(-1); $t0 = [BenchServer]::Now()
    $proc = Start-Browser $b "$base/start.html?run=$run" $prof
    $ctx = @{ Pid = $proc.Id; Since = $since; Exe = $b.path; MatchExe = [bool]$b.matchExe; Profile = "norr-bench-$run" }
    try {
        $e = $server.WaitFor($run, 'painted-start', 30000)
        if (!$e) {
            Write-Host "    $($b.name) öppnade inte sidan själv. Klistra in det här i adressfältet: $base/start.html?run=$run" -ForegroundColor Yellow
            $e = $server.WaitFor($run, 'painted-start', 120000); if (!$e) { throw 'Sidan öppnades aldrig.' }
        } else { $r.startup_ms = $e.Time - $t0 }
        Set-WindowMax (@(Get-Tree $ctx) | ForEach-Object { $_.Id })
        Start-Sleep -Seconds $SettleSeconds
        $m = Measure-Memory $ctx; $r.ram_start_mb = $m.mb; $r.processes = $m.processes
        $c0 = @{}; foreach ($p in Get-Tree $ctx) { $c0[$p.Id] = $p.Cpu }; $w0 = [BenchServer]::Now(); Start-Sleep -Seconds 5
        $d = 0; foreach ($p in Get-Tree $ctx) { $d += $p.Cpu - $(if ($c0.ContainsKey($p.Id)) { $c0[$p.Id] } else { 0 }) }; $r.idle_cpu_pct = 100 * $d / ([BenchServer]::Now() - $w0)

        $server.SetCmd($run, 'suite')
        $s = $server.WaitFor($run, 'suite', 180000); if (!$s) { throw 'Farttestet blev inte klart.' }
        $o = $s.Body | ConvertFrom-Json; if ($o.error) { throw "Fel i farttestet: $($o.error)" }
        foreach ($p in $o.PSObject.Properties) { $r[$p.Name] = $p.Value }
        $a = $server.WaitFor($run, 'painted-after', 120000); if (!$a) { throw 'Laddningstestet blev inte klart.' }
        $load = @(); $fcp = @(); foreach ($i in 1..10) { $l = $server.Find($run, "load-$i").Body | ConvertFrom-Json; $load += $l.load; $fcp += $l.fcp }   # load-0 is a warm-up
        $r.page_load_ms = Median $load; $r.first_paint_ms = Median $fcp
        $info = $a.Body | ConvertFrom-Json; $r.window = "$($info.w)x$($info.h)@$($info.dpr)"
        $v = $server.WaitFor($run, 'version-after', 2000); $r.version = $(if ($v) { ($v.Body | ConvertFrom-Json).version } else { $info.ua })
        Start-Sleep -Seconds $SettleSeconds; $r.ram_after_mb = (Measure-Memory $ctx).mb

        if ($Tabs -gt 0 -and $b.tabs) {
            $ok = $true
            foreach ($i in 1..$Tabs) { [void](Start-Browser $b "$base/article.html?mode=tab&n=$i&run=$run" $prof); if (!$server.WaitFor($run, "tab-$i", 20000)) { $ok = $false; break } }
            if ($ok) { Start-Sleep -Seconds $SettleSeconds; $r.ram_tabs_mb = (Measure-Memory $ctx).mb } else { Write-Host "    Kunde inte öppna flera sidor i $($b.name), så den siffran lämnas tom." -ForegroundColor Yellow }
        }
    } catch { $r.error = $_.Exception.Message; Write-Host "    Misslyckades: $($r.error)" -ForegroundColor Red }
    finally { $server.SetCmd($run, 'done'); Stop-Run $ctx; Remove-Item $prof -Recurse -Force -ErrorAction SilentlyContinue }
    return [pscustomobject]$r
}

$list = @()
foreach ($b in $config) {
    if ($Only -and $Only -notcontains $b.name) { continue }
    if ($b.name -eq 'Norr' -and $NorrExe) {
        $b.paths = @($NorrExe)
        # Every run starts with an empty profile. Without the downloaded filter lists Norr would fetch them again each time, and the test would measure the internet connection.
        $seed = Join-Path $env:LOCALAPPDATA 'Norr\filters'
        if (!(Test-Path (Join-Path $seed 'engine.dat'))) { throw 'Nya Norr har inte hämtat sina filterlistor än. Starta target\release\norr.exe, öppna Annonsblockering och välj Uppdatera nu. Vänta tills det är klart, stäng Norr och kör testet igen.' }
        $b | Add-Member seed $seed -Force
    }
    $path = $b.paths | ForEach-Object { $_.Replace('{here}', $here) } | ForEach-Object { [Environment]::ExpandEnvironmentVariables($_) } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (!$path) { Write-Host "$($b.name) hittades inte och hoppas över." -ForegroundColor Yellow; continue }
    $path = (Resolve-Path $path).ProviderPath
    if ($b.matchExe -and @(Get-ProcTable | Where-Object { $_.Exe -ieq $path }).Count) { throw "$($b.name) är redan öppen. Stäng den och kör testet igen." }
    $b | Add-Member path $path -Force; $list += $b
}
if (!$list.Count) { throw 'Inga webbläsare hittades.' }

$machine = Get-MachineInfo
if ($machine.cpuLoadPct -gt 20) { Write-Host "Datorn är upptagen (processor $($machine.cpuLoadPct)%). Stäng andra program för ett rättvist resultat." -ForegroundColor Yellow }
if ($machine.onBattery) { Write-Host 'Datorn går på batteri, vilket påverkar farten. Sätt i laddaren.' -ForegroundColor Yellow }
Write-Host "Testar $(($list | ForEach-Object { $_.name }) -join ', '): en uppvärmning och $Rounds omgångar. Rör inte mus eller tangentbord." -ForegroundColor Cyan

$server = New-Object BenchServer (Join-Path $here 'www'), $Port
$rows = @(); $started = Get-Date
$out = Join-Path $here 'results'; [void][IO.Directory]::CreateDirectory($out)
$file = Join-Path $out ("{0}-{1}.json" -f $Label, $started.ToString('yyyyMMdd-HHmmss'))
$about = @($list | ForEach-Object { [ordered]@{ name = $_.name; path = $_.path; exeDate = (Get-Item $_.path).LastWriteTime.ToString('yyyy-MM-dd HH:mm'); exeMB = [math]::Round((Get-Item $_.path).Length / 1MB, 1) } })
# Saved after every finished round, so an interruption never costs more than the round it happened in.
function Save-Results($done) {
    $json = [ordered]@{ label = $Label; date = $started.ToString('yyyy-MM-dd HH:mm'); machine = $machine; rounds = $done; planned = $Rounds; tabs = $Tabs; browsers = $about; rows = $rows } | ConvertTo-Json -Depth 6
    [IO.File]::WriteAllText($file, $json, (New-Object Text.UTF8Encoding $true))
}
$done = 0
try {
    foreach ($round in 0..$Rounds) {
        for ($i = 0; $i -lt $list.Count; $i++) {
            $b = $list[($i + $round) % $list.Count]     # the order rotates, so no browser always goes first
            Write-Host ("  {0}  {1}" -f $(if ($round) { "Omgång $round/$Rounds" } else { 'Uppvärmning' }), $b.name)
            $row = Invoke-Run $b $round; if ($round) { $rows += $row }
        }
        if ($round) { $done = $round; Save-Results $done }
    }
} catch {
    Write-Host "Testet avbröts: $($_.Exception.Message)" -ForegroundColor Red
    if ($done) { Write-Host "Resultatet från $done färdiga omgångar är sparat och används i rapporten." -ForegroundColor Yellow }
} finally { $server.Stop() }
if (!$done) { throw 'Ingen omgång blev klar, så det finns inget att visa.' }

& (Join-Path $here 'Make-Report.ps1')
Write-Host "Klart! Öppnar rapporten." -ForegroundColor Green
if ($env:OS -eq 'Windows_NT') { Start-Process (Join-Path $out 'report.html') }
