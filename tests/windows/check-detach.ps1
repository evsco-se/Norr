#requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory)][string]$NewExe, [switch]$Private, [switch]$ViaMenu,
      [scriptblock]$ReturnDrag, [switch]$MeasureMotion, [switch]$Siblings)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $NewExe).FullName
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$tag = 'norr-detach-' + [guid]::NewGuid().ToString('N')
$folder = Join-Path $temp $tag
$utf8 = [Text.UTF8Encoding]::new($false)
$owned = [Collections.Generic.List[Diagnostics.Process]]::new()
$server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$hits = @{ moving = 0; anchor = 0 }
if ($Private) {
    if (!('System.Security.Cryptography.ProtectedData' -as [type])) { Add-Type -AssemblyName System.Security }
    $privateCaption = "Inkognito $([char]0x2013) Norr"
    $pulse = @{ Document = ''; Counter = 0 }
}

# Only send window messages to visible Norr windows of the launched process.
# No SendInput, focus changes, cursor movement or global keyboard events.
if (!('NorrDetachWindows' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class NorrDetachWindows {
    delegate bool Callback(IntPtr window, IntPtr param);
    [DllImport("user32.dll",SetLastError=true)] static extern bool EnumWindows(Callback callback, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int count);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder title, int count);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr window, uint message, UIntPtr w, IntPtr l);
    static bool Owned(IntPtr window, uint pid) {
        uint owner;
        if (GetWindowThreadProcessId(window, out owner)==0 || owner!=pid || !IsWindowVisible(window)) return false;
        var name = new StringBuilder(64);
        return GetClassName(window, name, name.Capacity)>0 && name.ToString()=="NorrWindow";
    }
    public static IntPtr[] List(uint pid) {
        var result = new List<IntPtr>();
        if (!EnumWindows(delegate(IntPtr window, IntPtr unused) {
            if (Owned(window, pid)) result.Add(window);
            return true;
        }, IntPtr.Zero) && Marshal.GetLastWin32Error()!=0) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return result.ToArray();
    }
    public static string Title(IntPtr window, uint pid) {
        if (!Owned(window,pid)) return "";
        var text = new StringBuilder(256);
        GetWindowText(window, text, text.Capacity);
        return text.ToString();
    }
    static void Post(IntPtr window, uint pid, uint msg, uint w, int l) {
        if (!Owned(window,pid) || !PostMessage(window,msg,new UIntPtr(w),new IntPtr(l)))
            throw new InvalidOperationException("Could not post to the expected Norr window");
    }
    static int Point(IntPtr window, int x, int y) {
        var scale = GetDpiForWindow(window)/96.0;
        if (scale<=0) throw new InvalidOperationException("No window DPI");
        return ((int)Math.Round(y*scale)<<16) | (int)Math.Round(x*scale);
    }
    public static void SelectFirst(IntPtr window, uint pid) {
        int tab = Point(window,60,22);
        Post(window,pid,0x0201,1,tab);
        Post(window,pid,0x0202,0,tab);
    }
    public static void DetachFromMenu(IntPtr window, uint pid) {
        Post(window,pid,0x0205,0,Point(window,60,22));
        // Focus the first F command (Flytta flik till eget fönster) and pick it.
        Post(window,pid,0x0100,0x46,1);
        Post(window,pid,0x0100,0x0d,1);
    }
    public static void DragFirst(IntPtr window, uint pid, bool cancel) {
        DragFirstTo(window,pid,Point(window,340,240),cancel);
    }
    public static void DragFirstTo(IntPtr window, uint pid, int end, bool cancel) {
        int tab = Point(window,60,22);
        Post(window,pid,0x0201,1,tab);    // WM_LBUTTONDOWN
        Post(window,pid,0x0200,1,end);    // WM_MOUSEMOVE, MK_LBUTTON
        if (cancel) {
            Post(window,pid,0x0100,0x1b,1); // WM_KEYDOWN, VK_ESCAPE
            Post(window,pid,0x0101,0x1b,unchecked((int)0xc0000001));
        }
        Post(window,pid,0x0202,0,end);    // WM_LBUTTONUP
    }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window,out Box rect);
    [StructLayout(LayoutKind.Sequential)] struct Box { public int x, y, right, bottom; }
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window,uint command);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool SystemParametersInfo(uint opt,uint param, out int state,uint flags);
    static IntPtr Preview(IntPtr parent,uint pid) {
        IntPtr found=IntPtr.Zero;
        EnumWindows(delegate(IntPtr h, IntPtr unused) {
            uint owner;
            if (GetWindowThreadProcessId(h,out owner)!=0 && owner==pid && IsWindowVisible(h)
                && GetWindow(h,4)==parent) {
                var name=new StringBuilder(64);
                GetClassName(h,name,64);
                if (name.ToString().Equals("Static",StringComparison.OrdinalIgnoreCase)) found=h;
            }
            return true;
        },IntPtr.Zero);
        return found;
    }
    public static string SampleMotion(IntPtr window,uint pid) {
        var ys=new HashSet<int>();
        var slide=new HashSet<int>();
        int state=0;
        bool enabled=SystemParametersInfo(0x1042,0,out state,0) && state!=0;
        int end=Point(window,340,240);
        Post(window,pid,0x0201,1,Point(window,60,22));
        Post(window,pid,0x0200,1,end);
        var timer=System.Diagnostics.Stopwatch.StartNew();
        while(timer.ElapsedMilliseconds<330) {
            var h=Preview(window,pid);
            Box r;
            if(h!=IntPtr.Zero && GetWindowRect(h,out r)) ys.Add(r.y);
            System.Threading.Thread.Sleep(3);
        }
        Post(window,pid,0x0202,0,end);
        timer.Restart();
        while(timer.ElapsedMilliseconds<520) {
            foreach(var h in List(pid)){
                Box r;
                if (h!=window && GetWindowRect(h,out r)) slide.Add(r.y);
            }
            System.Threading.Thread.Sleep(3);
        }
        if (Preview(window,pid)!=IntPtr.Zero) throw new Exception("Stray drag preview after release");
        if (ys.Count<(enabled?3:1) || slide.Count<1) throw new Exception("Missing drag preview or frame: "+ys.Count+" / "+slide.Count);
        return "PASS: Windows animations="+enabled+", distinct preview Y positions="+ys.Count+", frame Y positions="+slide.Count+", preview removed on release.";
    }
    public static void Close(IntPtr window, uint pid) {
        Post(window,pid,0x0010,0,0);
    }
}
'@
}

