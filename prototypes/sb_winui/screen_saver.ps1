# screen_saver.ps1 -- the screen saver, for a script that runs on the desktop.
#
# While a screen saver is up, Windows shows another desktop, and SendInput from
# this one inserts nothing: every press of a run is lost, and the app is blamed
# for it. The box had a saver after one minute without input, and from
# 2026-12-26 on the nightly's hand pressed into it.
#
# A saver that asks for no password goes at a touch of the mouse, and its window
# goes when it is asked to close, which is what this does. The next one comes only
# after the box's minutes without input, and the presses that follow are input.
# One that asks for a password is a lock, and is left alone.
#
# Each of the two questions is answered yes, no or unreadable, and unreadable is
# never taken for "nothing is up".
#
# No setting is read past these two questions, and none is changed.

# What to do about it. Pure: harness_selftest.ps1 drives every answer.
function Get-SbSaverStep([string]$Running, [string]$Asks) {
    if ($Running -ceq 'no') { return 'none' }
    if ($Running -cne 'yes') { return 'unreadable' }
    if ($Asks -ceq 'no') { return 'end' }
    return 'locked'
}

# The row for box_windows.ps1's read, and for a receipt.
function Get-SbSaverRow([string]$Running, [string]$Asks) { return "BOX SAVER running=$Running asks=$Asks" }

# Why the box is not ready, from that row; '' when the row is no reason. A read
# from before this row was written has none, and that is no reason either.
function Get-SbSaverReason($Rows) {
    $row = @(@($Rows) | Where-Object { $null -ne $_ } | ForEach-Object { "$_".TrimEnd() } | Where-Object { $_ -cmatch '^BOX SAVER ' })
    if ($row.Count -eq 0) { return '' }
    if ($row[0] -cnotmatch '^BOX SAVER running=(yes|no|unreadable) asks=(yes|no|unreadable)$') { return 'unreadable screen saver row' }
    switch (Get-SbSaverStep $Matches[1] $Matches[2]) {
        'locked' { return 'locked: a screen saver that asks for a password is up' }
        'unreadable' { return 'whether a screen saver is up could not be read' }
    }
    return ''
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
    static string Ask(uint what) { int v; return !SystemParametersInfo(what, 0, out v, 0) ? "unreadable" : v != 0 ? "yes" : "no"; }
    public static string Running() { return Ask(0x72); } // SPI_GETSCREENSAVERRUNNING
    public static string Asks() { return Ask(0x76); }    // SPI_GETSCREENSAVESECURE
    // How many windows were asked to close, or "unreadable" when the saver's desktop could not be opened.
    // Text, not a number: Windows PowerShell 5.1 threw on this call when it returned an int
    // ("the result type Int32 of the dynamic binding ..."), and the saver stayed.
    public static string End() {
        IntPtr d = OpenDesktop("Screen-saver", 0, false, 0x81); // read objects, write objects
        if (d == IntPtr.Zero) return "unreadable";
        int n = 0;
        EnumDesktopWindows(d, (h, l) => { if (IsWindowVisible(h) && PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero)) n++; return true; }, IntPtr.Zero);
        CloseDesktop(d);
        return n.ToString();
    }
}
'@
}

# End a saver that is up.
# Returns @{ Clear = <the desktop takes input>; Row = <what was found and done> }.
function Clear-SbScreenSaver {
    Initialize-SbSaver
    $running = [SbSaver]::Running()
    $asks = [SbSaver]::Asks()
    $row = Get-SbSaverRow $running $asks
    $step = Get-SbSaverStep $running $asks
    if ($step -eq 'end') {
        $asked = [SbSaver]::End()
        for ($i = 0; $i -lt 20 -and [SbSaver]::Running() -cne 'no'; $i++) { Start-Sleep -Milliseconds 250 }
        $running = [SbSaver]::Running()
        $row += " asked=$asked still=$running"
    }
    return @{ Clear = ($running -ceq 'no'); Row = $row }
}
