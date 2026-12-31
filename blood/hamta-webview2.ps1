#requires -Version 5.1
# Lägger WebView2-filerna (header och länkbibliotek) i vendor-mappen som bygget läser.
# Filerna tas från datorns NuGet-cache. Inget laddas ned.
param([string]$Version = '1.0.4370.26', [string[]]$Target = @((Join-Path $PSScriptRoot 'app\vendor'), (Join-Path $PSScriptRoot 'prov\b_webb\vendor')))
$ErrorActionPreference = 'Stop'
$sdk = Join-Path $env:USERPROFILE ".nuget\packages\microsoft.web.webview2\$Version"
$native = Join-Path $sdk 'build\native'
if (-not (Test-Path -LiteralPath $native)) {
    throw "WebView2 SDK $Version finns inte på datorn. Det finns på https://www.nuget.org/packages/Microsoft.Web.WebView2/$Version"
}
foreach ($folder in $Target) {
    foreach ($dir in 'include', 'x64') { New-Item -ItemType Directory -Force -Path (Join-Path $folder $dir) | Out-Null }
    Copy-Item -LiteralPath (Join-Path $native 'include\WebView2.h') -Destination (Join-Path $folder 'include') -Force
    Copy-Item -LiteralPath (Join-Path $native 'x64\WebView2LoaderStatic.lib') -Destination (Join-Path $folder 'x64') -Force
    Copy-Item -LiteralPath (Join-Path $sdk 'LICENSE.txt') -Destination $folder -Force
    "WebView2 SDK $Version finns nu i $folder"
}
