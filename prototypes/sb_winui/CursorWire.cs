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
    /// Canonical cursor token to WinUI 3 <c>InputSystemCursorShape</c> name, or
    /// <c>art:</c> and the name of a drawing of <see cref="CursorArt"/> where
    /// WinUI 3 has no such shape (<c>art:blank</c> shows nothing at all).
    /// </summary>
    internal static readonly IReadOnlyDictionary<string, string> ShapeNames =
        new Dictionary<string, string>(StringComparer.Ordinal)
        {
            ["arrow"] = "Arrow",
            ["default"] = "Arrow",
            ["hollow_arrow"] = "art:hollow_arrow",
            ["hollow_arrow_plus"] = "art:hollow_arrow_plus",
            ["crosshair"] = "Cross",
            ["eyedropper"] = "Cross",
            ["open_hand"] = "art:open_hand",
            ["grab"] = "art:open_hand",
            ["grabbing"] = "art:grabbing",
            ["zoom_in"] = "art:zoom_in",
            ["zoom-in"] = "art:zoom_in",
            ["zoom_out"] = "art:zoom_out",
            ["zoom-out"] = "art:zoom_out",
            ["move"] = "SizeAll",
            ["copy"] = "art:copy",
            ["nwse-resize"] = "SizeNorthwestSoutheast",
            ["nesw-resize"] = "SizeNortheastSouthwest",
            ["ns-resize"] = "SizeNorthSouth",
            ["ew-resize"] = "SizeWestEast",
            ["text"] = "IBeam",
            ["ibeam"] = "IBeam",
            ["none"] = "art:blank",
        };

    /// <summary>
    /// Resolve a canonical cursor token to its WinUI 3
    /// <c>InputSystemCursorShape</c> name or its drawing.
    /// Unknown or empty tokens fall back to <c>"Arrow"</c>.
    /// </summary>
    internal static string ShapeNameFor(string? canonical)
    {
        if (string.IsNullOrEmpty(canonical)) { return "Arrow"; }
        return ShapeNames.TryGetValue(canonical, out var shape) ? shape : "Arrow";
    }
}
