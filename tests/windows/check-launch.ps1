#requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory)][string]$NewExe)

$ErrorActionPreference = 'Stop'
if (!('System.Security.Cryptography.ProtectedData' -as [type])) { Add-Type -AssemblyName System.Security }
$exe = (Get-Item -LiteralPath $NewExe).FullName
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$tag = 'norr-launch-' + [guid]::NewGuid().ToString('N')
$folder = Join-Path $temp $tag
$utf8 = [Text.UTF8Encoding]::new($false)
$owned = [Collections.Generic.List[Diagnostics.Process]]::new()
$normal = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Parse('127.0.0.1'),0)
$other = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Parse('127.0.0.2'),0)

function Start-LaunchCheck($Url, [switch]$NewWindow) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.WorkingDirectory = Split-Path -Parent $exe
    $start.UseShellExecute = $false
    $start.Arguments = if ($NewWindow) { "--new-window $Url" } else { $Url }
    foreach ($key in @($start.EnvironmentVariables.Keys)) {
        if ($key -match '^(NORR_|WEBVIEW2_)') { $start.EnvironmentVariables.Remove($key) }
    }
    $start.EnvironmentVariables['NORR_PROFILE'] = $folder
    $process = [Diagnostics.Process]::Start($start)
    $owned.Add($process)
    return $process
}

# Each local page reports visibility and whether it could read an earlier
# marker for this exact origin. The test only sends a yes/no value to loopback.
function Wait-LaunchPage($Window, $Listener, $Page, $Expected, [switch]$Incognito) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $caption = if ($Incognito) { 'Inkognito *Norr' } else { "Check-$Page *Norr" }
    $marker = if ($Incognito) { 'private' } else { 'regular' }
    $prefix = "/$tag/$Page"
    $seen = $false
    while ($timer.ElapsedMilliseconds -lt 15000) {
        $Window.Refresh()
        if ($Window.HasExited) { throw "Window exited before page $Page." }
        if ($seen -and $Window.MainWindowHandle -ne [IntPtr]::Zero -and $Window.MainWindowTitle -like $caption) {
            return $Window.MainWindowHandle
        }
        if (!$Listener.Pending()) { Start-Sleep -Milliseconds 30; continue }
        $client = $Listener.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 1000
            $client.SendTimeout = 1000
            $stream = $client.GetStream()
            $reader = [IO.StreamReader]::new($stream,[Text.Encoding]::ASCII)
            $request = $reader.ReadLine()
            if (!$request) { continue }
            $rightHost = $false
            while ($line = $reader.ReadLine()) {
                if ($line -eq "Host: $($Listener.LocalEndpoint)") { $rightHost = $true }
            }
            if (!$rightHost) { continue }
            $path = $request.Split(' ')[1]
            $body = ''
            if ($path -ceq $prefix) {
                $body = @"
<!doctype html><title>Check-$Page</title><link rel="icon" href="data:,">
<p>Local Norr launch check $Page</p><script>
addEventListener('load', () => requestAnimationFrame(() => requestAnimationFrame(() => {
  const prior = localStorage.getItem('$tag') === 'regular' ? 'yes' : 'no';
  localStorage.setItem('$tag', '$marker');
  if (!document.hidden) fetch('$prefix/ready/' + prior);
})));
</script>
"@
            } elseif ($path.StartsWith("$prefix/ready/")) {
                if ($path -cne "$prefix/ready/$Expected") { throw "Wrong storage isolation on page $Page." }
                $seen = $true
            }
            $reply = "HTTP/1.1 200 OK" + [Environment]::NewLine +
                "Content-Type: text/html; charset=utf-8" + [Environment]::NewLine +
                "Cache-Control: no-store" + [Environment]::NewLine +
                "Connection: close" + [Environment]::NewLine + [Environment]::NewLine + $body
            $bytes = $utf8.GetBytes($reply)
            $stream.Write($bytes,0,$bytes.Length)
        } catch [IO.IOException] {
            # Chromium can open an extra connection without sending a request.
        } finally { $client.Dispose() }
    }
    throw "Timeout waiting for page $Page, matching title and visible callback."
}

function Assert-LinkTransfer($Root, $Handle, $Url, $Page) {
    $sender = Start-LaunchCheck $Url
    if (!$sender.WaitForExit(5500) -or $sender.ExitCode -ne 0) { throw "Handoff failed for page $Page." }
    if ((Wait-LaunchPage $Root $normal $Page yes) -ne $Handle) { throw 'Original window was replaced.' }
}

function Close-LaunchWindow($Window) {
    $Window.Refresh()
    if ($Window.HasExited -or !$Window.CloseMainWindow() -or !$Window.WaitForExit(7000) -or $Window.ExitCode -ne 0) {
        throw 'Norr did not close normally.'
    }
}

