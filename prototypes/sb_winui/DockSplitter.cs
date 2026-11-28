using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace SbWinUi;

/// <summary>
/// Row 312 (jas STATUS-flask 1068/1076/1080): the strip on the dock column's
/// left edge that a person drags to resize the dock. It is 6 DIP wide and
/// centred on the column's border, as the web's shared-border handle is
/// (`app.rs`, `col-resize`), and shows the west-east resize cursor. It holds no
/// width: the window sends the ask as `resize_pane` and draws the width the
/// engine answers (`pane_widths.dock`), so the 150-500 clamp lives in the
/// engine alone. A subclass only because the cursor is a protected property.
/// </summary>
internal sealed class DockSplitter : Grid
{
    /// <summary>The strip's width (DIPs), centred on the dock column's border.</summary>
    internal const double StripWidth = 6;

    /// <summary>A transparent, hittable strip with the resize cursor and a name a driver can find it by.</summary>
    internal DockSplitter()
    {
        ProtectedCursor = Microsoft.UI.Input.InputSystemCursor.Create(Microsoft.UI.Input.InputSystemCursorShape.SizeWestEast);
        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent);
        Width = StripWidth;
        HorizontalAlignment = HorizontalAlignment.Left;
        Margin = new Thickness(-StripWidth / 2, 0, 0, 0);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(this, "dock_splitter");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(this, "Resize the dock");
    }
}
