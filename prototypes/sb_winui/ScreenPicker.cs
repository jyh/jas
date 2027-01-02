using System.Runtime.InteropServices;

namespace SbWinUi;

/// <summary>
/// Pick from Screen: a picture of the whole screen as it is now lies over
/// everything, with a magnifying glass at the pointer, and a click takes the
/// colour of its pixel. Escape, the right button or another window ends it with
/// nothing. Windows lends an app no picker of its own, as the Mac and the
/// browsers do. It runs on the thread of the window, whose message loop it shares.
/// </summary>
internal sealed class ScreenPicker
{
    /// <summary>The picker on the screen, if there is one.</summary>
    private static ScreenPicker? _open;
    private static bool _classThere;
    // Windows keeps the pointer to it, so it may not be collected.
    private static readonly WindowProc Proc = OnMessage;

    private const int Seen = 11;
    private readonly Action<string?> _done;
    private int _left, _top, _w, _h, _cell;
    private nint _window, _shot, _shotBits, _shotKeep, _scene, _sceneBits, _sceneKeep;
    private Rect _glass;
    private bool _over;

    private ScreenPicker(Action<string?> done) => _done = done;

    /// <summary>Show it over <paramref name="owner"/>. <paramref name="done"/> gets
    /// "#rrggbb", or null when nothing was picked. False when it could not be shown.</summary>
    internal static bool Show(nint owner, Action<string?> done)
    {
        // The window may have been closed since the menu was clicked.
        if (_open is not null || !IsWindow(owner)) { return false; }
        var picker = new ScreenPicker(done);
        if (!picker.Photograph() || !picker.Cover(owner)) { picker.Free(); return false; }
        return true;
    }

