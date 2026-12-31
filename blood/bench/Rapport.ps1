#requires -Version 5.1
# Gör tabeller av en mätomgång. Median, och inom parentes första och tredje kvartilen.
#   powershell -ExecutionPolicy Bypass -File blood\bench\Rapport.ps1 -Omgang fas4
# Skriver radata\<omgång>\tabeller.md och lägger samma tabeller mellan märkena i RESULTAT.md.
param([Parameter(Mandatory)][string]$Omgang)
$ErrorActionPreference = 'Stop'
$mapp = Join-Path $PSScriptRoot "radata\$Omgang"
$sv = [Globalization.CultureInfo]::GetCultureInfo('sv-SE'); $c = [Globalization.CultureInfo]::InvariantCulture

# Varv 0 är uppvärmning och räknas inte.
$tal = @{}; $enheter = @{}
foreach ($rad in Get-ChildItem "$mapp\*" -Include matningar.csv, bygg.csv | ForEach-Object { [IO.File]::ReadAllLines($_.FullName) | Select-Object -Skip 1 }) {
    $f = $rad.Split(';')
    if ($f[2] -eq '0') { continue }
    $nyckel = "$($f[1]);$($f[6]);$($f[4]);$($f[5])"
    if (-not $tal.ContainsKey($nyckel)) { $tal[$nyckel] = New-Object Collections.Generic.List[double] }
    $tal[$nyckel].Add([double]::Parse($f[7], $c)); $enheter["$($f[1]);$($f[6])"] = $f[8]
}
function Get-Kvartil([double[]]$x, [double]$del) {
    $p = ($x.Count - 1) * $del; $i = [math]::Floor($p)
    if ($i + 1 -ge $x.Count) { return $x[$i] }
    $x[$i] + ($p - $i) * ($x[$i + 1] - $x[$i])
}
function Get-Matt([string]$nyckel) {
    if (-not $tal.ContainsKey($nyckel)) { return $null }
    $x = [double[]]($tal[$nyckel] | Sort-Object)
    [pscustomobject]@{ Antal = $x.Count; Median = Get-Kvartil $x 0.5; Q1 = Get-Kvartil $x 0.25; Q3 = Get-Kvartil $x 0.75 }
}
function Format-Tal([double]$v) {
    $d = if ([math]::Abs($v) -ge 100) { 0 } elseif ([math]::Abs($v) -ge 10) { 1 } else { 2 }
    if ($v -eq [math]::Floor($v)) { $d = 0 }
    $v.ToString("N$d", $sv)
}
function Format-Matt($m) {
    if (-not $m) { return '–' }
    if ($m.Q1 -eq $m.Q3) { return Format-Tal $m.Median }
    "$(Format-Tal $m.Median) ($(Format-Tal $m.Q1)–$(Format-Tal $m.Q3))"
}
# Skillnader som ryms inom spridningen räknas som oavgjort.
function Compare-Matt($a, $b, [bool]$mer) {
    if (-not $a -or -not $b) { return '–' }
    if ($a.Q1 -le $b.Q3 -and $b.Q1 -le $a.Q3) { return 'oavgjort' }
    $ord = if (($b.Median -gt $a.Median) -eq $mer) { 'bättre' } else { 'sämre' }
    $andel = if ($a.Median) { " ({0:+0;-0} %)" -f (100 * ($b.Median - $a.Median) / $a.Median) } else { '' }
    "**$ord**$andel"
}
$ut = New-Object Collections.Generic.List[string]
function Add-Tabell([string]$rubrik, [string[]]$namn, [bool]$mer, $rader) {
    $ut.Add("### $rubrik"); $ut.Add('')
    $ut.Add("| | $($namn -join ' | ') | Norr-Blood mot Norr |"); $ut.Add('|---' * ($namn.Count + 2) + '|')
    foreach ($r in $rader) {
        $m = foreach ($n in $namn) { , (Get-Matt "$($r.k);$n;$(if ($n -eq 'Chrome') { 'av' } else { $r.b })") }
        $celler = foreach ($x in $m) { Format-Matt $x }
        $storst = if ($r.ContainsKey('mer')) { $r.mer } else { $mer }
        $ut.Add("| $($r.t), $($enheter[$r.k]) | $($celler -join ' | ') | $(Compare-Matt $m[$namn.IndexOf('Norr')] $m[$namn.IndexOf('Norr-Blood')] $storst) |")
    }
    $ut.Add('')
}
$alla = 'Chrome', 'Brave', 'Norr', 'Norr-Blood'; $norr = 'Norr', 'Norr-Blood'
Add-Tabell 'Starttid (lägre är bättre)' $alla $false @(
    @{ t = 'Första starten med ny profil'; k = 'start;forsta_laddad'; b = 'på' }
    @{ t = 'Upprepad start'; k = 'start;upprepad_laddad'; b = 'på' })
