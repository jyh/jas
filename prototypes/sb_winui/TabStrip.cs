using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace SbWinUi;

/// <summary>
/// Row 194 (WORKSPACE.md "A Group's Tab Bar"): a dock group's row of tabs.
/// Each child is one tab. When the tabs do not fit, each one's LABEL shrinks,
/// never its padding, by <see cref="DockWire.TabWidths"/> (the web's flex-shrink
/// law), and the label's own <c>TextTrimming</c> cuts it with an ellipsis. The
/// row it replaces was a <c>StackPanel</c>, which gave every tab its natural
/// width, so a fourth tab was clipped to a sliver at the column's edge (flask
/// STATUS 1064: Window > Gradient left dock4's Gradient tab 9 px wide).
/// </summary>
internal sealed class TabStrip : Panel
{
    /// <summary>The part of a tab that never shrinks: its margin, border and padding (DIPs).</summary>
    private static double FixedPart(UIElement child)
    {
        if (child is not FrameworkElement fe) { return 0; }
        var w = fe.Margin.Left + fe.Margin.Right;
        if (fe is Control c) { w += c.Padding.Left + c.Padding.Right + c.BorderThickness.Left + c.BorderThickness.Right; }
        return w;
    }

    /// <summary>
    /// Each tab's natural width (measured unbounded), its fixed part, and the
    /// widths the law gives them in <paramref name="width"/> DIPs.
    /// </summary>
    private (double[] Natural, double[] Widths) Plan(double width, double height)
    {
        var kids = Children;
        var natural = new double[kids.Count];
        var fixeds = new double[kids.Count];
        for (var i = 0; i < kids.Count; i++)
        {
            kids[i].Measure(new Size(double.PositiveInfinity, height));
            natural[i] = kids[i].DesiredSize.Width;
            fixeds[i] = FixedPart(kids[i]);
        }
        return (natural, DockWire.TabWidths(natural, fixeds, width));
    }

    /// <summary>The widths the last measure gave, which the arrange places.</summary>
    private double[] _widths = Array.Empty<double>();

    /// <summary>Measures every tab at the width the law gives it.</summary>
    protected override Size MeasureOverride(Size availableSize)
    {
        var (natural, widths) = Plan(availableSize.Width, availableSize.Height);
        _widths = widths;
        double total = 0, height = 0;
        for (var i = 0; i < Children.Count; i++)
        {
            // A shrunk tab is measured in its own width, so its label trims.
            if (widths[i] < natural[i]) { Children[i].Measure(new Size(widths[i], availableSize.Height)); }
            if (Children[i].DesiredSize.Height > height) { height = Children[i].DesiredSize.Height; }
            total += widths[i];
        }
        return new Size(double.IsPositiveInfinity(availableSize.Width) ? total : Math.Min(total, availableSize.Width), height);
    }

    /// <summary>
    /// Places the tabs left to right, each in the width the last measure gave
    /// it. It never measures: a measure here could change a tab's desired size
    /// on every pass and start a layout cycle.
    /// </summary>
    protected override Size ArrangeOverride(Size finalSize)
    {
        double x = 0;
        for (var i = 0; i < Children.Count; i++)
        {
            var w = i < _widths.Length ? _widths[i] : Children[i].DesiredSize.Width;
            Children[i].Arrange(new Rect(x, 0, w, finalSize.Height));
            x += w;
        }
        return finalSize;
    }
}