    private bool Photograph()
    {
        (_left, _top, _w, _h) = (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79));
        var screen = GetDC(0);
        if (screen == 0) { return false; }
        (_shot, _shotBits, _shotKeep) = Picture(screen);
        (_scene, _sceneBits, _sceneKeep) = Picture(screen);
        var ok = _shotBits != 0 && _sceneBits != 0
            && BitBlt(_shot, 0, 0, _w, _h, screen, _left, _top, CopyWithLayers)
            && BitBlt(_scene, 0, 0, _w, _h, _shot, 0, 0, Copy);
        ReleaseDC(0, screen);
        return ok;
    }

    /// <summary>A drawing surface of the size of the screen, its pixels, and what
    /// it held before.</summary>
    private (nint Dc, nint Bits, nint Before) Picture(nint like)
    {
        var dc = CreateCompatibleDC(like);
        if (dc == 0) { return (0, 0, 0); }
        var info = new BitmapInfo { Size = 40, Width = _w, Height = -_h, Planes = 1, BitCount = 32 };
        var bitmap = CreateDIBSection(dc, ref info, 0, out var bits, 0, 0);
        return bitmap == 0 ? (dc, 0, 0) : (dc, bits, SelectObject(dc, bitmap));
    }

    private bool Cover(nint owner)
    {
        const string name = "JasScreenPicker";
        var here = GetModuleHandleW(null);
        if (!_classThere)
        {
            var c = new WindowClass
            {
                Size = (uint)Marshal.SizeOf<WindowClass>(), Instance = here, Cursor = LoadCursorW(0, Cross),
                Proc = Marshal.GetFunctionPointerForDelegate(Proc), Name = Marshal.StringToHGlobalUni(name),
            };
            _classThere = RegisterClassExW(ref c) != 0;
            Marshal.FreeHGlobal(c.Name);
        }
        _open = this;
        _window = CreateWindowExW(TopMost | NoTaskbar, name, "Pick from Screen", Popup, _left, _top, _w, _h, owner, 0, here, 0);
        if (_window == 0) { _open = null; return false; }
        _cell = 12 * (int)GetDpiForWindow(owner) / 96;
        ShowWindow(_window, 5);
        SetForegroundWindow(_window);
        // Any of these may already have ended it, when another window came between.
        if (_over) { return true; }
        if (GetForegroundWindow() != _window)
        {
            // Without the keyboard Escape could not end it.
            _over = true;
            _open = null;
            DestroyWindow(_window);
            return false;
        }
        SetFocus(_window);
        if (GetCursorPos(out var p)) { Look(p.X - _left, p.Y - _top); }
        return true;
    }

    private static nint OnMessage(nint window, uint message, nint w, nint l)
    {
        // Messages of a window just being made or already closed are nobody's.
        if (_open is not { } me || me._window != window) { return DefWindowProcW(window, message, w, l); }
        switch (message)
        {
            case 0x000F: // WM_PAINT
                var dc = BeginPaint(window, out var paint);
                BitBlt(dc, paint.Dirty.Left, paint.Dirty.Top, paint.Dirty.Right - paint.Dirty.Left,
                       paint.Dirty.Bottom - paint.Dirty.Top, me._scene, paint.Dirty.Left, paint.Dirty.Top, Copy);
                EndPaint(window, ref paint);
                return 0;
            case 0x0014: // WM_ERASEBKGND
                return 1;
            case 0x02E0: // WM_DPICHANGED: it covers every monitor and keeps its size
                return 0;
            case 0x0200: // WM_MOUSEMOVE
                me.Look((short)(l & 0xFFFF), (short)((l >> 16) & 0xFFFF));
                return 0;
            case 0x0202: // WM_LBUTTONUP: the whole click is the picker's
                me.End(me.At((short)(l & 0xFFFF), (short)((l >> 16) & 0xFFFF)) is { } pixel ? ScreenPickWire.Hex(pixel) : null);
                return 0;
            case 0x0205: // WM_RBUTTONUP
            case 0x0010: // WM_CLOSE
            case 0x0002: // WM_DESTROY: the app's window went, and this one with it
            case 0x0006 when (w & 0xFFFF) == 0: // WM_ACTIVATE: another window has come
            case 0x0100 when w == 0x1B: // WM_KEYDOWN: Escape
                me.End(null);
                return 0;
            default:
                return DefWindowProcW(window, message, w, l);
        }
    }

    private uint? At(int x, int y) =>
        _shotBits != 0 && x >= 0 && y >= 0 && x < _w && y < _h ? (uint)Marshal.ReadInt32(_shotBits, 4 * (y * _w + x)) : null;

    /// <summary>The glass shows the place of the pointer now: its pixels, large,
    /// the one that a click takes framed, and below them its colour.</summary>
    private void Look(int x, int y)
    {
        if (At(x, y) is not { } pixel) { return; }
        BitBlt(_scene, _glass.Left, _glass.Top, _glass.Right - _glass.Left, _glass.Bottom - _glass.Top,
               _shot, _glass.Left, _glass.Top, Copy);
        InvalidateRect(_window, ref _glass, false);
        var monitor = new MonitorInfo { Size = 40 };
        GetMonitorInfoW(MonitorFromPoint(new Spot { X = x + _left, Y = y + _top }, 2), ref monitor);
        var (side, band) = (Seen * _cell, 2 * _cell);
        var left = ScreenPickWire.GlassAt(x, side, 2 * _cell, monitor.All.Right - _left);
        var top = ScreenPickWire.GlassAt(y, side + band, 2 * _cell, monitor.All.Bottom - _top);
        _glass = new Rect { Left = left - 1, Top = top - 1, Right = left + side + 1, Bottom = top + side + band + 1 };
        Fill(_glass, 0);
        StretchBlt(_scene, left, top, side, side, _shot, x - Seen / 2, y - Seen / 2, Seen, Seen, Copy);
        var middle = Seen / 2 * _cell;
        var one = new Rect { Left = left + middle, Top = top + middle, Right = left + middle + _cell, Bottom = top + middle + _cell };
        var ink = ScreenPickWire.BlackInk(pixel) ? 0u : 0xFFFFFF;
        SetDCBrushColor(_scene, ink);
        FrameRect(_scene, ref one, GetStockObject(DcBrush));
        var name = new Rect { Left = left, Top = top + side, Right = left + side, Bottom = top + side + band };
        // GDI writes a colour as 0x00BBGGRR.
        Fill(name, ((pixel & 0xFF) << 16) | (pixel & 0xFF00) | ((pixel >> 16) & 0xFF));
        SetBkMode(_scene, 1);
        SetTextColor(_scene, ink);
        var hex = ScreenPickWire.Hex(pixel);
        DrawTextW(_scene, hex, hex.Length, ref name, Centred);
        InvalidateRect(_window, ref _glass, false);
    }

    private void Fill(Rect at, uint color)
    {
        SetDCBrushColor(_scene, color);
        FillRect(_scene, ref at, GetStockObject(DcBrush));
    }

    private void End(string? color)
    {
        if (_over) { return; }
        _over = true;
        // Before the window goes: its last messages are nobody's.
        _open = null;
        DestroyWindow(_window);
        Free();
        _done(color);
    }

    private void Free()
    {
        foreach (var (dc, before) in new[] { (_shot, _shotKeep), (_scene, _sceneKeep) })
        {
            if (before != 0) { DeleteObject(SelectObject(dc, before)); }
            if (dc != 0) { DeleteDC(dc); }
        }
        _shot = _scene = _shotBits = _sceneBits = _shotKeep = _sceneKeep = 0;
    }

    private const uint Copy = 0x00CC0020, CopyWithLayers = 0x40CC0020, Popup = 0x80000000, TopMost = 8, NoTaskbar = 0x80, Centred = 0x25;
    private const int DcBrush = 18, Cross = 32515;

    private delegate nint WindowProc(nint window, uint message, nint w, nint l);

    [StructLayout(LayoutKind.Sequential)]
    private struct Spot { public int X, Y; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { public uint Size; public Rect All, Work; public uint Flags; }

    [StructLayout(LayoutKind.Sequential)]
    private struct WindowClass
    {
        public uint Size, Style;
        public nint Proc;
        public int ClassExtra, WindowExtra;
        public nint Instance, Icon, Cursor, Background, Menu, Name, SmallIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Paint
    {
        public nint Dc;
        public int Erase;
        public Rect Dirty;
        public int Restore, Update;
        public long Reserved0, Reserved1, Reserved2, Reserved3;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfo
    {
        public uint Size;
        public int Width, Height;
        public ushort Planes, BitCount;
        public uint Compression, ImageSize;
        public int PerMeterX, PerMeterY;
        public uint Used, Important, FirstColor;
    }

    [DllImport("user32.dll")] private static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] private static extern nint GetDC(nint window);
    [DllImport("user32.dll")] private static extern int ReleaseDC(nint window, nint dc);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(nint window);
    [DllImport("user32.dll")] private static extern nint LoadCursorW(nint instance, nint name);
    [DllImport("user32.dll")] private static extern ushort RegisterClassExW(ref WindowClass c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint CreateWindowExW(uint exStyle, string name, string title, uint style, int x, int y, int w, int h,
                                               nint owner, nint menu, nint instance, nint param);
    [DllImport("user32.dll")] private static extern bool DestroyWindow(nint window);
    [DllImport("user32.dll")] private static extern nint DefWindowProcW(nint window, uint message, nint w, nint l);
    [DllImport("user32.dll")] private static extern bool ShowWindow(nint window, int how);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(nint window);
    [DllImport("user32.dll")] private static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] private static extern bool IsWindow(nint window);
    [DllImport("user32.dll")] private static extern nint SetFocus(nint window);
    [DllImport("user32.dll")] private static extern bool GetCursorPos(out Spot at);
    [DllImport("user32.dll")] private static extern nint MonitorFromPoint(Spot at, uint orElse);
    [DllImport("user32.dll")] private static extern bool GetMonitorInfoW(nint monitor, ref MonitorInfo info);
    [DllImport("user32.dll")] private static extern bool InvalidateRect(nint window, ref Rect at, bool erase);
    [DllImport("user32.dll")] private static extern nint BeginPaint(nint window, out Paint paint);
    [DllImport("user32.dll")] private static extern bool EndPaint(nint window, ref Paint paint);
    [DllImport("user32.dll")] private static extern int FillRect(nint dc, ref Rect at, nint brush);
    [DllImport("user32.dll")] private static extern int FrameRect(nint dc, ref Rect at, nint brush);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int DrawTextW(nint dc, string text, int length, ref Rect at, uint how);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern nint GetModuleHandleW(string? name);
    [DllImport("gdi32.dll")] private static extern nint CreateCompatibleDC(nint dc);
    [DllImport("gdi32.dll")] private static extern bool DeleteDC(nint dc);
    [DllImport("gdi32.dll")]
    private static extern nint CreateDIBSection(nint dc, ref BitmapInfo info, uint usage, out nint bits, nint section, uint offset);
    [DllImport("gdi32.dll")] private static extern nint SelectObject(nint dc, nint what);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(nint what);
    [DllImport("gdi32.dll")] private static extern nint GetStockObject(int which);
    [DllImport("gdi32.dll")] private static extern uint SetDCBrushColor(nint dc, uint color);
    [DllImport("gdi32.dll")] private static extern int SetBkMode(nint dc, int mode);
    [DllImport("gdi32.dll")] private static extern uint SetTextColor(nint dc, uint color);
    [DllImport("gdi32.dll")]
    private static extern bool BitBlt(nint to, int x, int y, int w, int h, nint from, int fromX, int fromY, uint how);
    [DllImport("gdi32.dll")]
    private static extern bool StretchBlt(nint to, int x, int y, int w, int h, nint from, int fromX, int fromY, int fromW, int fromH, uint how);
}
