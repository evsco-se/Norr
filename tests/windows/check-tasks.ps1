#requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory)][string]$NewExe)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $NewExe).FullName
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$tag = 'norr-tasks-' + [guid]::NewGuid().ToString('N')
$folder = Join-Path $temp $tag
$query = "SELECT CommandLine FROM Win32_Process WHERE Name='msedgewebview2.exe' AND CommandLine LIKE '%$tag%'"

# Keep this script ASCII so that Windows PowerShell 5.1 and PowerShell 7
# agree on the exact Swedish top-level window captions, including the dash.
$tasks = [ordered]@{
    '--new-window' = 'Ny flik'
    '--incognito' = 'Inkognito'
    '--bookmarks' = "Bokm$([char]0xE4)rken"
    '--history' = 'Historik'
    '--settings' = "Inst$([char]0xE4)llningar"
}

function Wait-TaskShutdown {
    foreach ($attempt in 1..30) {
        Start-Sleep -Milliseconds 200
        if (!(Get-CimInstance -Query $query)) { return }
    }
    throw 'WebView2 still references the temporary profile.'
}

function Test-NorrTask([string]$Flag, [string]$Caption) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.WorkingDirectory = Split-Path -Parent $exe
    $start.UseShellExecute = $false
    $start.Arguments = $Flag
    foreach ($key in @($start.EnvironmentVariables.Keys)) {
        if ($key -match '^(NORR_|WEBVIEW2_)') { $start.EnvironmentVariables.Remove($key) }
    }
    # Also prevents normal Start menu / Jump List publication during this test.
    $start.EnvironmentVariables['NORR_PROFILE'] = $folder
    $child = [Diagnostics.Process]::Start($start)
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $since = $null
        $matched = $false
        $window = [IntPtr]::Zero
        while ($timer.ElapsedMilliseconds -lt 15000) {
            $child.Refresh()
            if ($child.HasExited) { throw "$Flag exited before its window was ready." }
            $actual = $child.MainWindowTitle
            $handle = $child.MainWindowHandle
            if ($handle -eq [IntPtr]::Zero -or $actual -cne $Caption) {
                $since = $null
            } elseif ($null -eq $since -or $handle -ne $window) {
                $since = $timer.ElapsedMilliseconds
                $window = $handle
            } elseif ($timer.ElapsedMilliseconds - $since -ge 700) {
                # The initial tab label can precede WebView2 startup. Require
                # both a stable title and a live, profile-specific runtime.
                if (Get-CimInstance -Query $query) {
                    $matched = $true
                    break
                }
            }
            Start-Sleep -Milliseconds 60
        }
        if (!$matched) { throw "$Flag expected '$Caption' with a live runtime, got '$actual'." }
        if (!$child.CloseMainWindow() -or !$child.WaitForExit(7000) -or $child.ExitCode -ne 0) {
            throw "$Flag did not close normally."
        }
        Wait-TaskShutdown
        Write-Output "PASS $Flag  $actual"
    } finally {
        try {
            if (!$child.HasExited) {
                [void]$child.CloseMainWindow()
                if (!$child.WaitForExit(3000)) { $child.Kill(); [void]$child.WaitForExit(3000) }
            }
        } finally { $child.Dispose() }
    }
}

[void](New-Item -ItemType Directory -Path $folder)
try {
    [IO.File]::WriteAllText((Join-Path $folder 'settings.json'),
        '{"filter_updates":false,"startup":"home"}', [Text.UTF8Encoding]::new($false))
    foreach ($item in $tasks.GetEnumerator()) {
        Test-NorrTask $item.Key "$($item.Value) $([char]0x2013) Norr"
    }
} finally {
    $resolved = (Resolve-Path -LiteralPath $folder -ErrorAction SilentlyContinue).ProviderPath
    if ($tag -notmatch '^norr-tasks-[a-f0-9]{32}$' -or $resolved -ne (Join-Path $temp $tag) -or
        ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Refusing to remove an unexpected temporary profile path.'
    }
    foreach ($attempt in 1..8) {
        try { Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop; break }
        catch { if ($attempt -eq 8) { throw }; Start-Sleep -Milliseconds 400 }
    }
}