$sidor = @(@('Enkel text', 'text'), @('Många bilder', 'bilder'), @('Tung JavaScript', 'js'), @('Många annonsanrop', 'annonser'))
Add-Tabell 'Sidladdning med annonsblockering (lägre är bättre)' $alla $false ($sidor | ForEach-Object { @{ t = $_[0]; k = "sidor;$($_[1])_klar"; b = 'på' } })
Add-Tabell 'Sidladdning utan annonsblockering (lägre är bättre)' $alla $false ($sidor | ForEach-Object { @{ t = $_[0]; k = "sidor;$($_[1])_klar"; b = 'av' } })
Add-Tabell 'Minne och vila, alla processer tillsammans (lägre är bättre)' $alla $false @(
    @{ t = 'RAM, 1 flik'; k = 'minne;1flik_ram'; b = 'på' }, @{ t = 'RAM, 10 flikar'; k = 'minne;10flikar_ram'; b = 'på' }
    @{ t = 'RAM, 10 flikar efter 5 minuters vila'; k = 'minne;10flikar_vila_ram'; b = 'på' }
    @{ t = 'Reserverat minne, 1 flik'; k = 'minne;1flik_reserverat'; b = 'på' }, @{ t = 'Reserverat minne, 10 flikar'; k = 'minne;10flikar_reserverat'; b = 'på' }
    @{ t = 'Reserverat minne efter vila'; k = 'minne;10flikar_vila_reserverat'; b = 'på' }
    @{ t = 'Processer, 10 flikar'; k = 'minne;10flikar_processer'; b = 'på' }, @{ t = 'Processor i vila, 10 flikar'; k = 'vila;cpu_10flikar'; b = 'på' })
Add-Tabell 'Speedometer 3 (högre är bättre)' $alla $true @(@{ t = 'Resultat'; k = 'speedometer;poang'; b = 'på' })
Add-Tabell 'Annonsblockering på testsidan' $alla $true @(
    @{ t = 'Stoppade annonsanrop'; k = 'blockering;annonsanrop_stoppade'; b = 'på' }, @{ t = 'Dolda annonsytor'; k = 'blockering;annonsytor_dolda'; b = 'på' }
    @{ t = 'Riktiga anrop som stoppades'; k = 'blockering;akta_anrop_stoppade'; b = 'på'; mer = $false }, @{ t = 'Riktigt innehåll som doldes'; k = 'blockering;innehall_dolt'; b = 'på'; mer = $false })
if ($tal.ContainsKey('motor;tid_per_adress;Norr;på') -or $tal.ContainsKey('motor;tid_per_adress;Norr;av')) {
    $b = if ($tal.ContainsKey('motor;tid_per_adress;Norr;på')) { 'på' } else { 'av' }
    Add-Tabell 'Filtermotorn för sig (lägre är bättre)' $norr $false @(
        @{ t = 'Tid för en adress'; k = 'motor;tid_per_adress'; b = $b }, @{ t = 'Läsa in listorna från text'; k = 'motor;listor_fran_text'; b = $b }
        @{ t = 'Öppna ett färdigt index'; k = 'motor;fardigt_index'; b = $b }, @{ t = 'Indexets storlek på disk'; k = 'motor;index_storlek'; b = $b }
        @{ t = 'Eget minne'; k = 'motor;privat_minne'; b = $b }, @{ t = 'Minne som används, med index'; k = 'motor;arbetsmangd'; b = $b })
    $ut.Add("Svaren jämfördes för $(Format-Tal (Get-Matt "motor;adresser;Norr-Blood;$b").Median) adresser. Olika svar: $(Format-Tal (Get-Matt "motor;olika_svar;Norr-Blood;$b").Median)."); $ut.Add('')
}
if ($tal.ContainsKey('bygg;byggtid;Norr;på')) {
    Add-Tabell 'Bygge och storlek (lägre är bättre)' $norr $false @(
        @{ t = 'Byggtid från tom mapp'; k = 'bygg;byggtid'; b = 'på' }, @{ t = 'Program och filterlistor på disk'; k = 'bygg;program'; b = 'på' })
}
$antal = $tal.GetEnumerator() | Where-Object { $_.Key -notmatch '^motor;(adresser|olika)' } | Group-Object { ($_.Key.Split(';'))[0] } | ForEach-Object { "$($_.Name) $(($_.Group | ForEach-Object { $_.Value.Count } | Measure-Object -Minimum).Minimum)" }
$ut.Add('Chrome har ingen inbyggd annonsblockering. Dess siffror är därför utan blockering i alla tabeller.'); $ut.Add('')
$ut.Add("Antal mätningar bakom varje median: $(($antal | Sort-Object) -join ', ')."); $ut.Add('')
$text = $ut -join "`n"
$utf8 = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText("$mapp\tabeller.md", $text, $utf8)
$fil = Join-Path $PSScriptRoot 'RESULTAT.md'
if (Test-Path -LiteralPath $fil) {
    $gammal = [IO.File]::ReadAllText($fil)
    $a = '<!-- tabeller börjar -->'; $z = '<!-- tabeller slutar -->'
    $i = $gammal.IndexOf($a); $j = $gammal.IndexOf($z)
    if ($i -ge 0 -and $j -gt $i) { [IO.File]::WriteAllText($fil, $gammal.Substring(0, $i + $a.Length) + "`n`n" + $text + $gammal.Substring($j), $utf8) }
}
"Tabellerna finns i $mapp\tabeller.md"
