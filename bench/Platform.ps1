# Windows-specific parts: process list, memory and window handling.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class BenchWin {
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
}
"@
function Get-ProcTable {
    # WorkingSetPrivate is the same number as "Memory" in Task Manager. These class names work on Swedish Windows too.
    $priv = @{}
    foreach ($r in Get-CimInstance -Query 'SELECT IDProcess, WorkingSetPrivate FROM Win32_PerfRawData_PerfProc_Process') { $priv[[int]$r.IDProcess] = [double]$r.WorkingSetPrivate }
    foreach ($p in Get-CimInstance -Query 'SELECT ProcessId, ParentProcessId, ExecutablePath, CommandLine, CreationDate, KernelModeTime, UserModeTime FROM Win32_Process') {
        [pscustomobject]@{ Id = [int]$p.ProcessId; Parent = [int]$p.ParentProcessId; Exe = [string]$p.ExecutablePath; Cmd = [string]$p.CommandLine
            Created = $p.CreationDate; Bytes = $(if ($priv.ContainsKey([int]$p.ProcessId)) { $priv[[int]$p.ProcessId] } else { 0 }); Cpu = ([double]$p.KernelModeTime + [double]$p.UserModeTime) / 10000 }
    }
}
# Browser processes come and go on their own, so one may end between finding it and using it. That is never an error here.
function Set-WindowMax($ids) {
    foreach ($id in $ids) {
        try {
            $p = Get-Process -Id $id -ErrorAction Stop
            if ($p.MainWindowHandle -ne [IntPtr]::Zero) { [void][BenchWin]::ShowWindow($p.MainWindowHandle, 3); [void][BenchWin]::SetForegroundWindow($p.MainWindowHandle) }
        } catch { }
    }
}
function Close-Windows($ids) {
    foreach ($id in $ids) {
        try { $p = Get-Process -Id $id -ErrorAction Stop; if ($p.MainWindowHandle -ne [IntPtr]::Zero) { [void]$p.CloseMainWindow() } } catch { }
    }
}
function Get-MachineInfo {
    $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1; $os = Get-CimInstance Win32_OperatingSystem; $bat = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue
    [ordered]@{ cpu = $cpu.Name.Trim(); ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1); freeGB = [math]::Round($os.FreePhysicalMemory / 1MB, 1); os = "$($os.Caption) $($os.BuildNumber)"; cpuLoadPct = [int]$cpu.LoadPercentage; onBattery = [bool]($bat | Where-Object { $_.BatteryStatus -eq 1 }) }
}
