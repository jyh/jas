using System.Text.Json;
using System.Text.Json.Nodes;

namespace SbWinUi;

/// <summary>
/// The panes as the engine lays them out (`jas_panes`; WORKSPACE.md, "The window
/// on the screen"). No rule is here: the shell asks with the size of the room and
/// what the hand does, and draws what it reads.
/// </summary>
internal static class PanesWire
{
    /// <summary>A rectangle in the room of the panes, in DIPs.</summary>
    internal readonly record struct Box(double X, double Y, double W, double H);

    /// <summary>One pane: its place, its order from the hindmost up, and how it shows.</summary>
    internal sealed record Pane(Box At, int Z, bool Shown, bool Collapsed);

    /// <summary>The handle between two joined panes, by the number of their snap.</summary>
    internal sealed record Divider(int Snap, bool Across, Box At);

    /// <summary>All panes, the handles, and the lines at the edges a dragged pane has found.</summary>
    internal sealed record Room(Pane Toolbar, Pane Canvas, Pane Dock, bool Maximized,
                                IReadOnlyList<Divider> Dividers, IReadOnlyList<Box> Marks);

    /// <summary>The request: the room, and what a hand does in it, if anything.</summary>
    internal static string Ask(double w, double h, string? hand, string? pane, int? at, double x, double y)
    {
        var req = new JsonObject { ["w"] = w, ["h"] = h };
        if (hand is not null) { (req["hand"], req["x"], req["y"]) = (hand, x, y); }
        if (pane is not null) { req["pane"] = pane; }
        if (at is { } n) { req["at"] = n; }
        return req.ToJsonString();
    }

    /// <summary>The engine's answer; null when it cannot be read.</summary>
    internal static Room? Read(string json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            static Box At(JsonElement e) => new(e.GetProperty("x").GetDouble(), e.GetProperty("y").GetDouble(),
                                                e.GetProperty("w").GetDouble(), e.GetProperty("h").GetDouble());
            var panes = root.GetProperty("panes").EnumerateArray().ToDictionary(
                p => p.GetProperty("pane").GetString() ?? "",
                p => new Pane(At(p), p.GetProperty("z").GetInt32(), p.GetProperty("shown").GetBoolean(), p.GetProperty("collapsed").GetBoolean()));
            return new Room(panes["toolbar"], panes["canvas"], panes["dock"], root.GetProperty("maximized").GetBoolean(),
                root.GetProperty("dividers").EnumerateArray()
                    .Select(d => new Divider(d.GetProperty("at").GetInt32(), d.GetProperty("across").GetBoolean(), At(d))).ToList(),
                root.GetProperty("marks").EnumerateArray().Select(At).ToList());
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or KeyNotFoundException or FormatException or ArgumentException)
        {
            return null;
        }
    }

    /// <summary>
    /// The room that a pane's frame leaves for what stands in it: a border of 1,
    /// and the title bar. A maximised canvas has neither.
    /// </summary>
    internal static Box Inside(Box pane, bool bare) =>
        bare ? pane : new Box(pane.X + 1, pane.Y + 1 + TitleHeight, AtLeast0(pane.W - 2), AtLeast0(pane.H - 2 - TitleHeight));

    internal const double TitleHeight = 20;

    private static double AtLeast0(double v) => v > 0 ? v : 0;
}
