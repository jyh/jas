using System.Text.Json;
using System.Text.Json.Nodes;

namespace SbWinUi;

/// <summary>The field over an artboard's name on the canvas (`jas_name_field`; TOOLS.md, "The Artboard tool").</summary>
internal static class NameFieldWire
{
    /// <summary>The artboard whose name is being changed, its drawing's tab, its name, and where the field lies on the canvas in DIPs.</summary>
    internal sealed record Field(string Id, int Tab, string Name, double Left, double Bottom, double Width, double Size)
    {
        /// <summary>Whether `other` is the same field, whatever the view has done since.</summary>
        internal bool Same(Field? other) => other is not null && Id == other.Id && Tab == other.Tab;

        /// <summary>The height of a field whose letters are <see cref="Size"/> high, with its frame.</summary>
        internal double Height => Size * 4 / 3 + 4;
    }

    /// <summary>The engine's answer; null when no name is being changed.</summary>
    internal static Field? Read(string json)
    {
        if (json.Length == 0) { return null; }
        using var doc = JsonDocument.Parse(json);
        var e = doc.RootElement;
        double Of(string key) => e.GetProperty(key).GetDouble();
        return new Field(e.GetProperty("id").GetString() ?? "", e.GetProperty("tab").GetInt32(), e.GetProperty("name").GetString() ?? "",
            Of("left"), Of("bottom"), Of("width"), Of("size"));
    }

    /// <summary>The act for a field that is left: its text becomes the name, or with none all stays.</summary>
    internal static string Left(string id, string? text)
    {
        var with = new JsonObject { ["artboard_id"] = id };
        if (text is not null) { with["new_name"] = text; }
        return new JsonObject { ["action"] = text is null ? "cancel_artboard_rename" : "confirm_artboard_rename", ["params"] = with }.ToJsonString();
    }
}
