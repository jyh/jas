using System.Globalization;

namespace SbWinUi;

/// <summary>The picture of a sheet in the Print dialog, as the engine's `display` tells it (`ffi_page.rs`).</summary>
internal static class PageWire
{
    /// <summary>Which sheet it is, of how many, and its size in the widget's place in DIPs.</summary>
    internal sealed record Sheet(int Shown, int Count, double W, double H)
    {
        internal string Words => $"{Shown} of {Count}";

        /// <summary>What the button that goes `by` sheets commits; null where there is none.</summary>
        internal string? Go(int by) =>
            Shown + by is var to && to >= 1 && to <= Count ? to.ToString(CultureInfo.InvariantCulture) : null;
    }

    /// <summary>Null when the plan tells of no sheet.</summary>
    internal static Sheet? Read(Func<string, string?> shown)
    {
        double? Of(string key) =>
            double.TryParse(shown(key), NumberStyles.Float, CultureInfo.InvariantCulture, out var n) ? n : null;
        return (Of("page.shown"), Of("page.count"), Of("page.w"), Of("page.h")) is ({ } s, { } c, { } w, { } h)
            ? new Sheet((int)s, (int)c, w, h) : null;
    }
}
