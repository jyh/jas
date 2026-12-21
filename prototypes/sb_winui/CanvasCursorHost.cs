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
    private readonly Dictionary<InputSystemCursorShape, InputSystemCursor> _cache = new();
    private string? _applied;

    /// <summary>
    /// Update the canvas cursor from a canonical token returned by
    /// <see cref="JasCore.jas_canvas_cursor"/>. Maps via
    /// <see cref="CursorWire.ShapeNameFor"/> and caches one
    /// <see cref="InputSystemCursor"/> per shape.
    /// </summary>
    internal void SetCursorName(string? canonical)
    {
        if (string.Equals(_applied, canonical, StringComparison.Ordinal)) { return; }
        _applied = canonical;
        var shape = ToShape(CursorWire.ShapeNameFor(canonical));
        if (shape is null)
        {
            ProtectedCursor = null;
            return;
        }
        if (!_cache.TryGetValue(shape.Value, out var cursor))
        {
            cursor = InputSystemCursor.Create(shape.Value);
            _cache[shape.Value] = cursor;
        }
        ProtectedCursor = cursor;
    }

    private static InputSystemCursorShape? ToShape(string? name) => name switch
    {
        null => null,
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
