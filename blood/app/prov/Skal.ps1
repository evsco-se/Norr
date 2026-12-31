#requires -Version 5.1
# Bygger C++-skiktet med minneskontroll (AddressSanitizer) och matar det med slumpade indata.
#
#   powershell -ExecutionPolicy Bypass -File blood\app\prov\Skal.ps1
#
# Fyra processer med var sitt frö körs samtidigt. Inget fönster visas och inget laddas ned.
param([int]$Sekunder = 30, [int]$Fro = 1, [string]$Arbete = (Join-Path $PSScriptRoot '..\..\target\skal'))
. (Join-Path $PSScriptRoot '..\..\miljo.ps1')
New-Item -ItemType Directory -Force -Path $Arbete | Out-Null
$Arbete = (Resolve-Path -LiteralPath $Arbete).Path; $app = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$exe = Join-Path $Arbete 'skal.exe'
$filer = @('window', 'draw', 'web', 'system', 'assets', 'hello', 'http', 'cast' | ForEach-Object { "$app\win\$_.cpp" }) + "$PSScriptRoot\skal.cpp"
$lib = 'WebView2LoaderStatic', 'user32', 'gdi32', 'ole32', 'oleaut32', 'advapi32', 'shell32', 'version', 'd2d1', 'dwrite', 'windowscodecs', 'dwmapi', 'comctl32', 'comdlg32', 'shlwapi', 'crypt32', 'winhttp', 'uuid', 'runtimeobject', 'bcrypt', 'ws2_32', 'secur32', 'dnsapi' | ForEach-Object { "-l$_" }
& clang++ '-std=c++20' -O1 -g '-fsanitize=address' -DUNICODE -D_UNICODE -Wno-missing-field-initializers -Wno-missing-designated-field-initializers "-I$app\vendor\include" @filer "-L$app\vendor\x64" @lib -o $exe
if ($LASTEXITCODE) { throw 'Provet gick inte att bygga.' }
# Minneskontrollens DLL ligger i LLVM:s mapp.
$dll = Get-ChildItem (Join-Path $env:ProgramFiles 'LLVM\lib\clang') -Recurse -Filter 'clang_rt.asan_dynamic-x86_64.dll' | Select-Object -First 1
if ($dll) { $env:Path = "$($dll.DirectoryName);$env:Path" }
$med = Start-Process $exe -ArgumentList 'fel' -NoNewWindow -PassThru -Wait -RedirectStandardError (Join-Path $Arbete 'medvetet.fel')
if (-not $med.ExitCode) { throw 'Minneskontrollen märkte inte ett avsiktligt fel.' }
$bild = Join-Path $Arbete 'ikon.png'
[IO.File]::WriteAllBytes($bild, [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAgMAAABinRfyAAAADFBMVEUAAAAYR7T/yTzuNyhpYeSjAAAAAXRSTlMAQObYZgAAAFtJREFUeAEBUACv/wAFVVVQABVVVVQAVVaVVQBVWqVVAFVqqVUAVaqqVQBWq+qVAFqv+qUAWq/6pQBWq+qVAFWqqlUAVWqpVQBVWqVVAFVWlVUAFVVVVAAFVVVQa+0cZw3JmSAAAAAASUVORK5CYII='))
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$prov = foreach ($n in 0..3) {
    $svar = Join-Path $Arbete "svar$n.txt"
    $p = Start-Process $exe -ArgumentList ($Fro + $n), $Sekunder, "`"$bild`"" -NoNewWindow -PassThru -RedirectStandardOutput $svar -RedirectStandardError "$svar.fel"
    $null = $p.Handle
    [pscustomobject]@{ P = $p; Svar = $svar }
}
$fel = 0
foreach ($p in $prov) {
    $p.P.WaitForExit()
    Get-Content -LiteralPath $p.Svar -Encoding UTF8
    if ($p.P.ExitCode) { $fel++; "kod $($p.P.ExitCode)"; Get-Content -LiteralPath "$($p.Svar).fel" -Encoding UTF8 -TotalCount 40 }
}
exit $fel
