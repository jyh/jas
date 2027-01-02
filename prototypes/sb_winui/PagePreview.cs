using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace SbWinUi;

/// <summary>
/// The Print dialog's picture of a sheet, and under it the two buttons that go
/// through the sheets with `1 of 3` between them (ARTBOARDS_PRINT.md, "The picture
/// of the page"). The engine paints the picture and says which sheet it is.
/// </summary>
internal sealed partial class PagePreview : Grid
{
    /// <summary>The height of the buttons' row, which the engine's layout leaves under the picture's place, and the gap above it.</summary>
    private const double Foot = 20, Gap = 8;
    private readonly Border _paper;
    private readonly Image _image = new Image { Stretch = Stretch.Fill };
    private readonly TextBlock _words;
    private readonly Button _back, _on;
    private readonly string _name;
    private string? _drawn = "";
    private PageWire.Sheet? _sheet;

    /// <param name="commit">Takes the number of the sheet that a button asks for.</param>
    internal PagePreview(string id, string name, Brush ink, Brush edge, Action<string> commit)
    {
        _name = name;
        _paper = new Border
        {
            Background = new SolidColorBrush(Microsoft.UI.Colors.White), BorderBrush = edge, BorderThickness = new Thickness(1),
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Child = _image,
        };
        _words = new TextBlock { FontSize = 12, Foreground = ink, VerticalAlignment = VerticalAlignment.Center };
        Button Arrow(string face, string called, string part, int by)
        {
            var b = new Button { Content = face, FontSize = 14, Foreground = ink, Padding = new Thickness(6, -3, 6, 0), MinWidth = 0, MinHeight = 0, Height = Foot };
            AutomationProperties.SetName(b, called);
            AutomationProperties.SetAutomationId(b, $"{id}_{part}");
            ToolTipService.SetToolTip(b, called);
            b.Click += (_, _) => { if (_sheet?.Go(by) is { } to) { commit(to); } };
            return b;
        }
        (_back, _on) = (Arrow("\u2039", "Previous Page", "previous", -1), Arrow("\u203a", "Next Page", "next", 1));
        AutomationProperties.SetAutomationId(_image, $"{id}_picture");
        AutomationProperties.SetAutomationId(_words, $"{id}_count");
        RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        RowDefinitions.Add(new RowDefinition { Height = new GridLength(Foot + Gap) });
        var foot = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Bottom, Children = { _back, _words, _on },
        };
        SetRow(foot, 1);
        Children.Add(_paper);
        Children.Add(foot);
    }

    /// <summary>Show what the plan tells now. Answers a row for the log when the picture is another one, or is missing.</summary>
    internal async void Show(PageWire.Sheet? sheet, string? uri, Action<string> report)
    {
        _sheet = sheet;
        _paper.Visibility = sheet is null ? Visibility.Collapsed : Visibility.Visible;
        (_back.IsEnabled, _on.IsEnabled) = (sheet?.Go(-1) is not null, sheet?.Go(1) is not null);
        _words.Text = sheet?.Words ?? "";
        if (sheet is null) { report("PAGE PICTURE NONE -- the plan tells of no sheet"); return; }
        // The line stands round the paper, which keeps its own size.
        (_paper.Width, _paper.Height) = (sheet.W + 2, sheet.H + 2);
        AutomationProperties.SetName(_image, $"{_name}, {sheet.Words}");
        if (uri == _drawn) { return; }
        _drawn = uri;
        if (PanelWire.PictureBytes(uri) is not { } bytes)
        {
            _image.Source = null;
            report($"PAGE PICTURE NONE sheet={sheet.Shown} -- the paper stays white");
            return;
        }
        try
        {
            var source = await Decoded(bytes);
            // Another sheet may have been asked for meanwhile: the last one is shown.
            if (_drawn != uri) { return; }
            _image.Source = source;
            report($"PAGE PICTURE drawn sheet={sheet.Shown} of={sheet.Count} {source.PixelWidth}x{source.PixelHeight}");
        }
        catch (Exception ex) { _image.Source = null; report($"PAGE PICTURE FAILED {ex.GetType().Name}: {ex.Message}"); }
    }

    /// <summary>A picture of the engine's, decoded.</summary>
    internal static async Task<BitmapImage> Decoded(byte[] picture)
    {
        using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
        using (var writer = new Windows.Storage.Streams.DataWriter(stream))
        {
            writer.WriteBytes(picture);
            await writer.StoreAsync();
            writer.DetachStream();
        }
        stream.Seek(0);
        var source = new BitmapImage();
        await source.SetSourceAsync(stream);
        return source;
    }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}
