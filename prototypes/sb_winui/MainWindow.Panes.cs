using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Point = Windows.Foundation.Point;

namespace SbWinUi;

/// <summary>A strip that a hand drags, with the cursor that says so and a name for a driver.</summary>
internal sealed partial class PaneHandle : Grid
{
    /// <summary>Hittable and unseen; <paramref name="across"/> when it is dragged left and right.</summary>
    internal PaneHandle(bool across, string id)
    {
        ProtectedCursor = InputSystemCursor.Create(across ? InputSystemCursorShape.SizeWestEast : InputSystemCursorShape.SizeNorthSouth);
        Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(this, id);
    }

    /// <summary>Without a peer of its own a Grid cannot be found by its id.</summary>
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new GroupRowPeer(this);
}

/// <summary>
/// The panes of the window (WORKSPACE.md, "The window on the screen" and
/// "Dragging"): the toolbar, the canvas and the dock lie in the room under the
/// menu bar where the engine puts them (`jas_panes`), each with a title bar by
/// which a hand drags it. The shell sends what the hand does and draws the
/// answer. A run that the harness drives keeps its three columns, unless
/// `SB_PANES=1`: its pictures and its clicks are measured against them.
/// </summary>
public sealed partial class MainWindow
{
    /// <summary>The panes move; else the window is three columns.</summary>
    private bool _freePanes;

    /// <summary>The panes as last answered.</summary>
    private PanesWire.Room? _room;

    /// <summary>The width of the toolbar's content: the pane's 72 without its border.</summary>
    private const long FreeToolbarW = ToolbarAvailW - 2;

    private Border? _toolbarFrame, _canvasFrame, _dockFrame;
    private Button? _dockChevron, _restore;
    private PaneHandle? _canvasLeft, _canvasRight, _dockLeft;
    private readonly List<PaneHandle> _dividers = new();
    private readonly List<Border> _marks = new();
    private long _freeDockAvail;

    /// <summary>Each panel's label, and the letters that a collapsed dock shows, made for this layout.</summary>
    private Dictionary<string, string> _panelLabels = new();
    private ScrollViewer? _letters;
    private LayoutWire.Anchored? _lettersOf;

