using Microsoft.UI.Xaml.Media;

namespace SbWinUi;

/// <summary>
/// The paints of the window's own parts, by the theme's names: one brush each,
/// shared by all that it colours, so an appearance that is chosen colours them
/// all at once (<see cref="Take"/>). Until the first arrangement arrives they
/// are those of the plain appearance. Made and changed on the UI thread.
/// </summary>
internal sealed class Paints
{
    internal SolidColorBrush Window { get; } = Of(0x2E, 0x2E, 0x2E);
    internal SolidColorBrush Pane { get; } = Of(0x3C, 0x3C, 0x3C);
    internal SolidColorBrush Bar { get; } = Of(0x33, 0x33, 0x33);
    internal SolidColorBrush Edge { get; } = Of(0x55, 0x55, 0x55);
    internal SolidColorBrush Ink { get; } = Of(0xCC, 0xCC, 0xCC);
    internal SolidColorBrush Muted { get; } = Of(0x99, 0x99, 0x99);
    internal SolidColorBrush Checked { get; } = Of(0x50, 0x50, 0x50);
    internal SolidColorBrush Accent { get; } = Of(0x4A, 0x90, 0xD9);

    /// <summary>The appearance the paints are of; empty before the first arrangement.</summary>
    internal string Name { get; private set; } = "";

    /// <summary>The ink as the SVG of an icon takes it, for its `currentColor`.</summary>
    internal string InkHex => $"#{Ink.Color.R:X2}{Ink.Color.G:X2}{Ink.Color.B:X2}";

    internal void Take(Look look)
    {
        void Set(SolidColorBrush brush, string name)
        {
            if (look.Colors.TryGetValue(name, out var c)) { brush.Color = Windows.UI.Color.FromArgb(0xFF, c.R, c.G, c.B); }
        }
        Set(Window, "window_bg");
        Set(Pane, "pane_bg");
        Set(Bar, "pane_bg_dark");
        Set(Edge, "border");
        Set(Ink, "text");
        Set(Muted, "text_dim");
        Set(Checked, "button_checked");
        Set(Accent, "accent");
        Name = look.Name;
    }

    private static SolidColorBrush Of(byte r, byte g, byte b) => new(Windows.UI.Color.FromArgb(0xFF, r, g, b));
}