function Start-DetachPage([string]$Name, [string]$Flag) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.WorkingDirectory = Split-Path -Parent $exe
    $start.UseShellExecute = $false
    $start.Arguments = "http://$($server.LocalEndpoint)/$tag/$Name"
    if ($Name -eq 'frame') { $start.Arguments=$Flag }
    if ($Private -and $Name -eq 'moving') { $start.Arguments = "--incognito $($start.Arguments)" }
    foreach ($key in @($start.EnvironmentVariables.Keys)) {
        if ($key -match '^(NORR_|WEBVIEW2_)') { $start.EnvironmentVariables.Remove($key) }
    }
    $start.EnvironmentVariables['NORR_PROFILE'] = $folder
    $process = [Diagnostics.Process]::Start($start)
    $owned.Add($process)
    return $process
}

function Test-SiblingHandoff([IntPtr]$Original, $Current) {
    $expectedTitle="Ny flik $([char]0x2013) Norr"
    foreach ($flag in '', '--incognito', '--new-window') {
        $other=Start-DetachPage 'frame' $flag
        if (!$other.WaitForExit(5500) -or $other.ExitCode -ne 0) { throw "Window handoff failed for [$flag]" }
        $title=if ($flag -eq '--incognito') { "Inkognito $([char]0x2013) Norr" } else { $expectedTitle }
        $started=[Diagnostics.Stopwatch]::StartNew()
        $sibling=[IntPtr]::Zero
        while($started.ElapsedMilliseconds -lt 6000) {
            $frames=@([NorrDetachWindows]::List($browser.Id) | Where-Object { $_ -ne $Original })
            if ($frames.Count -eq 1 -and [NorrDetachWindows]::Title($frames[0],$browser.Id) -ceq $title) {
                $sibling=$frames[0]
                break
            }
            Start-Sleep -Milliseconds 25
        }
        if ($sibling -eq [IntPtr]::Zero) {throw "Missing sibling window for [$flag]"}
        if ($flag -eq '--new-window') {
            # Move the first tab to the LEFT of the existing tab. Both windows
            # have another tab and must therefore remain open in both directions.
            & $ReturnDrag $Original $sibling $browser.Id 'left'
            $moved=Wait-DetachState 'split' $Original $Current
            if ($moved.Handle -ne $sibling) {throw 'Expected active tab on sibling window'}
            [NorrDetachWindows]::SelectFirst($sibling,$browser.Id)
            $selectedAgain=Wait-DetachState 'split' $Original $moved
            & $ReturnDrag $sibling $Original $browser.Id 'left'
            Start-Sleep -Milliseconds 300
            if (([NorrDetachWindows]::List($browser.Id)).Count -ne 2 -or
                [NorrDetachWindows]::Title($sibling,$browser.Id) -cne $expectedTitle) {
                throw 'Expected original home tab to become active again.'
            }
        }
        [NorrDetachWindows]::Close($sibling,$browser.Id)
        $Current=Wait-DetachState 'resumed' $Original $Current
    }
    Write-Output 'PASS: shared normal and private launch, insert before active tab and back, both multi-tab windows survive.'
}

