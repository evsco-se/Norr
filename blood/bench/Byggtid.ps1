#requires -Version 5.1
# Mäter byggtid och storlek för de två Norr-versionerna. Varje bygge är ett release-bygge från en tom mapp.
#   powershell -ExecutionPolicy Bypass -File blood\bench\Byggtid.ps1 -Omgang fas4
# Paketen ska redan vara hämtade. Inget laddas ned, och de vanliga byggena i target rörs inte.
param([Parameter(Mandatory)][string]$Omgang, [int]$Varv = 10)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\rust.ps1"
$arbete = "$PSScriptRoot\arbete\bygg"; $ut = "$PSScriptRoot\radata\$Omgang\bygg.csv"
$c = [Globalization.CultureInfo]::InvariantCulture
New-Item -ItemType Directory -Force -Path $arbete, (Split-Path $ut) | Out-Null

$bygg = @{
    'Norr' = {
        param($mapp)
        cmd /c "cargo build --locked --offline --release --target-dir `"$mapp`" 2>&1" | Set-Content "$arbete\norr.log"
        if ($LASTEXITCODE) { throw "Norr gick inte att bygga, se $arbete\norr.log" }
        cmd /c "cargo build --locked --offline --release --manifest-path launcher\Cargo.toml --target-dir `"$mapp`" 2>&1" | Add-Content "$arbete\norr.log"
        if ($LASTEXITCODE) { throw "Startprogrammet gick inte att bygga, se $arbete\norr.log" }
        "$mapp\release\norr.exe", "$mapp\release\norr_core.dll"
    }
    'Norr-Blood' = {
        param($mapp)
        Push-Location "$rot\blood\app"
        try { cmd /c "blood build main.blood --release --db `"$mapp\db`" -o `"$mapp\norr-blood.exe`" 2>&1" | Set-Content "$arbete\norr-blood.log" } finally { Pop-Location }
        if ($LASTEXITCODE) { throw "Norr-Blood gick inte att bygga, se $arbete\norr-blood.log" }
        $p = Start-Process "$mapp\norr-blood.exe" -ArgumentList '--build-filters', "`"$rot\filters`"", "`"$mapp\filter.dat`"" -Wait -PassThru
        if ($p.ExitCode) { throw 'Filterlistorna gick inte att bygga.' }
        "$mapp\norr-blood.exe", "$mapp\filter.dat"
    }
}
if (-not (Test-Path $ut)) { [IO.File]::WriteAllText($ut, "tid;test;varv;ordning;webblasare;blockering;matt;varde;enhet;skarm`n") }
$slump = New-Object Random 20261231
Push-Location $rot
try {
    for ($v = 1; $v -le $Varv; $v++) {
        $i = 0
        foreach ($namn in ('Norr', 'Norr-Blood' | Sort-Object { $slump.Next() })) {
            $mapp = "$arbete\$namn-$PID-$v"; New-Item -ItemType Directory -Path $mapp | Out-Null
            $klocka = [Diagnostics.Stopwatch]::StartNew()
            $filer = & $bygg[$namn] $mapp
            $tid = $klocka.Elapsed.TotalSeconds
            $matt = [ordered]@{ byggtid = @($tid, 's'); program = @(((Get-Item $filer | Measure-Object Length -Sum).Sum / 1MB), 'MB') }
            foreach ($m in $matt.Keys) {
                [IO.File]::AppendAllText($ut, (@((Get-Date -Format s), 'bygg', $v, $i, $namn, 'på', $m, $matt[$m][0].ToString('0.###', $c), $matt[$m][1], '-') -join ';') + "`n")
            }
            "{0:HH:mm:ss}  varv {1}  {2}: {3:n1} s" -f (Get-Date), $v, $namn, $tid
            Remove-Item -LiteralPath $mapp -Recurse -Force
            $i++
        }
    }
} finally { Pop-Location }
