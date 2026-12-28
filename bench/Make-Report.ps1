# Bygger results\report.html av den senaste körningen för varje etikett.
$here = Split-Path -Parent $MyInvocation.MyCommand.Path; $out = Join-Path $here 'results'; $inv = [Globalization.CultureInfo]::InvariantCulture
$metrics = @(
    @('ram_start_mb', 'Minne, en enkel sida', 'MB', 0), @('ram_after_mb', 'Minne efter farttesterna', 'MB', 0), @('ram_tabs_mb', 'Minne med flera tunga sidor öppna', 'MB', 0), @('idle_cpu_pct', 'Processor i vila (100 = en kärna)', '%', 0),
    @('startup_ms', 'Start tills sidan syns', 'ms', 0), @('first_paint_ms', 'Tung sida: första innehållet', 'ms', 0), @('page_load_ms', 'Tung sida: helt laddad', 'ms', 0),
    @('js_sort_objects', 'JavaScript: sortera objekt', 'ms', 0), @('js_numbers', 'JavaScript: räkna', 'ms', 0), @('js_json_text', 'JavaScript: JSON och text', 'ms', 0),
    @('dom_build', 'Bygg 6 000 rader på en sida', 'ms', 0), @('dom_update', 'Ändra och rita om rader', 'ms', 0), @('canvas_draw', 'Rita på canvas', 'ms', 0),
    @('scroll_fps', 'Scrollning', 'fps', 1), @('scroll_slow_pct', 'Långsamma bildrutor vid scrollning', '%', 0))