function Send-DetachResponse {
    $client = $server.AcceptTcpClient()
    try {
        $client.ReceiveTimeout = 1000
        $client.SendTimeout = 1000
        $stream = $client.GetStream()
        $reader = [IO.StreamReader]::new($stream,[Text.Encoding]::ASCII)
        $line = $reader.ReadLine()
        if (!$line) { return }
        $path = $line.Split(' ')[1]
        $rightHost = $false
        while ($line = $reader.ReadLine()) {
            if ($line -eq "Host: $($server.LocalEndpoint)") { $rightHost = $true }
        }
        if (!$rightHost) { return }
        if ($path -ceq "/$tag/anchor") {
            $hits.anchor++
            $body = '<!doctype html><title>Anchor</title><link rel="icon" href="data:,"><p>Original window</p>'
        } elseif ($path -ceq "/$tag/moving") {
            $hits.moving++
            # The id, counter and unsaved form state exist only in this document.
            # The title advances only while the page receives animation frames.
            $body = @'
<!doctype html><title>Loading</title><link rel="icon" href="data:,">
<p>Moving tab</p><input id="draft" autocomplete="off">
<script>
const id = Array.from(crypto.getRandomValues(new Uint8Array(8)), v => v.toString(16).padStart(2,'0')).join('');
const input = document.getElementById('draft');
input.value = 'unsaved-' + id;
let count = 0;
function frame() {
  if (!document.hidden) {
    document.title = input.value === 'unsaved-' + id ? 'Moving-' + id + '-' + (++count) : 'Lost draft';
  }
  setTimeout(() => requestAnimationFrame(frame), 150);
}
requestAnimationFrame(frame);
</script>
'@
            if ($Private) {
                # The private window must never disclose its document title.
                # Send only the synthetic id and frame number to our loopback
                # server instead. Keep at most one outstanding pulse.
                $notify = @'
  const next = () => setTimeout(() => requestAnimationFrame(frame), 150);
  if (document.hidden) { next(); return; }
  const report = input.value === 'unsaved-' + id ? id + '/' + count : 'lost';
  fetch('pulse/' + report, {cache:'no-store', credentials:'omit', referrerPolicy:'no-referrer'}).then(next, next);
'@
                $body = $body.Replace('  setTimeout(() => requestAnimationFrame(frame), 150);', $notify)
            }
        } elseif ($Private -and $path -ceq "/$tag/pulse/lost") {
            throw 'The private document lost its unsaved draft.'
        } elseif ($Private -and $path -cmatch "^/$tag/pulse/([0-9a-f]{16})/([0-9]+)$") {
            $pulse.Document = $Matches[1]
            $pulse.Counter = [int]$Matches[2]
            $body = ''
        } else { $body = '' }
        $reply = "HTTP/1.1 200 OK" + [Environment]::NewLine +
            "Content-Type: text/html; charset=utf-8" + [Environment]::NewLine +
            "Cache-Control: no-store" + [Environment]::NewLine +
            "Connection: close" + [Environment]::NewLine + [Environment]::NewLine + $body
        $bytes = $utf8.GetBytes($reply)
        $stream.Write($bytes,0,$bytes.Length)
    } catch [IO.IOException] {
        # A speculative connection may close without sending a request.
    } finally { $client.Dispose() }
}