    /// <summary>Once, before the first layout: every part lies in one room, and the panes get their frames.</summary>
    private void InstallPanes()
    {
        foreach (var part in Root.Children.OfType<FrameworkElement>().Where(c => Grid.GetRow(c) == 1))
        {
            Grid.SetColumn(part, 0);
            Grid.SetColumnSpan(part, 3);
        }
        ToolbarHost.BorderThickness = PaneHost.BorderThickness = new Thickness(0);
        _toolbar = new PaneView(this, ToolbarHost, ToolbarScroll, FreeToolbarW, ToolbarPanelId, topAligned: true, pad: 0, ownName: "Toolbar");

        _toolbarFrame = PaneFrame("toolbar", PaneButton("×", "toolbar_pane_close", "Hide the toolbar", LayoutWire.HidePane("toolbar")));
        _canvasFrame = PaneFrame("canvas");
        _dockChevron = PaneButton("»", "dock_pane_collapse", "Collapse/Expand", LayoutWire.ToggleDock);
        _dockFrame = PaneFrame("dock", _dockChevron, PaneButton("×", "dock_pane_close", "Hide the panels", LayoutWire.HidePane("dock")));
        ((UIElement)_canvasFrame.Child).DoubleTapped += (_, e) => { e.Handled = true; PaneOp(LayoutWire.ToggleMaximized); };

        _canvasLeft = PaneStrip("canvas", "left");
        _canvasRight = PaneStrip("canvas", "right");
        _dockLeft = PaneStrip("dock", "left");
        _restore = new Button
        {
            Content = "⬜ Restore", FontSize = 10, Padding = new Thickness(8, 2, 8, 2), MinWidth = 0, MinHeight = 0,
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Visibility = Visibility.Collapsed,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(_restore, "canvas_restore");
        ToolTipService.SetToolTip(_restore, "Restore canvas");
        _restore.Click += (_, _) => PaneOp(LayoutWire.ToggleMaximized);
        IntoRoom(_restore, 70);

        Raises(ToolbarHost, "toolbar");
        Raises(PaneHost, "dock");
        foreach (var part in new UIElement[] { Canvas, HitShield, CanvasStripHost, NoDocumentCover }) { Raises(part, "canvas"); }

        foreach (var (part, z) in new (UIElement, int)[] { (EdgeDockLayer, 80), (FloatLayer, 90), (ProposalBar, 100), (Menu, 120), (DialogLayer, 200) })
        {
            Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(part, z);
        }
        // Until the engine has answered: where the panes of a new window leave the drawing.
        _canvasCut = (ToolbarAvailW + 1, PanesWire.TitleHeight + 1, 241, 1);
        ApplySurfaceMargins();
        FloatLayer.SizeChanged += OnRoomSized;
        _canvas.PanesLaid = OnPanesLaid;
    }

    private void IntoRoom(FrameworkElement part, int z)
    {
        Grid.SetRow(part, 1);
        Grid.SetColumnSpan(part, 3);
        Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(part, z);
        Root.Children.Add(part);
    }

    private Border PaneFrame(string pane, params Button[] buttons)
    {
        var right = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
        foreach (var b in buttons) { right.Children.Add(b); }
        var title = new FloatTitleBar { Height = PanesWire.TitleHeight, VerticalAlignment = VerticalAlignment.Top, Background = _paints.Bar, Children = { right } };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(title, pane + "_pane_title");
        Grab(title, "title", pane);
        var frame = new Border { Background = _paints.Pane, BorderBrush = _paints.Edge, Child = title, Visibility = Visibility.Collapsed };
        IntoRoom(frame, 0);
        return frame;
    }

    /// <summary>A button of a title bar. It acts on the press, and the press is no drag.</summary>
    private Button PaneButton(string face, string id, string tip, string op)
    {
        var button = new Button
        {
            Content = face, FontSize = 12, Padding = new Thickness(4, 0, 4, 0), MinWidth = 0, MinHeight = 0, Height = PanesWire.TitleHeight,
            BorderThickness = new Thickness(0), Background = _paints.Bar, ClickMode = ClickMode.Press, IsTabStop = false,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(button, id);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, tip);
        ToolTipService.SetToolTip(button, tip);
        button.Click += (_, _) => PaneOp(op);
        return button;
    }

    private void PaneOp(string op) => _canvas.LayoutOp(new LayoutOpCmd { Op = op, Group = "pane", Via = "hand" });

    /// <summary>The strip inside a pane's side edge, which drags that edge alone.</summary>
    private PaneHandle PaneStrip(string pane, string edge)
    {
        var strip = new PaneHandle(across: true, $"{pane}_pane_{edge}") { Visibility = Visibility.Collapsed };
        Grab(strip, edge, pane);
        IntoRoom(strip, 0);
        return strip;
    }

    /// <summary>The window has another size. A room without one (a minimised window) is refused, and the panes stay.</summary>
    private void OnRoomSized(object sender, SizeChangedEventArgs e)
    {
        if (SurfacePolicy.Decide((uint)e.NewSize.Width, (uint)e.NewSize.Height, hasSurface: true) == Decision.Accept) { AskPanes(); }
    }

    private void AskPanes() => _canvas.LayPanes(new PanesCmd { W = FloatLayer.ActualWidth, H = FloatLayer.ActualHeight });

    private void Hand(string hand, string? pane, int? at, Point p) => _canvas.LayPanes(new PanesCmd
    {
        W = FloatLayer.ActualWidth, H = FloatLayer.ActualHeight, Hand = hand, Pane = pane, At = at, X = p.X, Y = p.Y,
    });

    private UIElement? _grabbed;

    /// <summary>A press on <paramref name="part"/> takes hold, the moves go to the engine, and the release, or the loss of the pointer, lets go.</summary>
    private void Grab(UIElement part, string hand, string? pane, Func<int?>? at = null)
    {
        void LetGo(Point p)
        {
            if (!ReferenceEquals(_grabbed, part)) { return; }
            _grabbed = null;
            Hand("release", null, null, p);
        }
        part.PointerPressed += (_, e) =>
        {
            if (!e.GetCurrentPoint(part).Properties.IsLeftButtonPressed || !part.CapturePointer(e.Pointer)) { return; }
            e.Handled = true;
            _grabbed = part;
            Hand(hand, pane, at?.Invoke(), e.GetCurrentPoint(FloatLayer).Position);
        };
        part.PointerMoved += (_, e) =>
        {
            if (!ReferenceEquals(_grabbed, part)) { return; }
            e.Handled = true;
            Hand("move", null, null, e.GetCurrentPoint(FloatLayer).Position);
        };
        part.PointerReleased += (_, e) =>
        {
            LetGo(e.GetCurrentPoint(FloatLayer).Position);
            part.ReleasePointerCapture(e.Pointer);
        };
        part.PointerCaptureLost += (_, e) => LetGo(e.GetCurrentPoint(FloatLayer).Position);
    }

    /// <summary>A press anywhere in a pane brings it to the front, if another lies before it.</summary>
    private void Raises(UIElement part, string pane) => part.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) =>
    {
        if (_room is { } room && room.IsBehind(pane)) { Hand("pane", pane, null, e.GetCurrentPoint(FloatLayer).Position); }
    }), handledEventsToo: true);

    /// <summary>The engine's answer: every pane, handle and line goes to its place.</summary>
    private void OnPanesLaid(double w, double h, string answer)
    {
        if (PanesWire.Read(answer) is not { } room)
        {
            Report($"RUSTFAIL PANES UNREADABLE bytes={answer.Length}");
            return;
        }
        _room = room;
        LayFrame(_toolbarFrame!, room.Toolbar, bare: false);
        LayPart(ToolbarHost, PanesWire.Inside(room.Toolbar.At, false), room.Toolbar.Z * 10 + 1, room.Toolbar.Shown);

        var bare = room.Maximized;
        var z = room.Canvas.Z * 10;
        var inner = PanesWire.Inside(room.Canvas.At, bare);
        LayFrame(_canvasFrame!, room.Canvas, bare);
        ApplyCanvasCut((inner.X, inner.Y, w - inner.X - inner.W, h - inner.Y - inner.H));
        foreach (var part in new UIElement?[] { _canvasCursorHost, _hitShieldCursorHost, CanvasFocus }) { if (part is not null) { Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(part, z + 1); } }
        foreach (var part in new UIElement[] { CanvasStripHost, NoDocumentCover }) { Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(part, z + 2); }

        LayDock(room.Dock);
        LayStrip(_canvasLeft!, room.Canvas, right: false, !bare);
        LayStrip(_canvasRight!, room.Canvas, right: true, !bare);
        LayStrip(_dockLeft!, room.Dock, right: false, room.Dock.Shown && !room.Dock.Collapsed);
        LayDividers(room.Dividers);
        LayMarks(room.Marks.Select(m => (m, 1.0)));

        _restore!.Visibility = bare ? Visibility.Visible : Visibility.Collapsed;
        // Beside the dock where that floats over the corner: its own buttons are there.
        _restore.Margin = new Thickness(0, 4, 4 + (room.Dock.Shown && room.Dock.At.Y < 30 && room.Dock.At.X + room.Dock.At.W > w - 80 ? w - room.Dock.At.X : 0), 0);

        if (_edgeDocks.Count > 0 && LayoutWire.EdgeRects(answer) is { } rects && LayoutWire.EdgeRectsMissing(_edgeDocks, rects) is null)
        {
            _edgeRects = rects;
            PlaceEdgeDocks(rects);
            foreach (var (key, width) in LayoutWire.EdgePaneWidths(_edgeDocks, rects, PanePad, 1)) { _canvas.PaneWidth(new PaneWidthCmd { Key = key, AvailW = width }); }
        }
    }

    private void LayDock(PanesWire.Pane dock)
    {
        LayFrame(_dockFrame!, dock, bare: false);
        var inner = PanesWire.Inside(dock.At, false);
        LayPart(PaneHost, inner, dock.Z * 10 + 1, dock.Shown);
        _dockChevron!.Content = dock.Collapsed ? "«" : "»";
        if (dock.Collapsed)
        {
            ShowLetters();
            return;
        }
        if (!ReferenceEquals(PaneHost.Child, _dockScroll)) { PaneHost.Child = _dockScroll; }
        var avail = (long)Math.Round(DockWire.PaneAvailFor(inner.W, 0));
        if (avail == _freeDockAvail) { return; }
        _freeDockAvail = avail;
        _canvas.DockWidth(new DockWidthCmd { AvailW = avail });
    }

    private static void LayFrame(Border frame, PanesWire.Pane pane, bool bare)
    {
        frame.BorderThickness = new Thickness(bare ? 0 : 1);
        frame.Child.Visibility = bare ? Visibility.Collapsed : Visibility.Visible;
        LayPart(frame, pane.At, pane.Z * 10, pane.Shown);
    }

    private static void LayPart(FrameworkElement part, PanesWire.Box at, int z, bool shown)
    {
        part.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        (part.HorizontalAlignment, part.VerticalAlignment) = (HorizontalAlignment.Left, VerticalAlignment.Top);
        part.Margin = new Thickness(at.X, at.Y, 0, 0);
        (part.Width, part.Height) = (at.W, at.H);
        Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(part, z);
    }

    private static void LayStrip(PaneHandle strip, PanesWire.Pane pane, bool right, bool shown) =>
        LayPart(strip, PanesWire.Side(pane.At, right), pane.Z * 10 + 5, shown);

    /// <summary>One handle for each divider. A handle stays while a hand holds it, whatever is joined meanwhile.</summary>
    private void LayDividers(IReadOnlyList<PanesWire.Divider> dividers)
    {
        foreach (var old in _dividers) { old.Tag = null; }
        foreach (var d in dividers)
        {
            var id = $"pane_divider_{(d.Across ? "across" : "down")}_{d.Snap}";
            var handle = _dividers.FirstOrDefault(h => Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(h) == id);
            if (handle is null)
            {
                var snap = d.Snap;
                handle = new PaneHandle(d.Across, id);
                Grab(handle, "divider", null, () => snap);
                IntoRoom(handle, 60);
                _dividers.Add(handle);
            }
            handle.Tag = d;
            LayPart(handle, d.At, 60, shown: true);
        }
        foreach (var gone in _dividers.Where(h => h.Tag is null && !ReferenceEquals(h, _grabbed))) { gone.Visibility = Visibility.Collapsed; }
    }

    /// <summary>The accent's lines and bars over everything but the menus, and the shade (an opacity below 1) over what is dragged.</summary>
    private void LayMarks(IEnumerable<(PanesWire.Box At, double Opacity)> marks)
    {
        var n = 0;
        foreach (var (at, opacity) in marks)
        {
            if (n == _marks.Count)
            {
                var mark = new Border { IsHitTestVisible = false };
                IntoRoom(mark, 95);
                _marks.Add(mark);
            }
            var m = _marks[n++];
            m.Background = opacity < 1 ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Black) : _paints.Accent;
            m.Opacity = opacity;
            LayPart(m, at, 95, shown: true);
        }
        for (; n < _marks.Count; n++) { _marks[n].Visibility = Visibility.Collapsed; }
    }

    /// <summary>A collapsed dock: a square for each panel, its label's first letter in it. A click opens the dock and that panel.</summary>
    private void ShowLetters()
    {
        if (_dockLast is not { } dock) { return; }
        if (_letters is null || !ReferenceEquals(_lettersOf, dock))
        {
            var column = new StackPanel { Spacing = 2, Margin = new Thickness(3, 4, 3, 0) };
            for (var g = 0; g < dock.Groups.Count; g++)
            {
                var (group, panels) = (g, dock.Groups[g].Panels);
                for (var i = 0; i < panels.Count; i++)
                {
                    var (at, panel) = (i, panels[i]);
                    var label = _panelLabels.TryGetValue(panel, out var l) ? l : panel;
                    var letter = new Button { Content = label[..1], Width = 28, Height = 28, MinWidth = 0, MinHeight = 0, Padding = new Thickness(0), FontSize = 12 };
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(letter, label);
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(letter, "dock_letter_" + panel);
                    ToolTipService.SetToolTip(letter, label);
                    letter.Click += (_, _) =>
                    {
                        PaneOp(LayoutWire.ToggleDock);
                        ChooseTab(SbWinUi.Canvas.DockPaneKey(group), panel, at);
                    };
                    column.Children.Add(letter);
                }
            }
            _letters = new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Hidden, Content = column };
            _lettersOf = dock;
        }
        if (!ReferenceEquals(PaneHost.Child, _letters)) { PaneHost.Child = _letters; }
    }

    /// <summary>A tab is chosen: its panel is drawn, and the engine keeps it as the group's active one.</summary>
    private void ChooseTab(string key, string panel, int index)
    {
        _canvas.OpenPane(key, panel, PaneAvailW);
        if (LayoutWire.GroupAddress(key, _dockId) is { } at)
        {
            _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.SetActive(at.DockId, at.GroupIdx, index), Group = "tab", Via = "hand" });
        }
    }

    /// <summary>What tells the × of a tab from its label, for the drag that the tab itself begins.</summary>
    private const string CrossTag = "cross";

    /// <summary>The × of a tab. It closes the panel on the release, as a button does, and its press is neither a click on the tab nor a drag.</summary>
    private TextBlock TabCross(string key, int index, string label)
    {
        var cross = new TextBlock { Text = "×", Tag = CrossTag, Margin = new Thickness(5, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(cross, "Close " + label);
        var pressed = false;
        cross.PointerPressed += (_, e) =>
        {
            pressed = e.GetCurrentPoint(cross).Properties.IsLeftButtonPressed;
            e.Handled = cross.CapturePointer(e.Pointer);
        };
        cross.PointerReleased += (_, e) =>
        {
            e.Handled = true;
            cross.ReleasePointerCapture(e.Pointer);
            if (!pressed) { return; }
            pressed = false;
            var p = e.GetCurrentPoint(cross).Position;
            if (p.X < 0 || p.Y < 0 || p.X > cross.ActualWidth || p.Y > cross.ActualHeight) { return; }
            if (LayoutWire.GroupAddress(key, _dockId) is { } at) { PaneOp(LayoutWire.ClosePanel(at.DockId, at.GroupIdx, index)); }
        };
        return cross;
    }

    // -- a tab or a group dragged ("Tabs and groups") ------------------------

    /// <summary>The press that a drag began with, and the element that claimed it.</summary>
    private Point? _tearFrom;
    private UIElement? _tearSource;

    /// <summary>
    /// A tab is dragged to move its panel, the row's empty part or its grip to
    /// move the group (<paramref name="panel"/> null): onto another row of tabs,
    /// between two groups, or out of the docks. The handlers see handled events
    /// too, because a Button handles its own press.
    /// </summary>
    private void WireTearOut(UIElement source, string key, int? panel)
    {
        // A Button captures its own press, so a tab's release returns to it. The
        // strip claims only a press on its OWN empty part (a tab's press bubbles
        // to it too) and captures the pointer, so its release returns to it.
        var isButton = source is Microsoft.UI.Xaml.Controls.Primitives.ButtonBase;
        double Travel(Point at) => _tearFrom is { } from ? Math.Sqrt(Math.Pow(at.X - from.X, 2) + Math.Pow(at.Y - from.Y, 2)) : 0;
        source.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) =>
        {
            if (!isButton && !ReferenceEquals(e.OriginalSource, source)) { return; }
            if (e.OriginalSource is TextBlock { Tag: CrossTag }) { return; }
            if (!e.GetCurrentPoint(source).Properties.IsLeftButtonPressed) { return; }
            _tearFrom = e.GetCurrentPoint(FloatLayer).Position;
            _tearSource = source;
            if (!isButton) { source.CapturePointer(e.Pointer); }
        }), handledEventsToo: true);
        source.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) =>
        {
            if (!ReferenceEquals(_tearSource, source)) { return; }
            // The button went up where nobody here heard it (another window came).
            if (!e.GetCurrentPoint(source).Properties.IsLeftButtonPressed)
            {
                (_tearFrom, _tearSource) = (null, null);
                LayMarks([]);
                return;
            }
            var at = e.GetCurrentPoint(FloatLayer).Position;
            if (Travel(at) >= LayoutWire.TearOutThreshold) { ShowDrop(at, key, panel); } else { LayMarks([]); }
        }), handledEventsToo: true);
        source.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) =>
        {
            if (!ReferenceEquals(_tearSource, source) || _tearFrom is null) { return; }
            var at = e.GetCurrentPoint(FloatLayer).Position;
            var far = Travel(at) >= LayoutWire.TearOutThreshold;
            _tearFrom = null;
            _tearSource = null;
            LayMarks([]);
            if (!isButton) { source.ReleasePointerCapture(e.Pointer); }
            if (far) { LetGoOfTab(at, key, panel); }
        }), handledEventsToo: true);
        source.PointerCaptureLost += (_, _) => LayMarks([]);
    }

    /// <summary>Where the thing dragged would go, as a bar or as the line at an edge; a dragged group is darkened.
    /// Three columns show none: their places are not those of the one room that the marks lie in.</summary>
    private void ShowDrop(Point at, string key, int? panel)
    {
        if (!_freePanes) { return; }
        var groups = GroupsOnScreen();
        var marks = new List<(PanesWire.Box, double)>();
        if (PanesWire.Find(at.X, at.Y, groups) is { } place)
        {
            if (place.Tab is not null || EdgeAt(at) is null) { marks.Add((place.Bar, 1)); }
        }
        else if (EdgeAt(at) is { } edge)
        {
            marks.Add((PanesWire.EdgeLine(edge, FloatLayer.ActualWidth, FloatLayer.ActualHeight), 1));
        }
        if (panel is null && groups.FirstOrDefault(g => g.Key == key) is { } own) { marks.Add((own.At, 0.45)); }
        LayMarks(marks);
    }

    private string? EdgeAt(Point at) => PanesWire.Near(at.X, at.Y, FloatLayer.ActualWidth, FloatLayer.ActualHeight);

    private void LetGoOfTab(Point at, string key, int? panel)
    {
        if (LayoutWire.GroupAddress(key, _dockId) is not { } from) { return; }
        string op;
        if (PanesWire.Find(at.X, at.Y, GroupsOnScreen()) is { } place)
        {
            // Over a group's body and at the window's edge: neither.
            if (_freePanes && place.Tab is null && EdgeAt(at) is not null) { return; }
            op = LayoutWire.DropOnDock(from, panel, (place.DockId, place.Group), place.Tab);
        }
        else if (_freePanes)
        {
            op = LayoutWire.LetGo(from, panel, at.X, at.Y, FloatLayer.ActualWidth, FloatLayer.ActualHeight);
        }
        else
        {
            // Three columns: only the canvas takes it, and no edge of the canvas is an edge of the window.
            if (!LayoutWire.TearsOut(LayoutWire.TearOutThreshold, 0, at.X, at.Y, FloatLayer.ActualWidth, FloatLayer.ActualHeight)) { return; }
            op = panel is { } p ? LayoutWire.DetachPanel(from.DockId, from.GroupIdx, p, at.X, at.Y) : LayoutWire.DetachGroup(from.DockId, from.GroupIdx, at.X, at.Y);
        }
        Report(string.Create(System.Globalization.CultureInfo.InvariantCulture, $"DOCK TEAR-OUT group={key} x={at.X} y={at.Y} via=hand"));
        _canvas.LayoutOp(new LayoutOpCmd { Op = op, Group = key, Via = "hand" });
    }

    /// <summary>The groups that can be seen, the foremost first, in the coordinates of the pointer.</summary>
    private List<PanesWire.GroupBox> GroupsOnScreen()
    {
        PanesWire.Box Of(FrameworkElement e)
        {
            var r = e.TransformToVisual(FloatLayer).TransformBounds(new Windows.Foundation.Rect(0, 0, e.ActualWidth, e.ActualHeight));
            return new(r.X, r.Y, r.Width, r.Height);
        }
        // What of it its scroller shows.
        PanesWire.Box Seen(FrameworkElement e)
        {
            var box = Of(e);
            for (var up = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(e); up is not null; up = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(up))
            {
                if (up is ScrollViewer s) { return PanesWire.Cut(box, Of(s)); }
            }
            return box;
        }
        int Front(string key) => key.StartsWith("float", StringComparison.Ordinal) && LayoutWire.GroupAddress(key, _dockId) is { } at && _floatFrames.TryGetValue(at.DockId, out var f)
            ? 1000 + Microsoft.UI.Xaml.Controls.Canvas.GetZIndex(f) : key.StartsWith("edge", StringComparison.Ordinal) ? 1 : 0;
        var seen = new List<PanesWire.GroupBox>();
        foreach (var (key, g) in _dockGroups.OrderByDescending(d => Front(d.Key)))
        {
            if (!g.Frame.IsLoaded || g.Frame.ActualHeight <= 0 || LayoutWire.GroupAddress(key, _dockId) is not { } at) { continue; }
            if (key.StartsWith("dock", StringComparison.Ordinal) && PaneHost.Visibility == Visibility.Collapsed) { continue; }
            var row = Of(g.Header);
            seen.Add(new(key, at.DockId, at.GroupIdx, Seen(g.Frame), Of(g.Frame), row.Y + row.H, g.Tabs.Select(t => Of(t.Tab)).ToList()));
        }
        return seen;
    }
}