function Enc($s) { [Net.WebUtility]::HtmlEncode([string]$s) }
function Fmt($v) { if ($null -eq $v) { return '&ndash;' }; $x = [double]$v; $x.ToString($(if ([math]::Abs($x) -ge 100) { '0' } else { '0.0' }), $inv) }
function Med($v) { $s = @($v | Sort-Object); $m = [math]::Floor($s.Count / 2); if ($s.Count % 2) { [double]$s[$m] } else { ([double]$s[$m - 1] + [double]$s[$m]) / 2 } }
function Stat($run, $name, $key) { $v = @($run.rows | Where-Object { $_.browser -eq $name -and !$_.error -and $null -ne $_.$key } | ForEach-Object { [double]$_.$key }); if (!$v.Count) { return $null }; $q = $v | Measure-Object -Minimum -Maximum; @{ med = (Med $v); min = $q.Minimum; max = $q.Maximum } }
$latest = @(Get-ChildItem $out -Filter *.json | Sort-Object Name | ForEach-Object { Get-Content $_.FullName -Raw -Encoding UTF8 | ConvertFrom-Json } | Group-Object label | ForEach-Object { $_.Group | Sort-Object date | Select-Object -Last 1 } | Sort-Object date)
$h = New-Object Text.StringBuilder
[void]$h.Append('<!doctype html><html lang="sv"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Test av Chrome, Brave och Norr</title><style>body{font:15px/1.5 system-ui;margin:2rem auto;max-width:1000px;padding:0 1rem;color:#1d2733}table{border-collapse:collapse;width:100%;margin:1rem 0 2.5rem}th,td{padding:.45rem .7rem;border-bottom:1px solid #dde3e9;text-align:right;font-variant-numeric:tabular-nums}th:first-child,td:first-child{text-align:left}small{color:#66727e;display:block}.b{font-weight:700;background:#e6f4ea}.bad{color:#a12622}.good{color:#176b35}</style><h1>Test av Chrome, Brave och Norr</h1><p>Varje siffra är mittenresultatet av alla omgångar, med lägsta och högsta värdet under. Grönt markerar bäst resultat. Om två intervall överlappar är webbläsarna ungefär lika bra.</p>')
$b = $latest | Where-Object { $_.label -eq 'before' }; $a = $latest | Where-Object { $_.label -eq 'after' }
$both = @(); if ($a -and $b) { $both = @($a.browsers | ForEach-Object { $_.name } | Where-Object { @($b.browsers | ForEach-Object { $_.name }) -contains $_ }) }
foreach ($run in $latest) {
    $names = @($run.browsers | ForEach-Object { $_.name }); $borrowed = @()
    if ($run.label -eq 'after' -and $b) {
        # Browsers that were not run again are shown with their result from the first test.
        $borrowed = @($b.browsers | ForEach-Object { $_.name } | Where-Object { $names -notcontains $_ })
        if ($borrowed.Count) { $names = @($borrowed) + $names; $run = [pscustomobject]@{ label = $run.label; date = $run.date; machine = $run.machine; rounds = $run.rounds; tabs = $run.tabs; rows = @($b.rows | Where-Object { $borrowed -contains $_.browser }) + @($run.rows) } }
    }
    [void]$h.Append("<h2>$(Enc $(switch ($run.label) { 'before' { 'Före' } 'after' { 'Efter' } default { $run.label } })) &middot; $(Enc $run.date)</h2><p>$(Enc $run.machine.cpu), $(Enc $run.machine.ramGB) GB minne, $(Enc $run.machine.os). $($run.rounds) omgångar, $($run.tabs) extra sidor.$(if ($borrowed.Count) { " $(Enc ($borrowed -join ' och ')) kördes inte om, deras siffror kommer från testet före." })</p><table><tr><th>Test</th>" + (($names | ForEach-Object { "<th>$(Enc $_)$(if ($borrowed -contains $_) { '<small>från före</small>' })</th>" }) -join '') + '</tr>')
    foreach ($m in $metrics) {
        $st = @{}; foreach ($n in $names) { $st[$n] = Stat $run $n $m[0] }
        $have = @($names | Where-Object { $st[$_] }); if (!$have.Count) { continue }
        $best = $have | Sort-Object { $st[$_].med } -Descending:([bool]$m[3]) | Select-Object -First 1
        [void]$h.Append("<tr><td>$($m[1])<small>$(if ($m[3]) { 'högre' } else { 'lägre' }) är bättre</small></td>")
        foreach ($n in $names) { $s = $st[$n]; if ($s) { [void]$h.Append("<td$(if ($s.med -eq $st[$best].med) { ' class=b' })>$(Fmt $s.med) $($m[2])<small>$(Fmt $s.min) till $(Fmt $s.max)</small></td>") } else { [void]$h.Append('<td>inte mätt</td>') } }
        [void]$h.Append('</tr>')
    }
    [void]$h.Append('</table><ul>')
    foreach ($n in $names) { $x = @($run.rows | Where-Object { $_.browser -eq $n -and !$_.error }) | Select-Object -Last 1; $f = @($run.rows | Where-Object { $_.browser -eq $n -and $_.error }).Count; $hid = @($run.rows | Where-Object { $_.browser -eq $n -and $_.hidden }).Count
        [void]$h.Append("<li><b>$(Enc $n)</b>: $(Enc $x.version), sidyta $(Enc $x.window)$(if ($f) { ", <span class=bad>$f misslyckade omgångar</span>" })$(if ($hid) { ", <span class=bad>fönstret var dolt i $hid omgångar</span>" })</li>") }
    [void]$h.Append('</ul>')
}
if ($both.Count) {
    [void]$h.Append("<h2>Före och efter</h2><p>Norrs kolumn visar vad ändringarna gjorde. $(if ($both.Count -gt 1) { 'Chrome och Brave är oförändrade, så deras kolumner visar hur mycket resultaten varierar av sig själva.' } else { 'Bara Norr kördes om, så små skillnader kan bero på hur datorn mådde vid de två tillfällena.' })</p>")
    $names = $both
    [void]$h.Append('<table><tr><th>Test</th>' + (($names | ForEach-Object { "<th>$(Enc $_)</th>" }) -join '') + '</tr>')
    foreach ($m in $metrics) {
        [void]$h.Append("<tr><td>$($m[1])</td>")
        foreach ($n in $names) { $x = Stat $b $n $m[0]; $y = Stat $a $n $m[0]
            if (!$x -or !$y) { [void]$h.Append('<td>inte mätt</td>'); continue }
            $apart = ($y.min -gt $x.max) -or ($y.max -lt $x.min); $better = ($y.med -lt $x.med) -xor [bool]$m[3]
            $pct = $(if ($x.med) { ('{0:+0;-0;0}%' -f (100 * ($y.med - $x.med) / $x.med)) } else { '' })
            [void]$h.Append("<td><span$(if ($apart) { if ($better) { ' class=good' } else { ' class=bad' } })>$pct $(if (!$apart) { '(inom felmarginalen)' } elseif ($better) { 'bättre' } else { 'sämre' })</span><small>$(Fmt $x.med) till $(Fmt $y.med) $($m[2])</small></td>") }
        [void]$h.Append('</tr>')
    }
    [void]$h.Append('</table>')
}
[IO.File]::WriteAllText((Join-Path $out 'report.html'), $h.ToString(), (New-Object Text.UTF8Encoding $false))