function Wait-DetachState([string]$Step, [IntPtr]$Source, $Previous) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $targetCount = if ($Step -eq 'split') { 2 } else { 1 }
    while ($timer.ElapsedMilliseconds -lt 15000) {
        if ($browser.HasExited) { throw "Browser exited during $Step." }
        if ($server.Pending()) { Send-DetachResponse }
        if ($hits.moving -gt 1 -or $hits.anchor -gt 1) { throw "Unexpected reload during $Step." }
        $windows = @([NorrDetachWindows]::List($browser.Id))
        $titles = @($windows | ForEach-Object { [NorrDetachWindows]::Title($_,$browser.Id) })
        if ($titles -like 'Lost draft*') { throw "Unsaved form state changed during $Step." }
        if ($Private -and ($titles -clike 'Moving-*' -or $titles -clike "*/$tag/moving*")) {
            throw "Private page exposed in a window caption during $Step."
        }
        if ($Step -eq 'cancel' -and $windows.Count -gt 1) { throw 'Escape created an extra window.' }
        if ($windows.Count -eq $targetCount) {
            if ($Step -eq 'anchor') {
                if ($windows[0] -eq $Source -and $titles[0] -like 'Anchor *Norr') { return }
            } else {
                foreach ($hwnd in $windows) {
                    if ($Step -eq 'split') {
                        if ($hwnd -eq $Source -or $windows -notcontains $Source -or
                            [NorrDetachWindows]::Title($Source,$browser.Id) -notlike 'Anchor *Norr') { continue }
                    } elseif ($Step -eq 'survivor') {
                        if ($hwnd -eq $Source -or $hwnd -ne $Previous.Handle) { continue }
                    } elseif ($Source -ne [IntPtr]::Zero -and $hwnd -ne $Source) { continue }
                    $title = [NorrDetachWindows]::Title($hwnd,$browser.Id)
                    if ($Private) {
                        if ($title -cne $privateCaption -or !$pulse.Document) { continue }
                        $doc = $pulse.Document
                        $counter = $pulse.Counter
                    } elseif ($title -cmatch '^Moving-([0-9a-f]{16})-([0-9]+) .*Norr$') {
                        $doc = $Matches[1]
                        $counter = [int]$Matches[2]
                    } else { continue }
                    if ($Previous -and $doc -cne $Previous.Document) { throw "Document replaced during $Step." }
                    if ($Previous -and $counter -lt $Previous.Counter + 3) { continue }
                    return [pscustomobject]@{ Handle = $hwnd; Document = $doc; Counter = $counter }
                }
            }
        }
        Start-Sleep -Milliseconds 30
    }
    throw "Timeout at $Step. Norr windows $($windows.Count), captions [$($titles -join ', ')]."
}

