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
                                IReadOnlyList<Divider> Dividers, IReadOnlyList<Box> Marks)
    {
        /// <summary>Whether a press in that pane should bring it forward: another one that shows lies before it.</summary>
        internal bool IsBehind(string pane)
        {
            var own = pane switch { "toolbar" => Toolbar, "dock" => Dock, _ => Canvas };
            return !(Maximized && ReferenceEquals(own, Canvas)) && new[] { Toolbar, Canvas, Dock }.Any(p => p.Shown && p.Z > own.Z);
        }
    }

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

    /// <summary>The strip of 4 inside a pane's left or right edge, by which that edge is dragged.</summary>
    internal static Box Side(Box pane, bool right) => new(right ? pane.X + pane.W - 4 : pane.X, pane.Y, 4, pane.H);

    // -- where a tab or a group is let go ("Tabs and groups" of WORKSPACE.md) --

    /// <summary>
    /// A group on the screen: its address, what of it can be seen (<paramref name="Seen"/>),
    /// its whole frame, where its row of tabs ends, and its tabs.
    /// </summary>
    internal sealed record GroupBox(string Key, int DockId, int GroupIdx, Box Seen, Box At, double RowBottom, IReadOnlyList<Box> Tabs);

    /// <summary>A place in a dock: the gap <paramref name="Tab"/> among the tabs of the group, or, without it, the gap <paramref name="Group"/> between groups; and the bar that shows it.</summary>
    internal sealed record Place(int DockId, int Group, int? Tab, Box Bar);

    /// <summary>
    /// The place under the pointer, null over no group: over a tab the gap before
    /// it in its left half and after it from the middle on; over the rest of the
    /// row the end of the tabs; over the body the gap above the group in its upper
    /// half and below it from the middle on. <paramref name="groups"/>: the foremost first.
    /// </summary>
    internal static Place? Find(double x, double y, IReadOnlyList<GroupBox> groups)
    {
        if (groups.FirstOrDefault(g => Holds(g.Seen, x, y)) is not { } on) { return null; }
        if (y < on.RowBottom)
        {
            var tab = on.Tabs.ToList().FindIndex(t => x >= t.X && x < t.X + t.W);
            var gap = tab < 0 ? on.Tabs.Count : Half(x - on.Tabs[tab].X, on.Tabs[tab].W) + tab;
            var bar = gap < on.Tabs.Count ? on.Tabs[gap] with { W = 3 }
                : on.Tabs.Count == 0 ? new Box(on.At.X, on.At.Y, 3, on.RowBottom - on.At.Y)
                : new Box(on.Tabs[^1].X + on.Tabs[^1].W - 3, on.Tabs[^1].Y, 3, on.Tabs[^1].H);
            return new Place(on.DockId, on.GroupIdx, gap, bar);
        }
        var slot = on.GroupIdx + Half(y - on.At.Y, on.At.H);
        var next = groups.FirstOrDefault(g => g.DockId == on.DockId && g.GroupIdx == slot);
        return new Place(on.DockId, slot, null, next is not null ? next.At with { H = 3 } : new Box(on.At.X, on.At.Y + on.At.H - 3, on.At.W, 3));
    }

    /// <summary>The edge of the window that the pointer is at, 20 or nearer, asked in this order; the engine asks the same when it is let go.</summary>
    internal static string? Near(double x, double y, double w, double h) =>
        x <= 20 ? "left" : x >= w - 20 ? "right" : y >= h - 20 ? "bottom" : null;

    /// <summary>The line that shows an edge.</summary>
    internal static Box EdgeLine(string edge, double w, double h) => edge switch
    {
        "left" => new Box(0, 0, 4, h),
        "right" => new Box(w - 4, 0, 4, h),
        _ => new Box(0, h - 4, w, 4),
    };

    /// <summary>What two rectangles share.</summary>
    internal static Box Cut(Box a, Box b)
    {
        var (x, y) = (a.X > b.X ? a.X : b.X, a.Y > b.Y ? a.Y : b.Y);
        return new Box(x, y, AtLeast0(Math.Min(a.X + a.W, b.X + b.W) - x), AtLeast0(Math.Min(a.Y + a.H, b.Y + b.H) - y));
    }

    private static int Half(double along, double of) => along < of / 2 ? 0 : 1;
    private static bool Holds(Box b, double x, double y) => x >= b.X && y >= b.Y && x < b.X + b.W && y < b.Y + b.H;
}
