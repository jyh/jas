using Microsoft.UI.Input;
using Microsoft.UI.Xaml.Controls;

namespace SbWinUi;

/// <summary>
/// Row 528: thin <see cref="Grid"/> wrapper around the canvas surface that
/// exposes <c>UIElement.ProtectedCursor</c> (the same subclass pattern
/// <see cref="DockSplitter"/> uses). Child elements (<c>SwapChainPanel</c> and
/// <c>HitShield</c>) inherit the cursor set here.
/// </summary>
internal sealed class CanvasCursorHost : Grid
{
    private readonly Dictionary<string, InputCursor> _cache = new();
    private string? _applied;

    /// <summary>
    /// Update the canvas cursor from a canonical token returned by
    /// <see cref="JasCore.jas_canvas_cursor"/>. Maps via
    /// <see cref="CursorWire.ShapeNameFor"/> and caches one
    /// cursor per shape.
    /// </summary>
    internal void SetCursorName(string? canonical)
    {
        if (string.Equals(_applied, canonical, StringComparison.Ordinal)) { return; }
        _applied = canonical;
        ProtectedCursor = CursorFor(CursorWire.ShapeNameFor(canonical));
    }

    /// <summary>The cursor of a stock shape, or one drawn for this screen's scale.</summary>
    private InputCursor CursorFor(string shape)
    {
        const string Art = "art:";
        var scale = XamlRoot?.RasterizationScale ?? 1.0;
        var key = shape.StartsWith(Art, StringComparison.Ordinal) ? $"{shape}@{scale}" : shape;
        if (!_cache.TryGetValue(key, out var cursor))
        {
            cursor = (key == shape ? null : Drawn(shape[Art.Length..], scale)) ?? InputSystemCursor.Create(ToShape(shape));
            _cache[key] = cursor;
        }
        return cursor;
    }

    /// <summary>
    /// A cursor from the pixels of <see cref="CursorArt"/>: Win32 makes it, and
    /// WinUI takes it through `IInputCursorStaticsInterop` (the Windows App SDK's
    /// `Microsoft.UI.Input.InputCursor.Interop.h`). Null when either refuses; the
    /// stock arrow is shown then. The few that are made live as long as the app.
    /// </summary>
    private static unsafe InputCursor? Drawn(string name, double scale)
    {
        if (CursorArt.Draw(name, scale) is not { } art) { return null; }
        // The mask says where there is nothing, which a blank cursor needs: with
        // no alpha anywhere Windows goes by the mask alone.
        var row = (art.Pixels + 15) / 16 * 2;
        var mask = new byte[row * art.Pixels];
        for (var i = 0; i < art.Pixels * art.Pixels; i++)
        {
            if (art.Bgra[i * 4 + 3] == 0) { mask[i / art.Pixels * row + i % art.Pixels / 8] |= (byte)(0x80 >> (i % art.Pixels % 8)); }
        }
        IntPtr colour, shape;
        fixed (byte* p = art.Bgra) { colour = CreateBitmap(art.Pixels, art.Pixels, 1, 32, p); }
        fixed (byte* p = mask) { shape = CreateBitmap(art.Pixels, art.Pixels, 1, 1, p); }
        var info = new IconInfo { HotX = art.HotX, HotY = art.HotY, Mask = shape, Colour = colour };
        var made = CreateIconIndirect(ref info);
        DeleteObject(colour);
        DeleteObject(shape);
        if (made == IntPtr.Zero) { return null; }
        try
        {
            using var factory = WinRT.ActivationFactory.Get("Microsoft.UI.Input.InputCursor", new Guid("ac6f5065-90c4-46ce-beb7-05e138e54117"));
            IntPtr taken;
            // After IUnknown's three and IInspectable's three comes `CreateFromHCursor`.
            var create = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, IntPtr*, int>)(*(void***)factory.ThisPtr)[6];
            System.Runtime.InteropServices.Marshal.ThrowExceptionForHR(create(factory.ThisPtr, made, &taken));
            try { return WinRT.MarshalInspectable<InputCursor>.FromAbi(taken); }
            finally { System.Runtime.InteropServices.Marshal.Release(taken); }
        }
        catch (Exception ex)
        {
            System.Diagnostics.Debug.WriteLine($"cursor {name}: {ex.Message}");
            return null;
        }
    }

    [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
    private struct IconInfo
    {
        /// <summary>0: a cursor, with a hot point.</summary>
        public int IsIcon;
        public int HotX;
        public int HotY;
        public IntPtr Mask;
        public IntPtr Colour;
    }

    [System.Runtime.InteropServices.DllImport("gdi32.dll")]
    private static extern unsafe IntPtr CreateBitmap(int width, int height, uint planes, uint bitsPerPixel, byte* bits);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")]
    private static extern bool DeleteObject(IntPtr made);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern IntPtr CreateIconIndirect(ref IconInfo info);

    private static InputSystemCursorShape ToShape(string name) => name switch
    {
        "Arrow" => InputSystemCursorShape.Arrow,
        "Cross" => InputSystemCursorShape.Cross,
        "Hand" => InputSystemCursorShape.Hand,
        "IBeam" => InputSystemCursorShape.IBeam,
        "SizeAll" => InputSystemCursorShape.SizeAll,
        "SizeNorthwestSoutheast" => InputSystemCursorShape.SizeNorthwestSoutheast,
        "SizeNortheastSouthwest" => InputSystemCursorShape.SizeNortheastSouthwest,
        "SizeNorthSouth" => InputSystemCursorShape.SizeNorthSouth,
        "SizeWestEast" => InputSystemCursorShape.SizeWestEast,
        _ => InputSystemCursorShape.Arrow,
    };
}
