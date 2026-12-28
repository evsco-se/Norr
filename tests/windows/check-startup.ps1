#requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory)][string]$NewExe)

$ErrorActionPreference = 'Stop'
$executable = (Get-Item -LiteralPath $NewExe).FullName
$tag = 'startup-' + [Guid]::NewGuid().ToString('N')
$directory = (New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) $tag)).FullName
$utf8 = [Text.UTF8Encoding]::new($false)
if (!('System.Security.Cryptography.ProtectedData' -as [type])) { Add-Type -AssemblyName System.Security }

# Process.MainWindowHandle can skip a hidden window. Restrict lookup and WM_CLOSE
# to the NorrWindow owned by the exact process launched for the current case.
if (!('NorrStartupCheck' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class NorrStartupCheck {
    delegate bool Visit(IntPtr hwnd, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(int tid, Visit callback, IntPtr context);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder name, int size);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder name, int size);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint message, IntPtr w, IntPtr l);
    static IntPtr Frame(Process child) {
        child.Refresh();
        if (child.HasExited) return IntPtr.Zero;
        IntPtr found = IntPtr.Zero;
        foreach (ProcessThread thread in child.Threads) {
            EnumThreadWindows(thread.Id, delegate(IntPtr hwnd, IntPtr unused) {
                int pid;
                GetWindowThreadProcessId(hwnd, out pid);
                var name = new StringBuilder(64);
                if (pid != child.Id || GetClassName(hwnd, name, name.Capacity) == 0 || name.ToString() != "NorrWindow") return true;
                found = hwnd;
                return false;
            }, IntPtr.Zero);
            if (found != IntPtr.Zero) break;
        }
        return found;
    }
    public static string Caption(Process child) {
        var text = new StringBuilder(512);
        var hwnd = Frame(child);
        if (hwnd != IntPtr.Zero) GetWindowText(hwnd, text, text.Capacity);
        return text.ToString();
    }
    public static bool Close(Process child) {
        var hwnd = Frame(child);
        return hwnd != IntPtr.Zero && PostMessageW(hwnd, 0x10, IntPtr.Zero, IntPtr.Zero);
    }
}
'@
}

function Set-StartupPreferences([string]$Mode, [string[]]$Pages) {
    $settings = @{
        filter_updates = $false
        language = 'sv'
        home_url = "$regular/home"
        startup = $Mode
        startup_pages = $Pages
        start_page = @{ background = 'aurora'; show_links = $false }
    }
    $json = ConvertTo-Json -InputObject $settings -Depth 6 -Compress
    [IO.File]::WriteAllText((Join-Path $directory 'settings.json'), $json, $utf8)
}

function Write-StartupFixture([ValidateSet('private-domains.dpapi','session.dpapi')][string]$Name, $Value) {
    $json = ConvertTo-Json -InputObject $Value -Depth 6 -Compress
    $bytes = [Security.Cryptography.ProtectedData]::Protect($utf8.GetBytes($json), $null, 'CurrentUser')
    [IO.File]::WriteAllBytes((Join-Path $directory $Name), $bytes)
}

function Assert-StartupSession([string[]]$Urls, [int]$Active, [int]$Pins) {
    $bytes = [IO.File]::ReadAllBytes((Join-Path $directory 'session.dpapi'))
    $plain = [Security.Cryptography.ProtectedData]::Unprotect($bytes, $null, 'CurrentUser')
    $saved = $utf8.GetString($plain) | ConvertFrom-Json
    if ($saved.active -ne $Active -or ($saved.tabs.url -join '|') -cne ($Urls -join '|')) {
        throw "Unexpected snapshot, active=$($saved.active) tabs=$($saved.tabs.url -join ', '). Expected active=$Active tabs=$($Urls -join ', ')."
    }
    for ($i = 0; $i -lt $Urls.Count; $i++) {
        if ($saved.tabs[$i].pinned -ne ($i -lt $Pins)) { throw "Wrong pin status for tab $i." }
    }
}

# Verify actual HTTP requests separately from tab order. Concurrent WebView2
# network requests need not reach the server in tab-strip order.
function Receive-StartupRequest($Listener, $Expected, $Seen) {
    $client = $Listener.AcceptTcpClient()
    try {
        $client.ReceiveTimeout = 400
        $client.SendTimeout = 500
        $stream = $client.GetStream()
        $reader = [IO.StreamReader]::new($stream, [Text.Encoding]::ASCII)
        $request = $reader.ReadLine()
        if (!$request) { return }
        $validHost = $false
        while ($line = $reader.ReadLine()) {
            if ($line -eq "Host: $($Listener.LocalEndpoint)") { $validHost = $true }
        }
        if (!$validHost) { return }
        $path = $request.Split(' ')[1]
        $url = "http://$($Listener.LocalEndpoint)$path"
        $body = ''
        if ($path.StartsWith("/$tag/")) {
            if ($Expected -cnotcontains $url) { throw "Unexpected automatic page $url." }
            $page = $path.Split('/')[-1]
            $body = "<!doctype html><title>Startup-$page</title><link rel='icon' href='data:,'><p>Local test</p>"
            [void]$Seen.Add($url)
        }
        $nl = [Environment]::NewLine
        $response = "HTTP/1.1 200 OK" + $nl + "Content-Type: text/html; charset=utf-8" + $nl +
            "Cache-Control: no-store" + $nl + "Connection: close" + $nl + $nl + $body
        $data = $utf8.GetBytes($response)
        $stream.Write($data, 0, $data.Length)
    } catch [IO.IOException] {
        # A speculative socket might close without ever carrying a request.
    } finally { $client.Dispose() }
}

