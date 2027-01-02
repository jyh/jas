# screen_saver.ps1 -- the screen saver, for a script that runs on the desktop.
#
# While a screen saver is up, Windows shows another desktop, and SendInput from
# this one inserts nothing: every press of a run is lost, and the app is blamed
# for it. The box had a saver after one minute without input, and from
# 2026-12-26 on the nightly's hand pressed into it.
#
# A saver that asks for no password goes at a touch of the mouse. This does what
# that touch does: it asks the saver's window to close. One that asks for a
# password is a lock, and is left alone.
#
# No setting is read past these two questions, and none is changed.

# What to do about it. Pure: harness_selftest.ps1 drives every answer.
function Get-SbSaverStep([bool]$Running, [bool]$Asks) {
    if (-not $Running) { return 'none' }
    if ($Asks) { return 'locked' }
    return 'end'
}

# The row for box_windows.ps1's read, and for a receipt.
function Get-SbSaverRow([bool]$Running, [bool]$Asks) {
    return "BOX SAVER running=$(if ($Running) { 'yes' } else { 'no' }) asks=$(if ($Asks) { 'yes' } else { 'no' })"
}

function Initialize-SbSaver {
    if ('SbSaver' -as [type]) { return }
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SbSaver {
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr OpenDesktop(string name, uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr d, EnumProc p, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint a, out int value, uint ini);
    [DllImport("kernel32.dll")] static extern uint SetThreadExecutionState(uint state);
    static bool Ask(uint what) { int v; return SystemParametersInfo(what, 0, out v, 0) && v != 0; }
    public static bool Running() { return Ask(0x72); } // SPI_GETSCREENSAVERRUNNING
    public static bool Asks() { return Ask(0x76); }    // SPI_GETSCREENSAVESECURE
    // How many windows were asked to close; -1 when the saver's desktop could not be opened.
    public static int End() {
        IntPtr d = OpenDesktop("Screen-saver", 0, false, 0x81); // read objects, write objects
        if (d == IntPtr.Zero) return -1;
        int n = 0;
        EnumDesktopWindows(d, (h, l) => { if (IsWindowVisible(h) && PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero)) n++; return true; }, IntPtr.Zero);
        CloseDesktop(d);
        return n;
    }
    // Only for as long as the calling process lives.
    public static void HoldOff() { SetThreadExecutionState(0x80000003); } // continuous, system, display
}
'@
}

# End a saver that is up, and hold off the next while this process lives.
# Returns @{ Clear = <the desktop takes input>; Row = <what was found and done> }.
function Clear-SbScreenSaver {
    Initialize-SbSaver
    $running = [SbSaver]::Running()
    $asks = [SbSaver]::Asks()
    $row = Get-SbSaverRow $running $asks
    $step = Get-SbSaverStep $running $asks
    if ($step -eq 'end') {
        $asked = [SbSaver]::End()
        for ($i = 0; $i -lt 20 -and [SbSaver]::Running(); $i++) { Start-Sleep -Milliseconds 250 }
        $running = [SbSaver]::Running()
        $row += " asked=$asked still=$(if ($running) { 'yes' } else { 'no' })"
    }
    [SbSaver]::HoldOff()
    return @{ Clear = (-not $running); Row = $row }
}
