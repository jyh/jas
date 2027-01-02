using System.Globalization;

namespace SbWinUi;

/// <summary>What the pane's fields and rows decide without a window, so that the desktop-less runner can ask it.</summary>
internal static class FieldWire
{
    /// <summary>
    /// A text field that the engine hears of at every letter. WinUI says that the
    /// text changed after the change, and also when the shell put the text there,
    /// so what is sent is told from what was last sent or put.
    /// </summary>
    internal sealed class Typed
    {
        internal string Last { get; set; } = "";

        /// <summary>Something was typed and not yet committed: the behaviors wait for it.</summary>
        internal bool Owed { get; set; }

        internal bool Sends(string text)
        {
            if (string.Equals(text, Last, StringComparison.Ordinal)) { return false; }
            (Last, Owed) = (text, true);
            return true;
        }
    }

    /// <summary>
    /// The key that a number's field sends with its text for the engine to step it
    /// (WIDGET_EVENTS.md), from the key's name here; null for any other, and for a
    /// key that means something else: the field's own, or one with Shift held,
    /// which marks text.
    /// </summary>
    internal static string? StepKey(string kind, bool otherwise, string virtualKey) =>
        kind != "number_input" || otherwise ? null : virtualKey switch { "Up" => "ArrowUp", "Down" => "ArrowDown", _ => null };

    /// <summary>
    /// Where the mark of a colour picker's surface goes, in the surface's units,
    /// from the engine's `v` or `u,v`. Null when it says none, or something else.
    /// </summary>
    internal static (double X, double Y)? MarkAt(string? mark, double width, double height)
    {
        var parts = (mark ?? "").Split(',');
        var said = new List<double>();
        foreach (var part in parts)
        {
            if (!double.TryParse(part, NumberStyles.Float, CultureInfo.InvariantCulture, out var n) || !double.IsFinite(n)) { return null; }
            said.Add(n);
        }
        return said.Count switch { 1 => (0, said[0] * height), 2 => (said[0] * width, said[1] * height), _ => null };
    }

    /// <summary>What a swatch shows; a ring of 0 is a full square, and no colour paints nothing.</summary>
    internal readonly record struct Face(string? Colour, double Ring, bool Crossed, bool Dashed);

    /// <summary>A swatch's face from the core's word for it: a colour, `none`, or `empty`.</summary>
    internal static Face FaceOf(string? said, bool hollow) =>
        new(said == "none" ? "#ffffff" : said, hollow ? 6 : 0, said == "none", string.IsNullOrEmpty(said) || said == "empty");

    /// <summary>How pale a control is that cannot be used (WIDGET_EVENTS.md): the other kinds show it in their own way.</summary>
    internal static double Pale(string kind, bool off) =>
        !off ? 1 : kind is "button" or "icon_button" ? 0.35 : kind is "toggle" or "checkbox" or "radio" or "icon_select" ? 0.4 : 1;

    /// <summary>What is left of a length, if anything.</summary>
    internal static double Without(double whole, double part) => whole > part ? whole - part : 0;

    /// <summary>A `bind.opacity` as the core says it, and full for what is none.</summary>
    internal static double Opacity(string? bound) =>
        double.TryParse(bound, NumberStyles.Float, CultureInfo.InvariantCulture, out var o) && o >= 0 && o <= 1 ? o : 1;

    /// <summary>The plan path of the container of the control at <paramref name="path"/>: "[3,0,1]" stands in "[3,0]".</summary>
    internal static string RowOf(string path)
    {
        var at = path.LastIndexOf(',');
        return at < 0 ? "[]" : path[..at] + "]";
    }
}