function Test-NorrStartup {
    param([string]$Name, [string[]]$Requests, [string]$Caption, [string[]]$Saved,
          [int]$Active = 0, [int]$Pins = 0, [string]$CommandLine = '')
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $executable
    $start.WorkingDirectory = Split-Path -Parent $executable
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $start.Arguments = $CommandLine
    foreach ($key in @($start.EnvironmentVariables.Keys)) {
        if ($key -match '^(NORR_|WEBVIEW2_)') { $start.EnvironmentVariables.Remove($key) }
    }
    $start.EnvironmentVariables['NORR_PROFILE'] = $directory
    $seen = [Collections.Generic.HashSet[string]]::new()
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $settled = $null
    $child = [Diagnostics.Process]::Start($start)
    try {
        while ($true) {
            if ($child.HasExited) { throw "$Name exited early, code $($child.ExitCode)." }
            foreach ($listener in $servers) {
                if ($listener.Pending()) { Receive-StartupRequest $listener $Requests $seen }
            }
            $title = [NorrStartupCheck]::Caption($child)
            if ($seen.Count -eq $Requests.Count -and $title -like "$Caption *Norr") {
                if ($null -eq $settled) { $settled = $timer.ElapsedMilliseconds }
                if ($timer.ElapsedMilliseconds - $settled -gt 550) { break }
            } else { $settled = $null }
            if ($timer.ElapsedMilliseconds -gt 20000) {
                throw "$Name timed out, title '$title', requests $($seen -join ', '), expected '$Caption' and $($Requests -join ', ')."
            }
            Start-Sleep -Milliseconds 25
        }
        if (![NorrStartupCheck]::Close($child) -or !$child.WaitForExit(8000) -or $child.ExitCode -ne 0) {
            throw "$Name did not exit cleanly."
        }
        if ($Saved.Count) { Assert-StartupSession $Saved $Active $Pins }
        Write-Output "PASS $Name"
    } finally {
        try {
            if (!$child.HasExited) {
                [void][NorrStartupCheck]::Close($child)
                if (!$child.WaitForExit(3500)) { $child.Kill(); [void]$child.WaitForExit(3000) }
            }
        } finally { $child.Dispose() }
    }
    Start-Sleep -Milliseconds 350
}

Write-Output "Test profile $directory"
$servers = @(
    [Net.Sockets.TcpListener]::new([Net.IPAddress]::Parse('127.0.0.1'), 0)
    [Net.Sockets.TcpListener]::new([Net.IPAddress]::Parse('127.0.0.2'), 0)
)
try {
    foreach ($listener in $servers) { $listener.Start() }
    $regular = "http://$($servers[0].LocalEndpoint)/$tag"
    $privateSite = "http://$($servers[1].LocalEndpoint)/$tag"
    $pages = @("$regular/one", "$regular/two", "$regular/three")
    Set-StartupPreferences pages $pages
    Test-NorrStartup 'fresh profile and ordered pages' $pages 'Startup-one' $pages
    Test-NorrStartup 'unchanged preferences across restart' $pages 'Startup-one' $pages
    Test-NorrStartup 'explicit URL wins' @("$regular/direct") 'Startup-direct' @("$regular/direct") -CommandLine "$regular/direct"
    Test-NorrStartup 'private launch bypasses list and session' @("$regular/secret") 'Inkognito' @("$regular/direct") -CommandLine "--incognito $regular/secret"
    Test-NorrStartup 'new window uses home' @("$regular/home") 'Startup-home' @("$regular/home") -CommandLine '--new-window'
    Set-StartupPreferences home $pages
    Test-NorrStartup 'custom home URL' @("$regular/home") 'Startup-home' @("$regular/home")
    Set-StartupPreferences start $pages
    Test-NorrStartup 'built-in start overrides home' @() 'Ny flik'
    Set-StartupPreferences pages @()
    Test-NorrStartup 'empty list uses built-in start' @() 'Ny flik'

    Write-StartupFixture private-domains.dpapi @{ domains = @('127.0.0.2') }
    $mixed = @("$privateSite/secret", "$regular/two", "$regular/three")
    Set-StartupPreferences pages $mixed
    Test-NorrStartup 'private first page leaves others ordinary' $mixed 'Inkognito' @("$regular/two", "$regular/three")

    # A previous pin now has a privacy rule. It must open privately, never as
    # a duplicate ordinary tab. The untouched pin remains asleep.
    $pins = @("$regular/idle", "$privateSite/secret", "$regular/chosen", "$regular/also")
    $fixture = @($pins | ForEach-Object { @{ url = $_; title = 'Saved pin'; pinned = $true } })
    Write-StartupFixture session.dpapi @{ tabs = $fixture; active = 0 }
    $requested = @("$regular/chosen", "$regular/two", "$privateSite/secret", "$regular/three", "$regular/also")
    $ordered = @("$regular/idle", "$regular/chosen", "$regular/also", "$regular/two", "$regular/three")
    Set-StartupPreferences pages $requested
    Test-NorrStartup 'reuse pins and honor changed privacy rules' $requested 'Startup-chosen' $ordered -Active 1 -Pins 3
    Set-StartupPreferences restore $pages
    Test-NorrStartup 'restore selected tab and keep others dormant' @("$regular/chosen") 'Startup-chosen' $ordered -Active 1 -Pins 3
} finally {
    foreach ($listener in $servers) { $listener.Stop() }
}