function Read-DetachProfile([string]$FileName) {
    $bytes = [Security.Cryptography.ProtectedData]::Unprotect(
        [IO.File]::ReadAllBytes((Join-Path $folder $FileName)),
        $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    $json = $utf8.GetString($bytes)
    if ($json.Contains("/$tag/moving") -or $json.Contains('Moving-') -or $json.Contains($first.Document)) {
        throw "Private URL or title leaked into $FileName."
    }
    return ($json | ConvertFrom-Json)
}

[void](New-Item -ItemType Directory -Path $folder)
try {
    [IO.File]::WriteAllText((Join-Path $folder 'settings.json'),
        '{"filter_updates":false,"startup":"home","window":[60,70,1280,920,0]}',$utf8)
    $server.Start()
    if ($Private) {
        # A private launch must not replace the ordinary saved session.
        # Seed a real DPAPI file so a missing session cannot pass by accident.
        $base = "http://$($server.LocalEndpoint)/$tag"
        $saved = @{ tabs = @(@{url="$base/saved"; title='Saved'; pinned=$false}); active=0 } |
            ConvertTo-Json -Compress -Depth 4
        $protected = [Security.Cryptography.ProtectedData]::Protect(
            $utf8.GetBytes($saved), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        [IO.File]::WriteAllBytes((Join-Path $folder 'session.dpapi'),$protected)
    }
    $browser = Start-DetachPage 'moving'
    $first = Wait-DetachState 'first' ([IntPtr]::Zero) $null
    $source = $first.Handle
    $sender = Start-DetachPage 'anchor'
    if (!$sender.WaitForExit(5500) -or $sender.ExitCode -ne 0) { throw 'Secondary link handoff failed.' }
    Wait-DetachState 'anchor' $source $first
    [NorrDetachWindows]::SelectFirst($source,$browser.Id)
    $selected = Wait-DetachState 'selected' $source $first
    if ($Siblings) {
        if (!$ReturnDrag -or $Private) { throw 'Use -Siblings with check-return in a normal profile.' }
        Test-SiblingHandoff $source $selected
    }
    [NorrDetachWindows]::DragFirst($source,$browser.Id,$true)
    $cancelled = Wait-DetachState 'cancel' $source $selected
    if ($ViaMenu) {
        [NorrDetachWindows]::DetachFromMenu($source,$browser.Id)
    } elseif ($MeasureMotion) {
        [NorrDetachWindows]::SampleMotion($source,$browser.Id)
    } else {
        [NorrDetachWindows]::DragFirst($source,$browser.Id,$false)
    }
    $split = Wait-DetachState 'split' $source $cancelled
    if ($ReturnDrag) {
        $previous = $split
        foreach ($gesture in 'cancel','toolbar','return') {
            & $ReturnDrag $split.Handle $source $browser.Id $gesture
            if ($gesture -eq 'return') { break }
            $previous = Wait-DetachState 'split' $source $previous
            if ($previous.Handle -ne $split.Handle) { throw "Wrong window after $gesture." }
        }
        # Only the original window may remain. The moved document must be
        # active there and continue receiving frames after docking finishes.
        $merged = Wait-DetachState 'return' $source $previous
        $live = Wait-DetachState 'resumed' $source $merged
        # We dropped to the right of the anchor. It must still be first.
        [NorrDetachWindows]::SelectFirst($source,$browser.Id)
        Wait-DetachState 'anchor' $source $live
    } else {
        [NorrDetachWindows]::Close($source,$browser.Id)
        $live = Wait-DetachState 'survivor' $source $split
    }
    if ($hits.moving -ne 1 -or $hits.anchor -ne 1) { throw 'Expected exactly one navigation per tab.' }
    [NorrDetachWindows]::Close($live.Handle,$browser.Id)
    if (!$browser.WaitForExit(7000) -or $browser.ExitCode -ne 0) { throw 'Failed to close the last window.' }
    if ($Private) {
        $history = Read-DetachProfile 'history.dpapi'
        $session = Read-DetachProfile 'session.dpapi'
        if ($history.entries.url -cnotcontains "$base/anchor") { throw 'Ordinary tab missing in history.' }
        if (@($session.tabs).Count -ne 1 -or $session.tabs[0].url -cne "$base/saved") {
            throw 'The private launch replaced the saved session.'
        }
    }
} finally {
    $server.Stop()
    foreach ($child in $owned) {
        try {
            if (!$child.HasExited) {
                try {
                    foreach ($hwnd in [NorrDetachWindows]::List($child.Id)) {
                        try { [NorrDetachWindows]::Close($hwnd,$child.Id) } catch { }
                    }
                } catch { Write-Verbose "No accessible frame on this test desktop." }
                if (!$child.WaitForExit(3000)) { $child.Kill(); [void]$child.WaitForExit(3000) }
            }
        } finally { $child.Dispose() }
    }
    $resolved = (Resolve-Path -LiteralPath $folder -ErrorAction SilentlyContinue).ProviderPath
    if ($tag -match '^norr-detach-[a-f0-9]{32}$' -and $resolved -eq (Join-Path $temp $tag) -and
        !((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        foreach ($attempt in 1..12) {
            try { Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop; break }
            catch { if ($attempt -eq 12) { throw }; Start-Sleep -Milliseconds 400 }
        }
    } else { throw 'Refusing to remove an unexpected temporary profile path.' }
}
if ($Private) { Write-Output 'PASS: private window caption, preserved session and ordinary-only history.' }
$outcome = if ($ReturnDrag) { 'cancel and toolbar reject, returned active document and draft, insertion after anchor' } else { 'live document and draft after closing source' }
Write-Output "PASS: Escape, same-process split, $outcome, single navigation per tab, clean exit. Counter $($first.Counter) -> $($split.Counter) -> $($live.Counter)."
