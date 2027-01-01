namespace SbWinUi;

/// <summary>
/// Row 528: canonical cursor token to WinUI 3 <c>InputSystemCursorShape</c>
/// mapping table, pinned to <c>test_fixtures/cursor_states/cursor_states.json</c>
/// by <c>prototypes/sb_winui_tests</c>. The engine computes the canonical token
/// (<c>jas_canvas_cursor</c>); the shell only maps that token to
/// a platform cursor shape.
///
/// Pure on purpose, like <see cref="PointerWire"/>: <c>sb_winui_tests</c> links
/// this file directly with no WinUI dependency.
/// </summary>
internal static class CursorWire
{
    /// <summary>
    /// Canonical cursor token to WinUI 3 <c>InputSystemCursorShape</c> name.
    /// <c>null</c> means clear the override (<c>ProtectedCursor = null</c>, used
    /// for <c>"none"</c> where WinUI 3 has no hidden stock shape).
    /// </summary>
    internal static readonly IReadOnlyDictionary<string, string?> ShapeNames =
        new Dictionary<string, string?>(StringComparer.Ordinal)
        {
            ["arrow"] = "Arrow",
            ["default"] = "Arrow",
            ["hollow_arrow"] = "Arrow",
            ["hollow_arrow_plus"] = "Arrow",
            ["crosshair"] = "Cross",
            ["eyedropper"] = "Cross",
            ["open_hand"] = "Hand",
            ["grab"] = "Hand",
            ["grabbing"] = "Hand",
            ["zoom_in"] = "Cross",
            ["zoom-in"] = "Cross",
            ["zoom_out"] = "Cross",
            ["zoom-out"] = "Cross",
            ["move"] = "SizeAll",
            ["copy"] = "SizeAll",
            ["nwse-resize"] = "SizeNorthwestSoutheast",
            ["nesw-resize"] = "SizeNortheastSouthwest",
            ["ns-resize"] = "SizeNorthSouth",
            ["ew-resize"] = "SizeWestEast",
            ["rotate"] = "Hand",
            ["text"] = "IBeam",
            ["ibeam"] = "IBeam",
            ["none"] = null,
        };

    /// <summary>
    /// Resolve a canonical cursor token to its WinUI 3
    /// <c>InputSystemCursorShape</c> name, or <c>null</c> for <c>"none"</c>.
    /// Unknown or empty tokens fall back to <c>"Arrow"</c>.
    /// </summary>
    internal static string? ShapeNameFor(string? canonical)
    {
        if (string.IsNullOrEmpty(canonical)) { return "Arrow"; }
        return ShapeNames.TryGetValue(canonical, out var shape) ? shape : "Arrow";
    }
}
