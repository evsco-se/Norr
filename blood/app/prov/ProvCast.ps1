#requires -Version 5.1
# Kör del 11 i en egen kopia av Norr-Blood. Produkträdet och det vanliga bygget
# berörs inte. Ingen mDNS, riktig tv, extern Lounge-server eller profil används.
#   .\blood\app\prov\ProvCast.ps1
#   .\blood\app\prov\ProvCast.ps1 -Minneskontroll
param([switch]$Minneskontroll)
$ErrorActionPreference = 'Stop'
$blood = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$repo = [IO.Path]::GetDirectoryName($blood)
$target = Join-Path $blood 'target\provcast'
$tree = Join-Path $target ([guid]::NewGuid().ToString('N'))
$copy = Join-Path $tree 'blood'
$prior = @($env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE)
if (!(Get-Command pwsh -ErrorAction SilentlyContinue)) { throw 'pwsh saknas för det tillfälliga provcertifikatet.' }
foreach ($file in 'app\vendor\include\WebView2.h','app\vendor\x64\WebView2LoaderStatic.lib') {
    if (!(Test-Path -LiteralPath (Join-Path $blood $file))) { throw "Lokal SDK-fil saknas: $file" }
}

New-Item -ItemType Directory -Path $copy | Out-Null
try {
    $env:BLOOD_OFFLINE = '1'
    . (Join-Path $blood 'miljo.ps1')
    $env:TEMP = $env:TMP = $tree
    $env:NORR_PROFILE = Join-Path $tree 'byggprofil'
    New-Item -ItemType Directory -Path $env:NORR_PROFILE | Out-Null
    foreach ($item in 'app','norr','tools','workspace.blood','package.lock','miljo.ps1','bygg.ps1') {
        Copy-Item -LiteralPath (Join-Path $blood $item) -Destination $copy -Recurse
    }
    foreach ($item in 'assets','filters','skills','LICENSE','THIRD-PARTY.txt') {
        Copy-Item -LiteralPath (Join-Path $repo $item) -Destination $tree -Recurse
    }

    # Länka båda provfilerna eller avbryt. Originalen inkluderas av dem.
    $package = Join-Path $copy 'app\package.blood'
    $text = [IO.File]::ReadAllText($package)
    foreach ($name in 'cast','http') {
        $from = '"win/' + $name + '.cpp"'
        if ([regex]::Matches($text, [regex]::Escape($from)).Count -ne 1) {
            throw "Förväntade exakt en förekomst av $from i appens paket."
        }
        $to = if ($name -eq 'cast') { '"prov/cast_local.cpp"' } else { '"prov/lounge_local.cpp"' }
        $text = $text.Replace($from, $to)
    }
    [IO.File]::WriteAllText($package, $text, [Text.UTF8Encoding]::new($false))

    $out = Join-Path $tree 'program'
    $work = Join-Path $tree 'prov'
    & (Join-Path $copy 'bygg.ps1') -Ut $out -Minneskontroll:$Minneskontroll
    $exe = Join-Path $out 'norr-blood.exe'
    & (Join-Path $copy 'app\prov\Genomgang.ps1') -Program $exe -Arbete $work -Del 11 -ProvCast
    if ($LASTEXITCODE) { throw 'TV-provet misslyckades.' }
    Copy-Item -LiteralPath (Join-Path $work 'del11\cast.png') -Destination (Join-Path $target 'cast.png') -Force
} finally {
    $env:TEMP, $env:TMP, $env:NORR_PROFILE, $env:BLOOD_OFFLINE = $prior
    # Radera endast den nya, direkt underordnade provkopian. Kontrollera
    # både roten och kopian på nytt, även om miljöskriptet avbröt bygget.
    $root = (Resolve-Path -LiteralPath $target).ProviderPath
    $actual = (Resolve-Path -LiteralPath $tree).ProviderPath
    $expectedRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\target\provcast'))
    $link = [IO.FileAttributes]::ReparsePoint
    if ($root -eq $expectedRoot -and $actual -eq $tree -and [IO.Path]::GetDirectoryName($actual) -eq $root -and
        !([IO.File]::GetAttributes($root) -band $link) -and !([IO.File]::GetAttributes($actual) -band $link)) {
        Remove-Item -LiteralPath $actual -Recurse -Force
    } else {
        Write-Warning 'Provkatalogens sökväg har ändrats. Ingen automatisk rensning genomfördes.'
    }
}
