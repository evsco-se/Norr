#requires -Version 5.1
# Kör de tre proven från fas 1: hello world, fönster med WebView2, meddelanden och stoppad begäran.
#   powershell -File blood\prov\prov.ps1
# Profilen är en ny tillfällig mapp. Din riktiga Norr-profil används aldrig.
param([string]$Work = (Join-Path ([IO.Path]::GetTempPath()) ('norr-blood-prov-' + [guid]::NewGuid().ToString('N'))))
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '..\miljo.ps1')
New-Item -ItemType Directory -Force -Path $Work | Out-Null
$web = Join-Path $PSScriptRoot 'b_webb'
if (-not (Test-Path (Join-Path $web 'vendor\include\WebView2.h'))) { & (Join-Path $PSScriptRoot '..\hamta-webview2.ps1') }

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class ProofWindow {
  public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr w, IntPtr dc, uint flags);
}
'@
[void][ProofWindow]::SetProcessDPIAware()
function Save-Window([Diagnostics.Process]$Process, [string]$Path) {
    $Process.Refresh()
    if ($Process.MainWindowHandle -eq [IntPtr]::Zero) { Write-Warning 'Inget fönster att fotografera.'; return }
    $r = New-Object ProofWindow+R
    [void][ProofWindow]::GetWindowRect($Process.MainWindowHandle, [ref]$r)
    $image = New-Object Drawing.Bitmap ($r.Ri - $r.L), ($r.B - $r.T)
    $g = [Drawing.Graphics]::FromImage($image); $dc = $g.GetHdc()
    [void][ProofWindow]::PrintWindow($Process.MainWindowHandle, $dc, 2)
    $g.ReleaseHdc($dc); $g.Dispose(); $image.Save($Path, [Drawing.Imaging.ImageFormat]::Png); $image.Dispose()
}
function Invoke-Proof([string]$Exe, [string]$Url, [string]$Name, [int]$ShotAfterMs) {
    $out = Join-Path $Work "$Name.txt"
    $p = Start-Process $Exe -ArgumentList @($Url, "`"$(Join-Path $Work "profil-$Name")`"") -PassThru -NoNewWindow -RedirectStandardOutput $out -RedirectStandardError "$out.fel"
    $null = $p.Handle # behövs för att ExitCode ska gå att läsa
    Start-Sleep -Milliseconds $ShotAfterMs
    if (-not $p.HasExited) { Save-Window $p (Join-Path $Work "$Name.png") }
    if (-not $p.WaitForExit(60000)) { $p.Kill(); throw "$Name svarade inte." }
    Get-Content $out -Encoding UTF8; Get-Content "$out.fel" -Encoding UTF8
    return "$Name EXIT=$($p.ExitCode)"
}

$failed = @()
"== a) hello world"
Push-Location (Join-Path $PSScriptRoot 'a_hello')
blood build a_hello.main -o "$Work\hello.exe"; if ($LASTEXITCODE) { $failed += 'a-bygge' } else { & "$Work\hello.exe"; if ($LASTEXITCODE) { $failed += 'a' } }
Pop-Location

Push-Location $web
blood test; if ($LASTEXITCODE) { $failed += 'tester' }
foreach ($main in 'window', 'messages') { blood build "webproof.$main.main" -o "$Work\$main.exe"; if ($LASTEXITCODE) { Pop-Location; throw "webproof.$main gick inte att bygga." } }
Pop-Location

"== b) fönster och lokal fil"
$local = ([Uri](Join-Path $web 'pages\lokal.html')).AbsoluteUri
$b = Invoke-Proof "$Work\window.exe" $local 'window' 4000; $b
if (@($b)[-1] -ne 'window EXIT=0') { $failed += 'b' }

"== c) meddelanden och stoppad begäran"
$log = Join-Path $Work 'server.log'; $null = New-Item -ItemType File -Force $log
$info = New-Object Diagnostics.ProcessStartInfo 'python', "-I `"$PSScriptRoot\server.py`" `"$web\pages`" `"$log`""
$info.UseShellExecute = $false; $info.RedirectStandardOutput = $true; $info.CreateNoWindow = $true
$server = [Diagnostics.Process]::Start($info)
try {
    $port = $server.StandardOutput.ReadLine()
    $c = Invoke-Proof "$Work\messages.exe" "http://127.0.0.1:$port/" 'messages' 3000; $c
    if (@($c)[-1] -ne 'messages EXIT=0') { $failed += 'c' }
} finally { $server.Kill() }
$reached = @(Get-Content $log)
"Nådde servern: $($reached -join ', ')"
if ($reached -match 'annons') { $failed += 'c: en stoppad begäran nådde servern' }
if ($reached -notcontains '/tillaten.js') { $failed += 'c: den tillåtna begäran kom inte fram' }

"Filer: $Work"
if ($failed) { "MISSLYCKADES: $($failed -join '; ')"; exit 1 }
'ALLA PROV KLARADE'
