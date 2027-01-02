# box_windows.ps1 -- the window half of the box preflight (O97's nightly run).
#
# Runs IN THE CONSOLE SESSION, started by Read-SbBoxSnapshot through an
# Interactive scheduled task: session 0, where an ssh or service shell runs,
# sees no desktop at all, so a window read from there is vacuous.
#
# Writes one header and one row per visible, uncloaked, non-empty TOPMOST
# top-level window, in the rows Get-SbBoxWindowReasons reads:
#   BOX WINDOWS session=<n> screen=<l>,<t>,<r>,<b> topmost=<count>
#   TOPMOST process=<name> rect=<l>,<t>,<r>,<b> owner=<owner class> class=<class>
# (the owner's class with spaces written as `_`, or `none`; the class stays last
# because a class name may hold spaces)
#   BOX IDLE seconds=<since the console session's last input>
#   BOX SAVER running=<yes|no|unreadable> asks=<yes|no|unreadable>
# (a screen saver, and whether it asks for a password; screen_saver.ps1)
# With -Nudge the pointer is moved to the middle of the primary screen first, the
# shell is given two seconds to take its popup down, and one more row is written:
#   BOX NUDGE idle-before=<s> idle-after=<s>
# idle-after of about 2 is the evidence that the move reached this session's input;
# the call itself reports nothing. No button is pressed. Whether a move is
# wanted is the caller's decision (Test-SbBoxNudge), never this script's.
# The screen is the primary monitor, read through GetSystemMetrics in this same
# process, so it and every rect share one DPI context. The class goes last
# because a class name may hold a space.
#
# The file is written whole to a temporary name and then renamed, so a reader
# that polls for it never sees half a read.
#
#   powershell -File box_windows.ps1 -Out <path> [-Nudge]

[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$Out, [switch]$Nudge)

$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class SbBoxWindows {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO i);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    [StructLayout(LayoutKind.Sequential)] struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }

    // Two absolute moves (MOUSEEVENTF_ABSOLUTE 0x8000 | MOUSEEVENTF_MOVE 0x1, on
    // the primary screen's 0..65535 scale), because a move to where the pointer
    // already is delivers no motion. It ends in the middle, clear of the taskbar.
    public static void Nudge() {
        mouse_event(0x8001, 30000, 30000, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(100);
        mouse_event(0x8001, 32768, 32768, 0, UIntPtr.Zero);
    }

    // Seconds since the last keyboard or mouse input in THIS session; -1 if unreadable.
    // The tick count wraps at 49.7 days, so the difference is taken in uint.
    public static long IdleSeconds() {
        var i = new LASTINPUTINFO();
        i.cbSize = (uint)Marshal.SizeOf(typeof(LASTINPUTINFO));
        if (!GetLastInputInfo(ref i)) return -1;
        return (long)(unchecked((uint)Environment.TickCount - i.dwTime) / 1000);
    }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    const int GWL_EXSTYLE = -20, WS_EX_TOPMOST = 0x8, DWMWA_CLOAKED = 14;

    // One entry per topmost window: pid, l, t, r, b, class, owner class.
    public static List<object[]> Topmost() {
        var o = new List<object[]>();
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            if ((GetWindowLong(h, GWL_EXSTYLE) & WS_EX_TOPMOST) == 0) return true;
            int cloaked = 0;
            DwmGetWindowAttribute(h, DWMWA_CLOAKED, out cloaked, 4);
            if (cloaked != 0) return true;
            RECT r;
            if (!GetWindowRect(h, out r) || r.R <= r.L || r.B <= r.T) return true;
            var c = new StringBuilder(256);
            GetClassName(h, c, 256);
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            var owner = GetWindow(h, 4); // GW_OWNER
            var oc = new StringBuilder(256);
            if (owner != IntPtr.Zero) { GetClassName(owner, oc, 256); }
            var ownerName = oc.Length == 0 ? "none" : oc.ToString().Replace(' ', '_');
            o.Add(new object[] { (int)pid, r.L, r.T, r.R, r.B, c.ToString(), ownerName });
            return true;
        }, IntPtr.Zero);
        return o;
    }
}
'@

$nudgeRow = @()
if ($Nudge) {
    $before = [SbBoxWindows]::IdleSeconds()
    [SbBoxWindows]::Nudge()
    Start-Sleep -Seconds 2
    $nudgeRow = @("BOX NUDGE idle-before=$before idle-after=$([SbBoxWindows]::IdleSeconds())")
}

$rows = New-Object System.Collections.Generic.List[string]
foreach ($w in [SbBoxWindows]::Topmost()) {
    $proc = (Get-Process -Id $w[0] -ErrorAction SilentlyContinue).ProcessName
    if (-not $proc) { $proc = "pid$($w[0])" }
    $rows.Add("TOPMOST process=$proc rect=$($w[1]),$($w[2]),$($w[3]),$($w[4]) owner=$($w[6]) class=$($w[5])")
}
$session = (Get-Process -Id $PID).SessionId
$cx = [SbBoxWindows]::GetSystemMetrics(0)
$cy = [SbBoxWindows]::GetSystemMetrics(1)
$text = @("BOX WINDOWS session=$session screen=0,0,$cx,$cy topmost=$($rows.Count)") + $rows + $nudgeRow
# The quiet gate's reading. -1 (the call failed) is written as it is, and the
# reader refuses it as unreadable rather than taking it as idle.
$idle = [SbBoxWindows]::IdleSeconds()
$text += $(if ($idle -ge 0) { "BOX IDLE seconds=$idle" } else { 'BOX IDLE seconds=unreadable' })
. (Join-Path $PSScriptRoot 'screen_saver.ps1')
Initialize-SbSaver
$text += Get-SbSaverRow ([SbSaver]::Running()) ([SbSaver]::Asks())
$tmp = "$Out.tmp"
[System.IO.File]::WriteAllLines($tmp, [string[]]$text, (New-Object System.Text.UTF8Encoding($false)))
Move-Item -LiteralPath $tmp -Destination $Out -Force
