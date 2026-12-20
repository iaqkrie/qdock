param(
    [string]$Exe = ".\target\release\qDock.exe",
    [ValidateRange(1, 3600)][int]$Seconds = 60
)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DockMetrics {
    [DllImport("user32.dll")] public static extern int GetGuiResources(IntPtr process, int type);
}
'@
function Get-DockSample($Process) {
    $filter = "Name LIKE 'pid[_]$($Process.Id)[_]%'"
    $gpu = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter $filter -ErrorAction SilentlyContinue
    $memory = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -Filter $filter -ErrorAction SilentlyContinue
    $Process.Refresh()
    if ($Process.HasExited) { throw "Preview exited ($($Process.ExitCode))" }
    [pscustomobject]@{
        Time = [DateTime]::UtcNow
        CPU = $Process.TotalProcessorTime.TotalSeconds
        GpuSeconds = if ($gpu) { ($gpu | Measure-Object RunningTime -Sum).Sum / 1e7 }
        GpuMiB = if ($memory) { [math]::Round(($memory | Measure-Object TotalCommitted -Sum).Sum / 1MB, 2) }
        PrivateMiB = [math]::Round($Process.PrivateMemorySize64 / 1MB, 2)
        WorkingMiB = [math]::Round($Process.WorkingSet64 / 1MB, 2)
        Handles = $Process.HandleCount
        GDI = [DockMetrics]::GetGuiResources($Process.Handle, 0)
        USER = [DockMetrics]::GetGuiResources($Process.Handle, 1)
    }
}
$p = Start-Process -FilePath $Exe -ArgumentList '--preview' -PassThru -WindowStyle Hidden
try {
    Start-Sleep -Seconds 5
    $first = Get-DockSample $p
    $first | Format-List
    Start-Sleep -Seconds $Seconds
    $last = Get-DockSample $p
    $last | Format-List
    $elapsed = ($last.Time - $first.Time).TotalSeconds
    "CPU (one core) {0:N3}%" -f (100 * ($last.CPU - $first.CPU) / $elapsed)
    if ($null -ne $first.GpuSeconds -and $null -ne $last.GpuSeconds) {
        "GPU (sum across engines) {0:N3}%" -f (100 * ($last.GpuSeconds - $first.GpuSeconds) / $elapsed)
    }
} finally {
    if (!$p.HasExited) { $p.Kill() }
}
