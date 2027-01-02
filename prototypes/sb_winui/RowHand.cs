using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace SbWinUi;

/// <summary>
/// A hand that drags rows of the panel in a pane (<see cref="RowWire"/>). A press
/// arms it, and the drag begins when the pointer leaves the pressed row, so a
/// click and a double click stay what they were. It is the mouse's and the pen's:
/// a finger that moves over the rows scrolls them.
/// </summary>
internal sealed class RowHand
{
    private readonly ScrollViewer _pane;
    private readonly Action<string, (string Path, double At)?> _send;
    /// <summary>Which drag this is: an answer to an earlier one is not told to it.</summary>
    private int _drag;
    private readonly DispatcherTimer _opens = new();
    private List<PanelWire.HitBox> _rows = new();
    private string? _pressed;
    private (string Path, double At)? _over;
    private string? _opening;
    private RowWire.Answer? _told;
    /// <summary>The line or the outline. Every drawn panel has its own: WinUI refuses one that has been on the panel before (it ended the app, 2027-01-02).</summary>
    private Border? _mark;
    private PanelHost? _markOn;
    private Brush? _paint;

    private PanelHost? _host => Ground.Host;

    /// <summary>What the pane scrolls: it stays while the panel on it is drawn anew, so it can hold the pointer.</summary>
    internal RowGround Ground { get; } = new();

    /// <summary>Whether a drag is under way.</summary>
    internal bool Moving { get; private set; }

    internal RowHand(ScrollViewer pane, Action<string, (string Path, double At)?, Action<string>> send)
    {
        _pane = pane;
        _send = (hand, over) =>
        {
            var drag = _drag;
            send(hand, over, json => { if (drag == _drag) { Told(json); } });
        };
        pane.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) => Press(e)), true);
        pane.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) => Move(e)), true);
        pane.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) => Release(e)), true);
        Ground.PointerCaptureLost += (_, _) => Cancel();
        _opens.Tick += (_, _) =>
        {
            _opens.Stop();
            if (!Moving) { return; }
            _send("open", null);
            _send("over", _over);
        };
    }

    /// <summary>The pane was drawn: these are its rows now, and the mark goes on top of them.</summary>
    internal void Drawn(List<PanelWire.HitBox> rows, Brush paint)
    {
        (_rows, _paint) = (rows, paint);
        if (_mark is not null && (!ReferenceEquals(_markOn, _host) || _mark.Parent is null)) { _mark = null; }
        Show();
    }

    /// <summary>The engine's answer to what the hand did last.</summary>
    private void Told(string json)
    {
        if (!Moving) { return; }
        _told = RowWire.Read(json);
        if (_told is not { Held: true }) { End(); return; }
        // A row that opens under a waiting hand is waited for once, from the moment it is reached.
        if (_told.Opens != _opening)
        {
            _opens.Stop();
            _opening = _told.Opens;
            if (_opening is not null) { _opens.Interval = TimeSpan.FromMilliseconds(_told.AfterMs); _opens.Start(); }
        }
        Show();
    }

    /// <summary>Escape, or the pointer was taken away. True when there was a drag.</summary>
    internal bool Cancel()
    {
        var was = Moving;
        if (was) { _send("cancel", null); }
        End();
        return was;
    }

    private (string Path, double At)? RowAt(PointerRoutedEventArgs e)
    {
        if (_host is null) { return null; }
        // The hand holds the pointer outside the pane too, where the rows that are scrolled away lie.
        for (DependencyObject? at = _pane; at is not null; at = VisualTreeHelper.GetParent(at))
        {
            if (at is not ScrollViewer view) { continue; }
            var v = e.GetCurrentPoint(view).Position;
            if (v.X < 0 || v.Y < 0 || v.X >= view.ActualWidth || v.Y >= view.ActualHeight) { return null; }
        }
        var p = e.GetCurrentPoint(_host).Position;
        return RowWire.RowAt(_rows, p.X, p.Y);
    }

    private void Press(PointerRoutedEventArgs e)
    {
        if (Moving) { return; }
        _pressed = null;
        if (e.Pointer.PointerDeviceType == PointerDeviceType.Touch || !e.GetCurrentPoint(_pane).Properties.IsLeftButtonPressed) { return; }
        // A button and a field of the row keep their own press, and so does the scroll bar.
        for (var at = e.OriginalSource as DependencyObject; at is not null && at != _pane; at = VisualTreeHelper.GetParent(at))
        {
            if (at is ButtonBase or TextBox or ScrollBar) { return; }
        }
        _pressed = RowAt(e)?.Path;
    }

    private void Move(PointerRoutedEventArgs e)
    {
        if (_pressed is null) { return; }
        if (!e.GetCurrentPoint(_pane).Properties.IsLeftButtonPressed) { Cancel(); return; }
        var over = RowAt(e);
        if (!Moving)
        {
            if (over is null || over.Value.Path == _pressed) { return; }
            Moving = true;
            _drag++;
            Ground.CapturePointer(e.Pointer);
            _send("start", (_pressed, 0));
        }
        _over = over;
        _send("over", over);
    }

    private void Release(PointerRoutedEventArgs e)
    {
        if (!Moving) { _pressed = null; return; }
        _send("drop", RowAt(e));
        End();
    }

    private void End()
    {
        _opens.Stop();
        (_pressed, _over, _opening, _told, Moving) = (null, null, null, null, false);
        Show();
        Ground.ReleasePointerCaptures();
    }

    private void Show()
    {
        var box = Moving ? RowWire.Mark(_told, _rows) : null;
        Ground.Refused = Moving && _told is { Refused: true };
        if (_mark is not null) { _mark.Visibility = box is null ? Visibility.Collapsed : Visibility.Visible; }
        if (_host is not { } host || box is not { } b) { return; }
        if (_mark is null)
        {
            // An outline's own line is as thick as the line between two rows.
            _mark = new Border { IsHitTestVisible = false, BorderThickness = new Thickness(2), BorderBrush = _paint };
            host.Children.Add(_mark);
            _markOn = host;
        }
        (_mark.Width, _mark.Height) = (b.W, b.H);
        Microsoft.UI.Xaml.Controls.Canvas.SetLeft(_mark, b.X);
        Microsoft.UI.Xaml.Controls.Canvas.SetTop(_mark, b.Y);
    }
}

/// <summary>
/// What a pane scrolls, with the drawn panel on it. While rows are dragged it
/// holds the pointer, and only what holds the pointer says how it looks (seen on
/// Windows 2027-01-02: a `ScrollViewer` with the pointer shows an arrow, whatever
/// the panel in it wants).
/// </summary>
internal sealed partial class RowGround : Grid
{
    internal PanelHost? Host
    {
        get => _host;
        set
        {
            // Drawn anew around a field that is being written in, it stays where it is.
            if (ReferenceEquals(_host, value)) { return; }
            Children.Clear();
            if ((_host = value) is not null) { Children.Add(_host); }
        }
    }
    private PanelHost? _host;

    /// <summary>The pointer says that the dragged rows may not go where it is (layers.yaml, "Drag-and-Drop").</summary>
    internal bool Refused
    {
        set
        {
            if (value != _refused) { ProtectedCursor = (_refused = value) ? _no ??= InputSystemCursor.Create(InputSystemCursorShape.UniversalNo) : null; }
        }
    }
    private bool _refused;
    private static InputCursor? _no;
}
