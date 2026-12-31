#requires -Version 5.1
# Bygger och hämtar det som mätningen behöver men som saknas. Kor.ps1 kör det här först.
# Det som redan finns rörs inte. Saknas allt hämtas Speedometer (13 MB) och Rust-paketen.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\rust.ps1"
$arbete = "$PSScriptRoot\arbete"; New-Item -ItemType Directory -Force -Path "$arbete\motor", "$arbete\nedladdat" | Out-Null

function Invoke-Bygge([string]$mapp, [string]$kommando, [string]$fil) {
    if (Test-Path -LiteralPath $fil) { return }
    Write-Host "Bygger $fil"
    Push-Location $mapp
    # Via cmd, för PowerShell 5.1 gör annars om vanliga utskrifter från byggverktygen till fel.
    try { cmd /c "$kommando 2>&1" | Select-Object -Last 5 | Out-Host; $kod = $LASTEXITCODE } finally { Pop-Location }
    if ($kod -or -not (Test-Path -LiteralPath $fil)) { throw "Bygget misslyckades: $kommando" }
}
Invoke-Bygge $rot 'cargo build --locked --release' "$rot\target\release\norr_core.dll"
Invoke-Bygge $rot 'cargo build --locked --release --manifest-path launcher\Cargo.toml --target-dir target' "$rot\target\release\norr.exe"
Invoke-Bygge "$rot\blood\facit\rust" 'cargo build --locked --release' "$rot\blood\facit\rust\target\release\norr-facit.exe"
Invoke-Bygge "$rot\blood\tools" "blood build tools.filter.main --release -o `"$arbete\motor\facit-blood.exe`"" "$arbete\motor\facit-blood.exe"
if (-not (Test-Path "$rot\blood\target\norr-blood\norr-blood.exe")) { & "$rot\blood\bygg.ps1" }

# Speedometer 3.1 från WebKits repo, låst till en bestämd version. Bara sidan och dess filer packas upp.
if (-not (Test-Path "$arbete\speedometer\index.html")) {
    $zip = "$arbete\nedladdat\speedometer-3.1.zip"
    if (-not (Test-Path $zip)) {
        Write-Host 'Hämtar Speedometer 3.1 (13 MB)'
        $ProgressPreference = 'SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
        Invoke-WebRequest 'https://codeload.github.com/WebKit/Speedometer/zip/1386415be8fef2f6b6bbdbe1828872471c5d802a' -OutFile "$zip.del" -UseBasicParsing
        Move-Item "$zip.del" $zip
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $ny = "$arbete\speedometer-ny-$PID"; $arkiv = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($post in $arkiv.Entries) {
            if ($post.FullName -match '\.\.|[:\\]' -or $post.FullName -notmatch '^[^/]+/(index\.html|LICENSE|resources/.*[^/])$') { continue }
            $mal = Join-Path $ny $Matches[1]
            New-Item -ItemType Directory -Force -Path (Split-Path $mal) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($post, $mal)
        }
    } finally { $arkiv.Dispose() }
    Move-Item $ny "$arbete\speedometer"
}
