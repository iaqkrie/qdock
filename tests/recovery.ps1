# Interactive Windows desktop only. Exercise the real taskbar with a clean profile.
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DockRecovery {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(int action, int param, [Out] int[] area, int flags);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr wp, IntPtr lp);
    public static bool Visible() { return IsWindowVisible(FindWindow("Shell_TrayWnd", null)); }
    public static string Area() {
        int[] area = new int[4];
        if (!SystemParametersInfo(48, 0, area, 0)) throw new Exception("SPI_GETWORKAREA");
        return string.Join(",", area);
    }
    public static int Owner(string cls, int closePid) {
        uint pid;
        var hwnd = FindWindow(cls, cls == "#32770" ? "qDock" : null);
        GetWindowThreadProcessId(hwnd, out pid);
        if (pid != 0 && pid == closePid) PostMessage(hwnd, 16, IntPtr.Zero, IntPtr.Zero);
        return (int)pid;
    }
}
'@
function Wait-DockState([scriptblock]$Condition) {
    for ($i = 0; $i -lt 100; $i++) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Timeout waiting for $Condition. Work area $([DockRecovery]::Area()), visible $([DockRecovery]::Visible())"
}
if ((Get-Process qDock,qDockGuard -ErrorAction SilentlyContinue) -or ![DockRecovery]::Visible()) {
    throw 'Close qDock and ensure that the Windows taskbar is visible before testing.'
}
$area = [DockRecovery]::Area()
$profilePath = New-Item -ItemType Directory -Path (Join-Path $env:TEMP "qdock-recovery-$([guid]::NewGuid())")
foreach ($scenario in 'close','dock','guard','corrupt') {
    $start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path .\target\release\qDock.exe).Path)
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['LOCALAPPDATA'] = $profilePath.FullName
    if ($scenario -eq 'corrupt') {
        $start.Arguments = '--preview'
        $files = 'settings','pins','tray' | ForEach-Object { Join-Path $profilePath.FullName "qDock-$_.txt" }
        foreach ($file in $files) { [IO.File]::WriteAllText($file, 'invalid') }
    }
    $p = [Diagnostics.Process]::Start($start)
    try {
        if ($scenario -eq 'corrupt') {
            foreach ($file in $files) {
                Wait-DockState { (Test-Path "$file.0.bak") -and [DockRecovery]::Owner('#32770',$p.Id) -eq $p.Id }
                if ([IO.File]::ReadAllText("$file.0.bak") -ne 'invalid') { throw "Backup mismatch $file" }
            }
            Wait-DockState { [DockRecovery]::Owner('qDock',$p.Id) -eq $p.Id }
            if (!$p.WaitForExit(5000) -or $p.ExitCode -ne 0) { throw 'Preview failed to recover' }
            'Recovered settings and both pin lists with intact backups'
            continue
        }
        Wait-DockState { !$p.HasExited -and [DockRecovery]::Owner('qDock',$false) -eq $p.Id -and ![DockRecovery]::Visible() }
        $guard = Get-Process -Id ([DockRecovery]::Owner('qDockReservation',$false))
        if ($guard.Path -ne (Resolve-Path .\target\release\qDockGuard.exe).Path) { throw 'Unexpected guard' }
        Start-Sleep -Milliseconds 650
        $reserved = [DockRecovery]::Area()
        if ($reserved -eq $area) { throw 'No top bar reservation' }
        "Testing $scenario, area $area -> $reserved"
        switch ($scenario) {
            close { [void][DockRecovery]::Owner('qDock',$p.Id) }
            dock { $p.Kill() }
            guard { $guard.Kill() }
        }
        Wait-DockState { [DockRecovery]::Visible() -and [DockRecovery]::Area() -eq $area -and $guard.HasExited }
        if ($scenario -eq 'guard') {
            Wait-DockState { $p.HasExited -or [DockRecovery]::Owner('#32770',$p.Id) -eq $p.Id }
        }
        if (!$p.WaitForExit(2000)) { throw "qDock did not exit after $scenario" }
        if (($scenario -eq 'close' -and $p.ExitCode -ne 0) -or ($scenario -eq 'guard' -and $p.ExitCode -ne 1)) {
            throw "Unexpected exit code $($p.ExitCode)"
        }
        "Restored $area after $scenario, exit $($p.ExitCode)"
    } finally {
        if (!$p.HasExited) { $p.Kill() }
    }
}
