namespace SbWinUi;

/// <summary>What the picker for the screen decides without a screen
/// (<see cref="ScreenPicker"/>; PANELS.md, "The Color panel").</summary>
internal static class ScreenPickWire
{
    /// <summary>A pixel as Windows keeps it, 0x??RRGGBB, as the colour the engine reads.</summary>
    internal static string Hex(uint pixel) => $"#{pixel & 0xFFFFFF:x6}";

    /// <summary>The act for what was picked: chosen as a colour of the Color panel is.</summary>
    internal static string Chosen(string hex) => new System.Text.Json.Nodes.JsonObject
    {
        ["action"] = "set_active_color",
        ["params"] = new System.Text.Json.Nodes.JsonObject { ["color"] = hex },
    }.ToJsonString();

    /// <summary>Whether black is easier to read than white on that colour.</summary>
    internal static bool BlackInk(uint pixel) =>
        299 * ((pixel >> 16) & 0xFF) + 587 * ((pixel >> 8) & 0xFF) + 114 * (pixel & 0xFF) > 140_000;

    /// <summary>
    /// The near edge of the glass along one axis: <paramref name="gap"/> beyond the
    /// pointer, and before it where the monitor ends at <paramref name="end"/>, so
    /// that the glass never covers the place it shows.
    /// </summary>
    internal static int GlassAt(int pointer, int size, int gap, int end) =>
        pointer + gap + size <= end ? pointer + gap : pointer - gap - size;
}
