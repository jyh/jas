using System.Text.Json;
using System.Text.Json.Nodes;

namespace SbWinUi;

/// <summary>
/// The rows of a panel under a hand that drags them (`jas_row_drag`; layers.yaml,
/// "Drag-and-Drop"). The shell tells which row the pointer is over and how far
/// down it; where the rows would land, and what shows it, is the engine's answer.
/// </summary>
internal static class RowWire
{
    /// <summary>The engine's answer: whether a drag is under way, and the mark to draw.</summary>
    internal sealed record Answer(bool Held, bool DocChanged, bool Refused, string? Row, string Edge, double X, string? Opens, int AfterMs);

    /// <summary>The row under a point of the panel that can be dragged or dropped on, and how far down it the point is (0 to 1); the empty path under them all.</summary>
    internal static (string Path, double At)? RowAt(IEnumerable<PanelWire.HitBox> rows, double x, double y)
    {
        double? end = null;
        foreach (var r in rows.Where(r => r.Events.Contains("drag_end")))
        {
            end = r.Y + r.H;
            if (x >= r.X && x < r.X + r.W && y >= r.Y && y < r.Y + r.H) { return (r.Path, (y - r.Y) / r.H); }
        }
        return y >= end ? ("", 1) : null;
    }

    /// <summary>The request: what the hand does, over which row if over any.</summary>
    internal static string Ask(string panel, string hand, (string Path, double At)? over)
    {
        var req = new JsonObject { ["panel"] = panel, ["hand"] = hand };
        if (over is { Path: "" }) { req["below"] = true; }
        else if (over is { } o) { (req["row"], req["at"]) = (JsonNode.Parse(o.Path), o.At); }
        return req.ToJsonString();
    }

    /// <summary>The answer; null when it cannot be read.</summary>
    internal static Answer? Read(string json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            var e = doc.RootElement;
            JsonElement? Of(string key) => e.TryGetProperty(key, out var v) && v.ValueKind != JsonValueKind.Null ? v : null;
            return new Answer(e.GetProperty("held").GetBoolean(), e.GetProperty("doc_changed").GetBoolean(),
                Of("refused")?.GetBoolean() ?? false, Of("row")?.GetRawText(), Of("edge")?.GetString() ?? "",
                Of("x")?.GetDouble() ?? 0, Of("opens")?.GetRawText(), Of("after_ms")?.GetInt32() ?? 0);
        }
        catch (Exception ex) when (ex is JsonException or KeyNotFoundException or InvalidOperationException or FormatException) { return null; }
    }

    /// <summary>The panel and the row that it should scroll to (`jas_row_to_show`); null for none.</summary>
    internal static (string Panel, string Row)? ReadShow(string json)
    {
        if (json.Length == 0) { return null; }
        using var doc = JsonDocument.Parse(json);
        return (doc.RootElement.GetProperty("panel").GetString() ?? "", doc.RootElement.GetProperty("row").GetRawText());
    }

    /// <summary>Where the mark is drawn: a line 2 high at the row's edge, or its whole outline; null for none.</summary>
    internal static PanesWire.Box? Mark(Answer? told, IEnumerable<PanelWire.HitBox> rows)
    {
        if (told is not { Refused: false, Row: { } path } || rows.FirstOrDefault(r => r.Path == path) is not { } row) { return null; }
        // A row that lies deeper than the panel is wide has no room for a line.
        var line = told.X < row.W ? row.W - told.X : 0;
        return told.Edge switch
        {
            "top" => new(row.X + told.X, row.Y, line, 2),
            "bottom" => new(row.X + told.X, row.Y + row.H - 2, line, 2),
            _ => new(row.X, row.Y, row.W, row.H),
        };
    }
}
