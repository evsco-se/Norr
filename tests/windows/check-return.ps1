#requires -Version 5.1
# Exercise both halves of a tab move with the live document in check-detach.
# Run on an interactive desktop, with the two test title bars unobstructed.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$NewExe, [switch]$Private, [switch]$Siblings)

$ErrorActionPreference = 'Stop'
if (!('NorrReturnGeometry' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class NorrReturnGeometry {
    [StructLayout(LayoutKind.Sequential)] struct Point { public int x, y; }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MonitorInfo {
        public int size;
        public Rect monitor, work;
        public uint flags;
    }
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int count);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point p);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window, ref Point p);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint flags);

    static int Pixels(IntPtr window, int units) {
        var dpi = GetDpiForWindow(window);
        if (dpi == 0) throw new InvalidOperationException("No window DPI");
        return (int)Math.Round(units * dpi / 96.0);
    }
    static void Place(IntPtr window, uint pid, int x, int y) {
        uint owner;
        var name = new StringBuilder(64);
        if (GetWindowThreadProcessId(window, out owner) == 0 || owner != pid ||
            GetClassName(window, name, name.Capacity) == 0 || name.ToString() != "NorrWindow")
            throw new InvalidOperationException("Unexpected test window");
        // Raise the two test frames in target then source order, without focus.
        if (!SetWindowPos(window, IntPtr.Zero, x, y, 0, 0, 0x11))
            throw new InvalidOperationException("Could not position test window");
    }
    static Point VisiblePoint(IntPtr window, int x, int y) {
        var p = new Point { x = Pixels(window,x), y = Pixels(window,y) };
        if (!ClientToScreen(window, ref p) || GetAncestor(WindowFromPoint(p), 2) != window)
            throw new InvalidOperationException("Test window obscured at " + x + ", " + y + ", screen " + p.x + "," + p.y + " expected hwnd "+window+" got "+GetAncestor(WindowFromPoint(p), 2));
        return p;
    }
    public static int Prepare(IntPtr detached, IntPtr original, uint pid, bool toolbar, bool before) {
        // Compute both client and screen positions in real pixels even when
        // the PowerShell host uses DPI virtualization. Restore the host mode.
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4));
        if (previous == IntPtr.Zero) throw new InvalidOperationException("No per-monitor DPI context");
        try {
            var info = new MonitorInfo { size = Marshal.SizeOf(typeof(MonitorInfo)) };
            if (!GetMonitorInfo(MonitorFromWindow(original,2), ref info))
                throw new InvalidOperationException("Cannot locate test monitor");
            Place(original, pid, info.work.left+8, info.work.top+8);
            Place(detached, pid, info.work.left+Pixels(original,120), info.work.top+Pixels(original,150));
            VisiblePoint(detached,60,22);
            // x=180 falls after the midpoint of the one remaining tab.
            var end = VisiblePoint(original,before ? 60 : 180,toolbar ? 68 : 22);
            if (!ScreenToClient(detached, ref end) || end.x < short.MinValue || end.x > short.MaxValue ||
                end.y < short.MinValue || end.y > short.MaxValue)
                throw new InvalidOperationException("Drop coordinate out of range");
            // A captured drag receives signed client coordinates, even outside
            // the source window. Pack the two axes separately.
            return (end.y << 16) | (end.x & 0xffff);
        } finally { SetThreadDpiAwarenessContext(previous); }
    }
}
'@
}

$drag = {
    param([IntPtr]$Detached, [IntPtr]$Original, [uint32]$BrowserId, [string]$Gesture)
    Start-Sleep -Milliseconds 300 # Let the previous window transition finish.
    $end = [NorrReturnGeometry]::Prepare($Detached,$Original,$BrowserId,($Gesture -eq 'toolbar'),($Gesture -eq 'left'))
    [NorrDetachWindows]::DragFirstTo($Detached,$BrowserId,$end,($Gesture -eq 'cancel'))
}
& (Join-Path $PSScriptRoot 'check-detach.ps1') -NewExe $NewExe -Private:$Private -ReturnDrag $drag -Siblings:$Siblings