function Wait-LaunchShutdown {
    $arg = '(?:^|\s)"?--user-data-dir="?' + [regex]::Escape($folder) + '\\WebView2"?(?:\s|$)'
    $query = "SELECT CommandLine FROM Win32_Process WHERE Name='msedgewebview2.exe' AND CommandLine LIKE '%$tag%'"
    foreach ($tryNumber in 1..24) {
        Start-Sleep -Milliseconds 250
        if (!(Get-CimInstance -Query $query | Where-Object { $_.CommandLine -match $arg })) { return }
    }
    throw 'WebView2 processes still reference the temporary profile.'
}

function Read-LaunchData($File) {
    $data = [Security.Cryptography.ProtectedData]::Unprotect(
        [IO.File]::ReadAllBytes((Join-Path $folder $File)), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    return ($utf8.GetString($data) | ConvertFrom-Json)
}

[void](New-Item -ItemType Directory -Path $folder)
try {
    # Keep the built-in filters, skip downloading updates in this throwaway profile.
    [IO.File]::WriteAllText((Join-Path $folder 'settings.json'),'{"filter_updates":false,"startup":"home"}',$utf8)
    $normal.Start()
    $other.Start()
    $a = "http://$($normal.LocalEndpoint)/$tag"
    $b = "http://$($other.LocalEndpoint)/$tag"
    $root = Start-LaunchCheck "$a/1"
    $first = Wait-LaunchPage $root $normal 1 no
    Assert-LinkTransfer $root $first "$a/2" 2
    $second = Start-LaunchCheck "$b/3" -NewWindow
    $handle = Wait-LaunchPage $second $other 3 no
    $root.Refresh()
    if ($handle -eq $first -or $root.HasExited -or $root.MainWindowHandle -ne $first) { throw 'Expected two live windows.' }
    Close-LaunchWindow $second
    Close-LaunchWindow $root
    Wait-LaunchShutdown
    $session = Read-LaunchData 'session.dpapi'
    if (($session.tabs.url -join ',') -cne "$a/1,$a/2" -or $session.active -ne 1) { throw 'Unexpected first-window session.' }

    # Reuse the identical origin and port after adding a real encrypted rule.
    $rules = [Security.Cryptography.ProtectedData]::Protect(
        $utf8.GetBytes('{"domains":["127.0.0.2"]}'), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    [IO.File]::WriteAllBytes((Join-Path $folder 'private-domains.dpapi'),$rules)
    $root = Start-LaunchCheck "$b/4"
    $first = Wait-LaunchPage $root $other 4 no -Incognito
    # A second host must remain ordinary even when the selected tab is private.
    Assert-LinkTransfer $root $first "$a/5" 5
    Close-LaunchWindow $root
    Wait-LaunchShutdown
    $session = Read-LaunchData 'session.dpapi'
    $history = Read-LaunchData 'history.dpapi'
    if (($session.tabs.url -join ',') -cne "$a/5" -or $history.entries.url -contains "$b/4") {
        throw 'Unexpected session or private history entry.'
    }
    foreach ($url in "$a/1","$a/2","$b/3","$a/5") {
        if ($history.entries.url -notcontains $url) { throw 'Missing regular test history.' }
    }

    # Check that the ordinary marker really persisted and was not overwritten
    # by the private page even though both ran on the same origin.
    Remove-Item -LiteralPath (Join-Path $folder 'private-domains.dpapi')
    $root = Start-LaunchCheck "$b/6"
    [void](Wait-LaunchPage $root $other 6 yes)
    Close-LaunchWindow $root
    Wait-LaunchShutdown
} finally {
    $normal.Stop()
    $other.Stop()
    foreach ($child in $owned) {
        try {
            if (!$child.HasExited) {
                [void]$child.CloseMainWindow()
                if (!$child.WaitForExit(3000)) { $child.Kill(); [void]$child.WaitForExit(3000) }
            }
        } finally { $child.Dispose() }
    }
    $resolved = (Resolve-Path -LiteralPath $folder -ErrorAction SilentlyContinue).ProviderPath
    if ($tag -match '^norr-launch-[a-f0-9]{32}$' -and $resolved -eq (Join-Path $temp $tag) -and
        !((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        foreach ($attempt in 1..8) {
            try { Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop; break }
            catch { if ($attempt -eq 8) { throw }; Start-Sleep -Milliseconds 400 }
        }
    } else { throw 'Refusing to remove an unexpected temporary profile path.' }
}
Write-Output 'PASS: two tabs, independent --new-window, private rule, isolated storage, session, history and shutdown.'
