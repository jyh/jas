using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
// ⛔ NO `using Windows.System;` HERE. It would make `DispatcherQueue` ambiguous
// between `Microsoft.UI.Dispatching.DispatcherQueue` (the field `_ui`) and
// `Windows.System.DispatcherQueue`. `VirtualKey`/`VirtualKeyModifiers` are
// therefore fully qualified below, which is what line ~560 already did.
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.HiDpi;

namespace SbWinUi;

/// <summary>
/// The window. It OWNS NOTHING THE CORE TOUCHES.
///
/// ⛔ THE DIVISION OF LABOUR IS THE POINT, AND IT IS BL2's (`ffi.rs:16-17`): the
/// engine is `Rc`-based and not `Send`, so every call for it must happen on the
/// thread that created it. This class therefore decides, enqueues and reports.
/// It never calls the core -- not for a paint, not for a pointer, and not for
/// the harness's own `jas_document_json` dumps, which are queue commands like
/// everything else. The one file in this prototype that calls `JasCore` for the
/// retained engine is <c>Canvas.cs</c>, on one thread, and that thread's id is
/// printed on every receipt row so a reader can check it.
/// </summary>
public sealed partial class MainWindow : Window
{
    /// <summary>
    /// The title the verifier asserts on. Deliberately long and specific: the
    /// oracle must assert a value ONLY THIS APP CAN PRODUCE, the same law
    /// <c>scripts/check_native_backend_lane.py</c> is built on. A title like
    /// "MainWindow" would match half the windows ever opened on this desktop and
    /// would pass over a run in which nothing of ours appeared.
    /// </summary>
    public const string VerifyTitle = "JAS S-B MATERIALIZER CHECKPOINT 3";

    /// <summary>
    /// How long the squeeze waits for the window manager's `SizeChanged` before
    /// writing `delivered NONE`. Bounded, because the row must be written
    /// whether the event comes or not; generous, because a slow answer and no
    /// answer are different findings and the deadline must not turn the first
    /// into the second.
    /// </summary>
    private const int SqueezeDeadlineMs = 2000;

    /// <summary>
    /// ONE LOCK FOR THE RECEIPT FILE, and it is a correctness fix rather than a
    /// precaution (FREEZE §1.3 / A9). <see cref="Report"/> is now called from the
    /// RENDER thread (every scene, resize and pointer row) and from the UI thread
    /// (the refusals), and two threads appending one file inside a bare `catch`
    /// LOSE ROWS -- silently, because the catch was written to stop diagnostics
    /// becoming the failure. The receipt IS the oracle for O1, O2, O3, O5 and O6,
    /// so a lost row is a lost measurement wearing a green tick.
    /// </summary>
    private static readonly object LogLock = new();

    /// <summary>
    /// THE RUN'S VERDICT, FOLDED OVER EVERY ROW — the value the session-1 title
    /// oracle actually reads. Guarded by <see cref="LogLock"/> for exactly the
    /// reason the log append is: <see cref="Report"/> runs on the render thread
    /// and on the UI thread, and an unsynchronised read-modify-write here would
    /// lose a verdict the same way an unsynchronised append lost a row.
    ///
    /// ⛔ IT IS NOT A COPY OF THE LAST ROW. See <see cref="TitleVerdict"/> for
    /// why the title's verdict is a property of the RUN: three successful runs
    /// were failed by the last-row rule on kenai 2026-09-04, and the class of
    /// rows that can do it has twenty-odd members, not the three #118 named.
    /// </summary>
    private static TitleVerdict _titleVerdict = TitleVerdict.Empty;

    /// <summary>
    /// The retained canvas. `global::` qualified because `x:Name="Canvas"` also
    /// puts a `SwapChainPanel` field called `Canvas` on this class: the two names
    /// are legal together (one is a type, one is a member) and the qualification
    /// is here so nobody has to work that out from the compiler's answer.
    /// </summary>
    private readonly global::SbWinUi.Canvas _canvas;

    /// <summary>Captured on the XAML thread in the constructor, BEFORE anything else
    /// exists that might want to post to it. Reading `Window.DispatcherQueue` from
    /// the render thread would be a XAML-object touch off the XAML thread.</summary>
    private readonly DispatcherQueue _ui;

    private bool _started;
    private bool _afterSceneDriven;

    /// <summary>`hit=PANEL` or `hit=SIBLING`, printed on every pointer row.</summary>
    private string _hit = "PANEL";

    /// <summary>The `AppWindow` size at first layout -- what `SB_RESIZE`'s `original`
    /// sentinel resolves to. Recorded, never assumed.</summary>
    private SizeInt32 _originalSize;

    private List<string> _resizeSteps = new();
    private int _resizeStep;

    // ---- the squeeze, and what it was answered with -----------------------

    /// <summary>
    /// A squeeze has been REQUESTED and the window manager's answer has not been
    /// seen yet. The next `SizeChanged` writes the `SQUEEZE delivered` row
    /// whatever it carries, and a bounded timer writes one if no `SizeChanged`
    /// arrives at all.
    ///
    /// ⛔ WHY THE FLAG EXISTS AT ALL. `SB_SQUEEZE=1` produced NO row of any kind
    /// on the box: O6.1 failed twice while the PROBE arm passed, and from the
    /// log alone it was impossible to tell whether the window manager never
    /// delivered a zero-height `SizeChanged` or delivered one the policy
    /// accepted. Those are opposite findings and they looked identical, so the
    /// shell now writes a row in EVERY outcome and names the height it was
    /// actually given.
    /// </summary>
    private bool _squeezePending;

    /// <summary>The client height the squeeze asked the window down to.</summary>
    private int _squeezeRequestedHeight;

    /// <summary>What the presenter reports for its own minimum after the request
    /// (`PreferredMinimumHeight`), rendered as text because the interesting case
    /// is the one where the window manager IGNORES it.</summary>
    private string _squeezeMinHeight = "unset";

    /// <summary>Held in a field so the one-shot deadline is not collected before
    /// it fires. A timer nobody references is a receipt that may or may not be
    /// written, which is the shape this whole repair exists to end.</summary>
    private DispatcherQueueTimer? _squeezeTimer;

    /// <summary>
    /// True under `SB_SCENE=retained`: every settled surface in the `SB_RESIZE`
    /// walk is HASHED before the next step is asked for. O1's whole subject is
    /// the pixels at each stop, so a walk that stepped without hashing would
    /// arrive back at `original` having proven that a window can be resized.
    /// </summary>
    private bool _hashEveryStep;

    /// <summary>
    /// A step's hash is outstanding, so the NEXT step is owed to
    /// <c>HashTaken</c> and to nothing else.
    ///
    /// ⛔ THE GATE IS NOT DECORATION. `HashTaken` fires for EVERY hash row,
    /// including the two the `retained` scene takes for itself before the walk
    /// begins (`A` and `A-MUT`). Without this flag those would each advance the
    /// walk, and the surface would go away before the mutation's own frame had
    /// been hashed.
    /// </summary>
    private bool _awaitingStepHash;

    // ---- the open gesture, owned by the XAML thread -----------------------
    private bool _gestureOpen;
    // G11 step 3: when the canvas sends the engine its double-click.
    private readonly DoubleClickGate _doubleGate = new();
    private int _pressCount;
    private int _moveCount;
    private int _releaseCount;
    private double _pressX;
    private double _pressY;
    private double _lastX;
    private double _lastY;
    private uint _pointerId;

    /// The last pointer FRAME this shell applied — id, timestamp and position
    /// together. See <see cref="OnPointerMoved"/> for what they are for and for
    /// the measurement that made them necessary.
    private uint? _lastFrameId;
    private ulong _lastTimestamp;
    private double _lastPosX;
    private double _lastPosY;
    // W5-2: the same triple for UNPRESSED moves, kept apart from the gesture's
    // so a hover never seeds or shortens a drag's dedupe.
    private uint? _lastIdleFrameId;
    private ulong _lastIdleTimestamp;
    private double _lastIdlePosX;
    private double _lastIdlePosY;
    /// How many re-delivered frames were suppressed in THIS gesture. Zeroed at
    /// the press and carried onto the `POINTER` row.
    private int _dupFrames;

    /// <summary>
    /// ⭐ EVERY `PointerMoved` THIS GESTURE WAS RAISED, COUNTED BEFORE ANY
    /// DECISION IS TAKEN ABOUT IT — and it exists to close a hole jas named on
    /// O4.4x's own PASS line rather than hiding: that arm asserts `dup-frames=`
    /// is REPORTED and well-formed, not that it is CORRECT. A shell that kept
    /// suppressing but stopped INCREMENTING would read `dup-frames=0` with
    /// `move == k` and pass both arms.
    ///
    /// ⛔ THE OBVIOUS CLOSURE DOES NOT WORK, and it was read before it was
    /// built. Counting `SB_TRACE_POINTER`'s `MOVE-DUP` rows against
    /// `dup-frames=` is THE SAME NUMBER TWICE: `_dupFrames++` and
    /// `TracePointer("MOVE-DUP", …)` are adjacent statements in one block, so a
    /// shell that stopped incrementing would stop tracing in the same breath.
    ///
    /// What closes it is an IDENTITY over three counters incremented at THREE
    /// DIFFERENT SITES:
    ///
    ///     raised == move + dup-frames
    ///
    /// `_movesRaised` here (before the branch), `_moveCount` in the applied
    /// branch, `_dupFrames` in the suppressed branch. Drop or freeze any ONE of
    /// the three and the identity breaks; no single edit can keep it true while
    /// making a count wrong. That is what `MOVE-DUP` could not give.
    /// </summary>
    private int _movesRaised;

    /// Read ONCE, at construction: a gesture must not change instrumentation
    /// halfway through. See <see cref="TracePointer"/>.
    private static readonly bool _tracePointer =
        !string.IsNullOrEmpty(Environment.GetEnvironmentVariable("SB_TRACE_POINTER"));
    private string _device = "Unknown";

    /// <summary>The dock pane (the right-hand panel). See PaneView.cs.</summary>
    private PaneView _dock = null!;

    /// <summary>The toolbar pane (the left-hand column), on under `app` unless SB_TOOLBAR=0. See PaneView.cs.</summary>
    private PaneView _toolbar = null!;

    /// <summary>`layout.yaml`'s toolbar, by its pane id; the core plans it like a panel.</summary>
    private const string ToolbarPanelId = "toolbar_pane";

    /// <summary>§255: the canvas pane's strip (its document tabs). See PaneView.cs.</summary>
    private PaneView _canvasStrip = null!;

    /// <summary>`layout.yaml`'s canvas pane, by its pane id; the core plans it like a panel.</summary>
    private const string CanvasPanelId = "canvas_pane";

    /// <summary>The canvas pane's container the D2D surface stands in for: the strip is what lies above it.</summary>
    private const string CanvasSurfaceId = "drawing_surface";

    /// <summary>
    /// The width the canvas pane is planned at, in canonical units. Tabs are laid
    /// from x = 0 at their own widths, so the strip shows the part of the plan
    /// its column holds, and a wider plan only moves the bar's own right edge.
    /// </summary>
    private const long CanvasStripAvailW = 1600;

    private bool _canvasStripWanted;
    private bool _canvasStripRefused;

    /// <summary>
    /// The first canvas plan has been answered (placed or refused), so the
    /// surface is where it will stay and `HITTARGET` may report its offset.
    /// </summary>
    private bool _canvasStripSettled;

    /// <summary>The strip height last applied, or -1 before the first canvas plan.</summary>
    private long _canvasStripTop = -1;

    /// <summary>The toolbar's width in canonical panel units: `toolbar_pane`'s own 72.</summary>
    private const long ToolbarAvailW = 72;

    private bool _toolbarWanted;

    // =======================================================================
    // THE DOCK (2026-10-10): `default_layouts.yaml`'s tab groups, under SB_DOCK.
    // The engine holds the layout (`jas_layout_load`, FP-3); each group is a
    // PaneView with a tab strip, and a tab re-opens that group's pane on the
    // chosen panel. Nothing here names a panel: the ids and the tab labels are
    // the core's (`jas_panel_list` summaries, the id where it sends none).
    // =======================================================================

    private bool _dockWanted;
    private bool _dockCollapseDone;
    private bool _dockFloatDone;
    /// <summary>R1-4b S2: the Left and Bottom anchored docks of the last draw (empty when none).</summary>
    private IReadOnlyList<LayoutWire.EdgeDock> _edgeDocks = Array.Empty<LayoutWire.EdgeDock>();

    /// <summary>R1-4b S2: the engine's rects for the edge docks, as last answered.</summary>
    private LayoutWire.EdgeRectSet? _edgeRects;

    /// <summary>(A) W1b: the agent pipe, when SB_MCP_PIPE=1.</summary>
    private McpPipe? _mcpPipe;

    /// <summary>
    /// (A) W1c: what the engine says is pending, drawn as the accept bar. A
    /// refused read hides the bar (its refusal is the canvas's row).
    /// </summary>
    private void OnMcpPendingChanged(McpWire.PendingRead read)
    {
        var text = McpWire.BarText(read);
        ProposalText.Text = text ?? "";
        ProposalBar.Visibility = text is null ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>(A) W1c: the artist accepts the pending proposal; it lands as ONE undoable `ai` step.</summary>
    private void OnProposalAccept(object sender, RoutedEventArgs e) => _canvas.McpDecide(true, "hand");

    /// <summary>(A) W1c: the artist rejects it; the document returns to before the preview.</summary>
    private void OnProposalReject(object sender, RoutedEventArgs e) => _canvas.McpDecide(false, "hand");

    /// <summary>R1-4b S3 (jas 836 Low 2): the newest ask's number; an answer to an older one is stale.</summary>
    private int _edgeAskSeq;

    /// <summary>R1-4b S3: the Left column's frame, hidden until the engine's rects place it.</summary>
    private FrameworkElement? _edgeLeftFrame;

    /// <summary>R1-4b S3: one frame per Bottom group, left to right, hidden until placed.</summary>
    private readonly List<FrameworkElement> _edgeBottomFrames = new();

    /// <summary>R1-4b S4: the canvas cut now applied, left, top, right and bottom; 0 with no edge dock.</summary>
    private (double L, double T, double R, double B) _canvasCut;

    /// <summary>R1-4b S1: SB_DOCK_SNAP is sent once, on the first draw.</summary>
    private bool _dockSnapDone;
    /// <summary>jas 840 Low 2: the snap was SENT, not merely asked for (a refused snap sends nothing).</summary>
    private bool _dockSnapSent;
    /// <summary>SB_DOCK_FLOAT_TOUR's replay (FP-6, Q6.FL), while it runs.</summary>
    private FloatTour? _floatTour;
    private bool _floatTourAsked;
    private bool _panelMenuSynthDone;
    /// <summary>The group whose SB_PANEL_MENU_SYNTH run waits on its menu read.</summary>
    private (string Group, int Index)? _panelMenuSynth;
    private string _dockName = "";
    private StackPanel? _dockStack;
    /// <summary>The engine's id for the anchored dock the groups belong to (FP-3).</summary>
    private int _dockId;

    private sealed record DockGroup(PaneView View, List<(string Id, Button Tab)> Tabs, UIElement Body, Button Chevron, Button Menu, FrameworkElement Frame, FrameworkElement Header);

    /// <summary>jas row 111: the dock column's scroller, the layout last drawn, and
    /// the group an act just showed, scrolled into view while it settles.</summary>
    private ScrollViewer? _dockScroll;
    private LayoutWire.Anchored? _dockLast;
    private string? _dockShowKey;
    private DateTime _dockShowUntil;
    private double? _dockShowLast;
    private readonly Dictionary<string, DockGroup> _dockGroups = new(StringComparer.Ordinal);

    private PaneView? DockGroupView(string key) => _dockGroups.TryGetValue(key, out var g) ? g.View : null;

    /// <summary>Ask the render thread for a group's panel menu; the rows come back
    /// through <see cref="OnPanelMenuRead"/>.</summary>
    private void RequestPanelMenu(string key, string via)
    {
        if (_canvas is null || !_dockGroups.TryGetValue(key, out var g)) { return; }
        _canvas.PanelMenu(new PanelMenuCmd { Group = key, PanelId = g.View._paneDrawnPanel, Index = -1, Via = via });
    }

    /// <summary>
    /// The core's rows for a group's menu, on the UI thread. A hand read opens
    /// the flyout at the group's button; the synth read runs its item instead.
    /// The flyout is built from the rows alone: a separator, a toggle item where
    /// the core gave a check state, a plain item otherwise, enabled as the core
    /// said, and a click sends the index back. An item carrying `rows` (jas
    /// §915, an `items_from` item) is a submenu of those rows, and a row's click
    /// sends the item's index and the row's.
    /// </summary>
    private void OnPanelMenuRead(string key, string panelId, string via, string json)
    {
        if (!_dockGroups.TryGetValue(key, out var g)) { return; }
        if (via == "synth" && _panelMenuSynth is { } s && s.Group == key)
        {
            _panelMenuSynth = null;
            _canvas?.PanelMenu(new PanelMenuCmd { Group = key, PanelId = panelId, Index = s.Index, Via = "synth" });
            return;
        }
        var flyout = new MenuFlyout();
        foreach (var row in PanelMenuWire.Parse(json))
        {
            if (row.Kind == "separator") { flyout.Items.Add(new MenuFlyoutSeparator()); continue; }
            if (row.Kind != "item") { continue; }
            var (text, _) = MenuWire.Label(row.Label);
            if (row.Rows is { } subRows)
            {
                var sub = new MenuFlyoutSubItem { Text = text, IsEnabled = row.Enabled };
                AddMenuRows(sub.Items, subRows, key, panelId, row.Index, "hand");
                flyout.Items.Add(sub);
                continue;
            }
            MenuFlyoutItem item = row.Checked is bool on
                ? new ToggleMenuFlyoutItem { Text = text, IsChecked = on }
                : new MenuFlyoutItem { Text = text };
            item.IsEnabled = row.Enabled;
            // Row 284: the item names the command it dispatches, for a driver.
            if (PanelMenuWire.ItemAutomationId(row) is { Length: > 0 } itemId)
            {
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(item, itemId);
            }
            var index = row.Index;
            item.Click += (_, _) => _canvas?.PanelMenu(new PanelMenuCmd { Group = key, PanelId = panelId, Index = index, Via = "hand" });
            flyout.Items.Add(item);
        }
        flyout.ShowAt(g.Menu);
    }

    /// <summary>
    /// Every view that can hold a drawn panel control, in lookup order: the
    /// toolbar, the canvas strip, the dock groups, and LAST the single pane
    /// (`_dock`, the pane SB_PANEL runs draw into). Last, so a dock-mode lookup
    /// resolves exactly as it did before the single pane was searched at all
    /// (flask §1001 found three lookups that never searched it).
    /// </summary>
    private List<PaneView> DrawnViews()
    {
        var views = new List<PaneView> { _toolbar, _canvasStrip };
        views.AddRange(_dockGroups.Values.Select(g => g.View));
        views.Add(_dock);
        return views;
    }

    /// <summary>Pick from Screen: the picker takes its picture of the screen once
    /// the menu that was clicked has faded from it.</summary>
    private void PickScreenColor()
    {
        var owner = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var timer = _ui.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(300);
        timer.IsRepeating = false;
        timer.Tick += (_, _) =>
        {
            var shown = ScreenPicker.Show(owner, hex =>
            {
                Report($"SCREEN PICK color={hex ?? "(none)"}");
                if (hex is not null) { _canvas.ChooseColor(hex); }
            });
            Report($"{(shown ? "" : "RUSTFAIL ")}SCREEN PICK shown={(shown ? "true" : "false")}");
        };
        timer.Start();
    }

    /// <summary>Row 257 D4: a row menu READ, on the UI thread, drawn by the
    /// pane that shows its panel; a panel no drawn pane shows is said so.</summary>
    private void OnRowMenuRead(string panelId, string path, string json)
    {
        var views = DrawnViews();
        // The view that right-tapped this row is the one waiting for its menu
        // (flask §1001: in single-pane mode that is `_dock`, which no lookup by
        // panel id here used to search).
        var view = views.FirstOrDefault(v => v.AwaitsRowMenu(path))
                   ?? views.FirstOrDefault(v => string.Equals(v._paneDrawnPanel, panelId, StringComparison.Ordinal));
        if (view is null)
        {
            Report($"ROW MENU DROPPED panel={panelId} path={path} -- no drawn pane shows the panel");
            return;
        }
        view.ShowRowMenu(path, json);
    }

    /// <summary>jas §915: an `items_from` item's rows as flyout items (a toggle
    /// where the core gave a check state), each click sending the item's index
    /// and the row's.</summary>
    private void AddMenuRows(IList<MenuFlyoutItemBase> into, IReadOnlyList<PanelMenuSubRow> rows, string key,
                             string panelId, int index, string via)
    {
        foreach (var r in rows)
        {
            var (text, _) = MenuWire.Label(r.Label);
            MenuFlyoutItem item = r.Checked is bool on
                ? new ToggleMenuFlyoutItem { Text = text, IsChecked = on }
                : new MenuFlyoutItem { Text = text };
            item.IsEnabled = r.Enabled;
            var j = r.Index;
            item.Click += (_, _) => _canvas?.PanelMenu(new PanelMenuCmd { Group = key, PanelId = panelId, Index = index, Row = j, Via = via });
            into.Add(item);
        }
    }

    /// <summary>
    /// jas §915: an act asked for a panel-menu item's rows to pop up at the
    /// control it was on (the Brushes toolbar's library button). Drawn as the
    /// group menu's submenu is, BELOW the control (jas STATUS-flask 1045,
    /// <see cref="PanelMenuWire.PopupPlacement"/>); a control no drawn view
    /// holds is refused by name, never popped up somewhere else.
    /// </summary>
    private void OnPanelMenuPopup(DialogOpener at, PanelMenuRow item)
    {
        var views = DrawnViews();
        var view = views.FirstOrDefault(v => v._paneDrawnPanel == at.Panel);
        var el = view?.ControlAt(at.Path);
        if (el is null || el.ActualWidth <= 0 || el.ActualHeight <= 0)
        {
            Report($"RUSTFAIL PANEL MENU POPUP UNDRAWN panel={at.Panel} widget={at.Widget} path={at.Path ?? "(none)"} -- no drawn control to pop it up at");
            return;
        }
        var key = _dockGroups.FirstOrDefault(kv => ReferenceEquals(kv.Value.View, view)).Key ?? "pane";
        var flyout = new MenuFlyout();
        AddMenuRows(flyout.Items, item.Rows ?? Array.Empty<PanelMenuSubRow>(), key, at.Panel, item.Index, "popup");
        flyout.ShowAt(el, new Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions { Placement = Enum.Parse<Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode>(PanelMenuWire.PopupPlacement) });
        Report($"PANEL MENU POPUP SHOWN group={key} panel={at.Panel} widget={at.Widget} index={item.Index} rows={flyout.Items.Count}");
    }

    /// <summary>Show which tab of a group is the panel its pane now holds.</summary>
    private void MarkDockTab(string key, string panelId)
    {
        if (!_dockGroups.TryGetValue(key, out var g)) { return; }
        foreach (var (id, tab) in g.Tabs)
        {
            var on = string.Equals(id, panelId, StringComparison.Ordinal);
            tab.FontWeight = on ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
            tab.Opacity = on ? 1.0 : 0.6;
        }
    }

    /// <summary>
    /// A group's collapse chevron (the owner's note 3, 2026-10-11): collapsed hides
    /// the group's body and keeps its header, as the dock model's
    /// `panel_group.collapsed` does on the Mac. Since FP-3 the state is the
    /// ENGINE's: the chevron sends `toggle_group_collapsed` and this draws what the
    /// engine answered (<see cref="OnLayoutChanged"/>). The row READS the body's
    /// visibility after drawing, so a chevron that hides nothing says so (Q6.DC).
    /// </summary>
    private void SetDockCollapsed(string key, bool collapsed, string via)
    {
        if (!_dockGroups.TryGetValue(key, out var g)) { return; }
        g.Body.Visibility = collapsed ? Visibility.Collapsed : Visibility.Visible;
        g.Chevron.Content = collapsed ? "▸" : "▾";
        // #774: the menu is hidden while its group is collapsed.
        g.Menu.Visibility = collapsed ? Visibility.Collapsed : Visibility.Visible;
        var body = g.Body.Visibility == Visibility.Collapsed ? "hidden" : "visible";
        Report($"DOCK GROUP key={key} collapsed={(collapsed ? "true" : "false")} body={body} via={via}");
    }

    /// <summary>Send a group's collapse toggle to the engine; the answer is drawn by <see cref="OnLayoutChanged"/>.</summary>
    private void ToggleDockGroup(string key, string via)
    {
        // R1-4b S5: a Right dock group by the Right dock's id, an edge group by its own.
        if (_canvas is null || !_dockGroups.ContainsKey(key) || LayoutWire.GroupAddress(key, _dockId) is not { } at) { return; }
        _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.ToggleCollapsed(at.DockId, at.GroupIdx), Group = key, Via = via });
    }

    /// <summary>The engine answered a layout verb: draw the touched group's collapse as it now reads.</summary>
    private void OnLayoutChanged(string key, string via, string stateJson)
    {
        // Row 312: every answer carries the dock's width; drawing it is idempotent.
        if (_dockWanted && !_freePanes)
        {
            if (LayoutWire.DockPaneWidth(stateJson) is { } dockWidth) { ApplyDockWidth(dockWidth, via); }
            else if (key == SplitterGroup) { Report($"RUSTFAIL DOCK WIDTH UNREAD via={via} -- the engine's answer carries no pane_widths.dock"); }
        }
        if (LayoutWire.Floating(stateJson) is { } floating) { PlaceFloating(floating, via, key); }
        if (LayoutWire.GroupAddress(key, _dockId) is null) { return; }
        if (LayoutWire.GroupCollapsed(stateJson, key) is not { } collapsed)
        {
            Report($"RUSTFAIL DOCK OP UNREADABLE group={key} via={via} -- the engine's answer");
            return;
        }
        SetDockCollapsed(key, collapsed, via);
    }

    /// <summary>Row 312: the group key a dock resize is sent under. Never `dock…`: a
    /// `dock{i}` key is parsed back to an anchored group (LayoutWire.FloatKey).</summary>
    private const string SplitterGroup = "splitter";

    /// <summary>Row 312: the splitter's drag, while a press holds it: where it began and the last width asked.</summary>
    private (double StartX, double StartWidth, double LastAsk)? _splitDrag;

    /// <summary>
    /// Row 312: draw the dock at the width the engine answered
    /// (`pane_widths.dock`), and re-plan each of its groups at the plan width
    /// that leaves (`PaneWidthCmd`, the edge docks' route; every later open of
    /// the group honours it). A width already drawn changes nothing; the launch
    /// seed's answer is reported so a reader sees the engine agreed.
    /// </summary>
    private void ApplyDockWidth(double width, string via)
    {
        var avail = (long)Math.Round(DockWire.PaneAvailFor(width, PaneHost.BorderThickness.Left));
        var row = string.Create(System.Globalization.CultureInfo.InvariantCulture,
            $"width={width:0.##} avail={avail} via={via}");
        if (Math.Abs(width - PaneHost.Width) < 0.25)
        {
            if (via == "seed") { Report("DOCK WIDTH SEEDED " + row); }
            return;
        }
        PaneHost.Width = width;
        // Row 313: one command for the whole right dock, so a group that enters
        // it later (a redock after a tear-out) opens at this width too.
        _canvas.DockWidth(new DockWidthCmd { AvailW = avail });
        Report("DOCK WIDTH " + row);
    }

    /// <summary>
    /// Row 312: put the splitter on the dock column's left edge. A press captures
    /// the pointer; each move of a whole DIP or more asks the engine for the
    /// width the drag implies (`DockWire.DockWidthForDrag`, rounded); the release
    /// ends the drag. The strip follows the dock's visibility.
    /// </summary>
    private void AddDockSplitter()
    {
        if (PaneHost.Parent is not Grid root)
        {
            Report("RUSTFAIL DOCK SPLITTER NOT PLACED -- the dock column is not in a grid");
            return;
        }
        var strip = new DockSplitter { Visibility = PaneHost.Visibility };
        Grid.SetRow(strip, Grid.GetRow(PaneHost));
        Grid.SetColumn(strip, Grid.GetColumn(PaneHost));
        PaneHost.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => strip.Visibility = PaneHost.Visibility);
        strip.PointerPressed += (_, e) =>
        {
            if (!strip.CapturePointer(e.Pointer)) { return; }
            e.Handled = true;
            var x = e.GetCurrentPoint(null).Position.X;
            _splitDrag = (x, PaneHost.Width, PaneHost.Width);
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture, $"DOCK SPLITTER PRESS width={PaneHost.Width:0.##} x={x:0.##}"));
        };
        strip.PointerMoved += (_, e) =>
        {
            if (_splitDrag is not { } d) { return; }
            e.Handled = true;
            var ask = Math.Round(DockWire.DockWidthForDrag(d.StartWidth, d.StartX, e.GetCurrentPoint(null).Position.X));
            if (Math.Abs(ask - d.LastAsk) < 1) { return; }
            _splitDrag = d with { LastAsk = ask };
            _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.ResizeDock(ask), Group = SplitterGroup, Via = "hand" });
        };
        strip.PointerReleased += (_, e) =>
        {
            if (_splitDrag is not { } d) { return; }
            e.Handled = true;
            _splitDrag = null;
            strip.ReleasePointerCapture(e.Pointer);
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture, $"DOCK SPLITTER RELEASE asked={d.LastAsk:0.##} drawn={PaneHost.Width:0.##}"));
        };
        strip.PointerCaptureLost += (_, _) => _splitDrag = null;
        root.Children.Add(strip);
    }

    /// <summary>R1-4b S2: ask the engine for the edge-dock rects over the canvas cell as it is now.</summary>
    private void AskEdgeRects(string cause)
    {
        if (_freePanes) { AskPanes(); return; }
        double w = FloatLayer.ActualWidth, h = FloatLayer.ActualHeight;
        if (w <= 0 || h <= 0)
        {
            // jas 836 Low 3: "not yet", not a refusal. The cell's first SizeChanged
            // re-asks while an edge dock exists.
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                $"EDGE RECTS DEFERRED cause={cause} -- the canvas cell is not laid out yet ({w}x{h}); its resize asks again"));
            // jas 838 Low 1: a draw that asks nothing still outdates every answer in flight.
            ++_edgeAskSeq;
            return;
        }
        _canvas.EdgeRects(new EdgeRectsCmd { W = w, H = h, Cause = cause, Seq = ++_edgeAskSeq });
    }

    /// <summary>
    /// R1-4b S2 (jas 815): the engine's rects arrived. An edge dock with no rect
    /// to draw in is refused by name, never drawn as nothing.
    /// </summary>
    private void OnEdgeRectsChanged(EdgeRectsCmd asked, string answer)
    {
        var cause = asked.Cause;
        // jas 836 Low 2: an answer is judged against the dock list of the draw
        // that asked; a newer draw's ask is in flight, and its answer will land.
        if (asked.Seq != _edgeAskSeq)
        {
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                $"EDGE RECTS STALE seq={asked.Seq} newest={_edgeAskSeq} cause={cause} -- dropped; the newest ask's answer draws"));
            return;
        }
        var rects = LayoutWire.EdgeRects(answer);
        if (LayoutWire.EdgeRectsMissing(_edgeDocks, rects) is { } why)
        {
            _edgeRects = null;
            Report($"RUSTFAIL EDGE RECTS REFUSED cause={cause} -- {why}");
            return;
        }
        // S4: the cut is measured against the cell the rects were ASKED over, not
        // the cell as it is when the answer lands.
        if (rects is null || LayoutWire.CanvasCut(rects, asked.W, asked.H) is not { } cut)
        {
            _edgeRects = null;
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                $"RUSTFAIL EDGE DOCK DRAW REFUSED cause={cause} -- the canvas rect is not inside the cell {asked.W:0.##}x{asked.H:0.##}"));
            return;
        }
        _edgeRects = rects;
        PlaceEdgeDocks(rects);
        ApplyCanvasCut(cut);
        Report(LayoutWire.EdgeDockDrawnRow(_edgeDocks, rects, cut, cause));
        // Q-flask-2: each edge group's panel at its own frame's width. The
        // engine side re-plans only a pane whose width changed.
        foreach (var (key, w) in LayoutWire.EdgePaneWidths(_edgeDocks, rects, PanePad, 1))
        {
            _canvas.PaneWidth(new PaneWidthCmd { Key = key, AvailW = w });
        }
    }

    /// <summary>
    /// R1-4b S3: build the Left and Bottom docks' frames on <c>EdgeDockLayer</c>,
    /// their groups by the same builder as the Right dock's, under their edge
    /// keys. Each stays hidden until the engine's rects place it.
    /// </summary>
    private void DrawEdgeDocks(Action<string, LayoutWire.Group, Panel> buildGroup)
    {
        EdgeDockLayer.Children.Clear();
        _edgeLeftFrame = null;
        _edgeBottomFrames.Clear();
        foreach (var a in _edgeDocks)
        {
            var id = a.Dock.DockId;
            if (a.Edge == "left")
            {
                var stack = new StackPanel();
                for (var gi = 0; gi < a.Dock.Groups.Count; gi++) { buildGroup(LayoutWire.EdgeKey("left", id, gi)!, a.Dock.Groups[gi], stack); }
                _edgeLeftFrame = EdgeFrame(stack, new Thickness(0, 0, 1, 0),
                    string.Create(System.Globalization.CultureInfo.InvariantCulture, $"edgeL{id}"));
            }
            else
            {
                // Rule 6: a Bottom dock's groups sit side by side, one frame each.
                for (var gi = 0; gi < a.Dock.Groups.Count; gi++)
                {
                    var key = LayoutWire.EdgeKey("bottom", id, gi)!;
                    var stack = new StackPanel();
                    buildGroup(key, a.Dock.Groups[gi], stack);
                    _edgeBottomFrames.Add(EdgeFrame(stack, new Thickness(gi == 0 ? 0 : 1, 1, 0, 0), key));
                }
            }
        }
    }

    /// <summary>
    /// One edge frame: the dock's light background, its inner border, and a
    /// vertical scroll for a group taller than its rect. The AutomationId is on
    /// the scroll, not the Border: a Border has no automation peer, so UIA would
    /// never see it (R1-4b S6 reads these rects off the screen).
    /// </summary>
    private FrameworkElement EdgeFrame(Panel stack, Thickness border, string automationId)
    {
        var scroll = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = stack,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(scroll, automationId);
        var frame = new Border
        {
            Background = _paints.Pane,
            BorderBrush = _paints.Edge,
            BorderThickness = border,
            Visibility = Visibility.Collapsed,
            Child = scroll,
        };
        EdgeDockLayer.Children.Add(frame);
        return frame;
    }

    /// <summary>R1-4b S3: put each edge frame at the engine's rect; a Bottom dock's groups at equal shares of its row.</summary>
    private void PlaceEdgeDocks(LayoutWire.EdgeRectSet rects)
    {
        static void Place(FrameworkElement f, LayoutWire.EdgeRect r)
        {
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(f, r.X);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(f, r.Y);
            f.Width = r.W;
            f.Height = r.H;
            f.Visibility = Visibility.Visible;
        }
        if (_edgeLeftFrame is { } left && rects.Left is { } l) { Place(left, l); }
        if (rects.Bottom is { } b)
        {
            var shares = LayoutWire.RowShares(b, _edgeBottomFrames.Count);
            for (var i = 0; i < shares.Count; i++) { Place(_edgeBottomFrames[i], shares[i]); }
        }
    }

    /// <summary>R1-4b S4: cut the canvas surface and its overlays to the engine's canvas rect.</summary>
    private void ApplyCanvasCut((double L, double T, double R, double B) cut)
    {
        _canvasCut = cut;
        ApplySurfaceMargins();
    }

    /// <summary>
    /// The surface's margins, from the two things that move it: the canvas cut
    /// (S4) on every side, and the canvas strip's height (STATUS-flask 255) on
    /// top of the surface and its hit shield only. The strip, the no-document
    /// cover and the focus target take the cut alone. With no edge dock the cut
    /// is 0 and every margin is what the strip alone set.
    /// </summary>
    private void ApplySurfaceMargins()
    {
        var (l, t, r, b) = _canvasCut;
        // -1 is "no strip placed yet", which moves nothing.
        var top = _canvasStripTop < 0 ? 0 : _canvasStripTop;
        Canvas.Margin = new Thickness(l, t + top, r, b);
        HitShield.Margin = new Thickness(l, t + top, r, b);
        CanvasStripHost.Margin = new Thickness(l, t, r, 0);
        NoDocumentCover.Margin = new Thickness(l, t, r, b);
        CanvasFocus.Margin = new Thickness(l, t, 0, 0);
    }

    /// <summary>Each floating dock's frame on <c>FloatLayer</c>, by the engine's dock id.</summary>
    private readonly Dictionary<int, Border> _floatFrames = new();

    /// <summary>
    /// Draw the floating docks (FP-4a): one frame per dock on the overlay, its
    /// groups built as the anchored ones are, at the engine's (x, y) and `z`.
    /// </summary>
    private void DrawFloating(string stateJson, Action<string, LayoutWire.Group, Panel> buildGroup)
    {
        FloatLayer.Children.Clear();
        _floatFrames.Clear();
        var floating = LayoutWire.Floating(stateJson);
        if (floating is null)
        {
            Report("RUSTFAIL FLOAT DOCK DRAW refused -- the engine's floating docks are unreadable");
            return;
        }
        foreach (var f in floating)
        {
            var stack = new StackPanel();
            // Row 314: a type with its own peer, so UI Automation finds the
            // title by its id although it has no Name.
            var title = new FloatTitleBar
            {
                Height = 14,
                Background = _paints.Bar,
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(title, string.Create(
                System.Globalization.CultureInfo.InvariantCulture, $"float{f.DockId}_title"));
            stack.Children.Add(title);
            for (var gi = 0; gi < f.Groups.Count; gi++) { buildGroup(LayoutWire.FloatKey(f.DockId, gi), f.Groups[gi], stack); }
            var frame = new Border
            {
                Width = f.Width,
                Background = _paints.Pane,
                BorderBrush = _paints.Edge,
                BorderThickness = new Thickness(1),
                Child = stack,
            };
            BlankPlacesGiveTheKeys(frame);
            FloatLayer.Children.Add(frame);
            _floatFrames[f.DockId] = frame;
            WireFloatGestures(f.DockId, frame, title);
        }
        PlaceFloating(floating, "draw");
        if (_freePanes)
        {
            foreach (var (key, width) in LayoutWire.FloatPaneWidths(floating, PanePad, 1)) { _canvas.PaneWidth(new PaneWidthCmd { Key = key, AvailW = width }); }
        }
    }

    /// <summary>The title drag in progress: the dock, and the press's offset inside its frame.</summary>
    private (int DockId, double Dx, double Dy, double X0, double Y0)? _floatDrag;

    /// <summary>
    /// A floating dock's gestures (FP-4b), as the web's `FloatingDocksView` has
    /// them: a press on the dock raises it (`bring_to_front`); a press on the
    /// TITLE starts a drag instead (the web's title handler stops propagation,
    /// so it does not raise); the frame follows the pointer and the release sends
    /// ONE `set_floating_position`; a title double-tap redocks (`redock`). Every
    /// change is the engine's, drawn from its answer.
    /// </summary>
    private void WireFloatGestures(int dockId, Border frame, FloatTitleBar title)
    {
        var group = string.Create(System.Globalization.CultureInfo.InvariantCulture, $"float{dockId}");
        frame.PointerPressed += (_, e) =>
        {
            _canvas?.LayoutOp(new LayoutOpCmd { Op = LayoutWire.BringToFront(dockId), Group = group, Via = "hand" });
        };
        title.PointerPressed += (_, e) =>
        {
            e.Handled = true;
            var at = e.GetCurrentPoint(FloatLayer).Position;
            var x0 = Microsoft.UI.Xaml.Controls.Canvas.GetLeft(frame);
            var y0 = Microsoft.UI.Xaml.Controls.Canvas.GetTop(frame);
            _floatDrag = (dockId, at.X - x0, at.Y - y0, x0, y0);
            title.CapturePointer(e.Pointer);
        };
        title.PointerMoved += (_, e) =>
        {
            if (_floatDrag is not { } d || d.DockId != dockId) { return; }
            var at = e.GetCurrentPoint(FloatLayer).Position;
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(frame, at.X - d.Dx);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(frame, at.Y - d.Dy);
        };
        title.PointerReleased += (_, e) =>
        {
            if (_floatDrag is not { } d || d.DockId != dockId) { return; }
            _floatDrag = null;
            title.ReleasePointerCapture(e.Pointer);
            var x = Microsoft.UI.Xaml.Controls.Canvas.GetLeft(frame);
            var y = Microsoft.UI.Xaml.Controls.Canvas.GetTop(frame);
            // A press released where it began (half of a double-tap) moved nothing.
            if (x == d.X0 && y == d.Y0) { return; }
            Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                $"FLOAT DOCK DRAG id={dockId} x={x} y={y} via=hand"));
            _canvas?.LayoutOp(new LayoutOpCmd { Op = LayoutWire.SetFloatingPosition(dockId, x, y), Group = group, Via = "hand" });
        };
        title.PointerCaptureLost += (_, _) => _floatDrag = null;
        title.DoubleTapped += (_, e) =>
        {
            e.Handled = true;
            _floatDrag = null;
            _canvas?.LayoutOp(new LayoutOpCmd { Op = LayoutWire.Redock(dockId), Group = group, Via = "hand" });
        };
    }

    /// <summary>How many floating docks the last placement drew, so an all-anchored dock stays quiet.</summary>
    private int _floatDrawn;

    /// <summary>
    /// Draw the engine's floating docks where it put them, then let the float
    /// tour read that answer. <paramref name="answeredGroup"/> is the group an
    /// in-place answer names, or null for a draw (Q-flask-1).
    /// </summary>
    private void PlaceFloating(IReadOnlyList<LayoutWire.Floated> floating, string via, string? answeredGroup = null)
    {
        PlaceFloatingFrames(floating, via);
        // A resize's clamp is nobody's answer: the tour reads only the placements its ops caused.
        if (via != "resize") { AdvanceFloatTour(floating, answeredGroup); }
    }

    /// <summary>
    /// SB_DOCK_FLOAT_TOUR (FP-6, Q6.FL): read the answer to the step in flight,
    /// then send the next one, through the same `LayoutOp` the gestures send.
    /// `FloatTour` decides every op and row; this only carries them out.
    /// </summary>
    private void AdvanceFloatTour(IReadOnlyList<LayoutWire.Floated> floating, string? answeredGroup)
    {
        if (_floatTour is null) { return; }
        if (_floatTour.Observe(floating, answeredGroup) is { } read) { Report(read); }
        SendFloatTourStep();
    }

    /// <summary>Send the tour's next op, or write its DONE row once the last answer is read.</summary>
    private void SendFloatTourStep()
    {
        if (_floatTour is null) { return; }
        if (_floatTour.Finished)
        {
            var docked = _dockGroups.Where(d => d.Key.StartsWith("dock", StringComparison.Ordinal)).ToList();
            Report($"FLOAT TOUR DONE steps={FloatTour.Steps} groups={docked.Count} tabs={docked.Sum(d => d.Value.Tabs.Count)}");
            _floatTour = null;
            return;
        }
        if (_floatTour.Next(_dockId) is not { } step) { return; }
        Report(step.Row);
        if (step.Op is null) { _floatTour = null; return; }
        _canvas.LayoutOp(new LayoutOpCmd { Op = step.Op, Group = step.Group, Via = "synth" });
    }

    /// <summary>Put each floating frame at the engine's (x, y) and `z`, and say so in one row.</summary>
    private void PlaceFloatingFrames(IReadOnlyList<LayoutWire.Floated> floating, string via)
    {
        var placed = new List<string>();
        foreach (var f in floating)
        {
            if (!_floatFrames.TryGetValue(f.DockId, out var frame)) { continue; }
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(frame, f.X);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(frame, f.Y);
            Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(frame, f.Z);
            placed.Add(string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{f.DockId}@{f.X},{f.Y}z{f.Z}"));
        }
        // Quiet while nothing floats and nothing just stopped floating (flask §510:
        // `docks=0` rode every layout answer, which was noise).
        var was = _floatDrawn;
        _floatDrawn = floating.Count;
        if (floating.Count == 0 && was == 0) { return; }
        Report($"FLOAT DOCK PLACED docks={floating.Count} groups={floating.Sum(f => f.Groups.Count)} "
             + $"at=[{string.Join(";", placed)}] via={via}");
    }

    /// <summary>
    /// jas row 111: while an act's shown group settles (its plan and the groups
    /// above it still drawing), keep it inside the dock's viewport with the
    /// smallest scroll (<see cref="LayoutWire.ScrollToShow"/>). Stops after 2 s.
    /// </summary>
    private void ScrollShownGroupIntoView()
    {
        if (_dockShowKey is not { } key || _dockScroll is null || _dockStack is null) { return; }
        if (DateTime.UtcNow > _dockShowUntil) { _dockShowKey = null; return; }
        if (!_dockGroups.TryGetValue(key, out var group) || group.Frame.ActualHeight <= 0) { return; }
        var top = group.Frame.TransformToVisual(_dockStack).TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
        var target = LayoutWire.ScrollToShow(top, group.Frame.ActualHeight, _dockScroll.VerticalOffset, _dockScroll.ViewportHeight);
        if (target is not { } y || y == _dockShowLast) { return; }
        _dockShowLast = y;
        Report($"DOCK SHOW key={key} top={top:0} height={group.Frame.ActualHeight:0} viewport={_dockScroll.ViewportHeight:0} "
             + $"offset={_dockScroll.VerticalOffset:0}->{y:0}");
        _dockScroll.ChangeView(null, y, null, disableAnimation: true);
    }

    private string _personDocument = "";
    private bool _personDirty;

    private void TitleForPerson() => Title = TitleVerdict.ForPerson(_personDocument, _personDirty);

    /// <summary>Show a person one sentence, in a dialog of Windows' own, and wait for OK.</summary>
    private async void Tell(string sentence)
    {
        try
        {
            if (!SbWinUi.Canvas.ForPerson) { return; }
            var box = new Windows.UI.Popups.MessageDialog(sentence, "Jas");
            WinRT.Interop.InitializeWithWindow.Initialize(box, WinRT.Interop.WindowNative.GetWindowHandle(this));
            await box.ShowAsync();
        }
        catch (Exception ex) { Report($"TELL FAILED {ex.GetType().Name}: {ex.Message}"); }
    }

    /// <summary>The paints of the window's parts, which follow Window > Appearance.</summary>
    private readonly Paints _paints = new();

    /// <summary>Give each part its paint, once: the brushes change, the parts keep them.</summary>
    private void PaintParts()
    {
        Root.Background = _paints.Window;
        Menu.Background = _paints.Bar;
        CanvasStripHost.Background = _paints.Bar;
        DialogTitleBar.Background = _paints.Bar;
        NoDocumentCover.Background = _paints.Pane;
        StatusLine.Foreground = _paints.Muted;
        DialogTitle.Foreground = _paints.Ink;
        foreach (var part in new[] { ToolbarHost, PaneHost, DialogFrame })
        {
            part.Background = _paints.Pane;
            part.BorderBrush = _paints.Edge;
        }
    }

    /// <summary>
    /// The arrangement carries the appearance (WORKSPACE.md): take its colours,
    /// and Windows' own controls and title bar in light or dark to suit. What
    /// draws icons in the ink is drawn again; the dock is, by its caller.
    /// </summary>
    private void TakeLook(string layout)
    {
        if (Look.Read(layout) is not { } look || look.Name == _paints.Name) { return; }
        _paints.Take(look);
        Root.RequestedTheme = look.Dark ? ElementTheme.Dark : ElementTheme.Light;
        AppWindow.TitleBar.PreferredTheme = look.Dark
            ? Microsoft.UI.Windowing.TitleBarTheme.Dark
            : Microsoft.UI.Windowing.TitleBarTheme.Light;
        OnPaneChanged(SbWinUi.Canvas.ToolbarPaneKey);
        OnPaneChanged(SbWinUi.Canvas.CanvasPaneKey);
        Report($"LOOK name={look.Name} dark={(look.Dark ? "true" : "false")} colours={look.Colors.Count}");
    }

    /// <summary>
    /// Give the drawing the keyboard when something in the dock's groups holds it.
    /// The id of the group's button that was reached by keys, or null.
    /// </summary>
    private string? LeaveTheDock()
    {
        if (Content?.XamlRoot is not { } root || FocusManager.GetFocusedElement(root) is not DependencyObject focused) { return null; }
        for (var at = focused; at is not null; at = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(at))
        {
            if (!_dockGroups.Values.Any(g => ReferenceEquals(g.Frame, at))) { continue; }
            var id = focused is Button { FocusState: FocusState.Keyboard } b ? Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(b) : null;
            CanvasFocus.Focus(FocusState.Programmatic);
            return id is { Length: > 0 } ? id : null;
        }
        return null;
    }

    /// <summary>The core published the dock's groups: build one frame per group, on the UI thread.</summary>
    private void OnDockChanged()
    {
        var snap = _canvas.Dock;
        if (snap is null || _dockStack is null) { return; }
        try
        {
            var labels = new Dictionary<string, string>(StringComparer.Ordinal);
            if (snap.PanelListJson.Length > 0)
            {
                using var list = System.Text.Json.JsonDocument.Parse(snap.PanelListJson);
                foreach (var row in list.RootElement.EnumerateArray())
                {
                    var id = row.GetProperty("id").GetString() ?? "";
                    var sum = row.GetProperty("summary");
                    labels[id] = sum.ValueKind == System.Text.Json.JsonValueKind.String ? sum.GetString() ?? id : id;
                }
            }
            TakeLook(snap.LayoutJson);
            var read = LayoutWire.Dock(snap.LayoutJson);
            if (read is null)
            {
                Report($"RUSTFAIL DOCK DRAW refused -- the layout for {snap.Name} is unreadable");
                return;
            }
            _dockId = read.DockId;
            _panelLabels = labels;
            // What holds the keyboard goes with the old groups, and the platform would
            // hand it to the next field. The drawing takes it, or, from a person who
            // moves by keys, the button in the same place.
            var keyed = LeaveTheDock();
            _dockStack.Children.Clear();
            _dockGroups.Clear();
            // One builder for a group's frame, anchored or floating (FP-4a).
            void BuildGroup(string key, LayoutWire.Group g, Panel host)
            {
                var ids = g.Panels.ToList();
                // A transparent background makes the strip's empty part hittable, so a
                // drag that starts there tears the whole group out (FP-5). Row 194: a
                // TabStrip, not a StackPanel, so tabs that do not fit shrink their
                // labels (with an ellipsis) instead of the last one being clipped.
                var tabs = new TabStrip
                {
                    Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
                };
                var tabList = new List<(string, Button)>();
                // R1-4b S5: a tear-out from an edge group detaches from ITS dock.
                var address = LayoutWire.GroupAddress(key, _dockId);
                if (address is not null) { WireTearOut(tabs, key, null); }
                foreach (var id in ids)
                {
                    var panelId = id;
                    var panelIdx = ids.IndexOf(id);
                    var label = labels.TryGetValue(id, out var l) ? l : id;
                    // Row 194: the label trims with an ellipsis when its tab shrinks.
                    var tab = new Button
                    {
                        Content = new TextBlock
                        {
                            Text = label,
                            TextTrimming = TextTrimming.CharacterEllipsis,
                            TextWrapping = TextWrapping.NoWrap,
                        },
                        FontSize = 11,
                        Padding = new Thickness(6, 2, 6, 2),
                        Margin = new Thickness(0, 0, 2, 0),
                        MinWidth = 0,
                        MinHeight = 0,
                        // A shrunk tab FILLS the width TabStrip gives it, as a web
                        // flex item does; left-aligned, a trimmed label left the
                        // button narrower than its slot and the gaps uneven.
                        HorizontalAlignment = HorizontalAlignment.Stretch,
                    };
                    // The tab's accessible name stays its whole label, cut or not.
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(tab, label);
                    if (_freePanes && tab.Content is TextBlock words)
                    {
                        // The label is cut first; the × stays whole.
                        var face = new Grid { ColumnDefinitions = { new ColumnDefinition(), new ColumnDefinition { Width = GridLength.Auto } } };
                        tab.Content = face;
                        tab.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                        face.Children.Add(words);
                        var cross = TabCross(key, panelIdx, label);
                        Grid.SetColumn(cross, 1);
                        face.Children.Add(cross);
                    }
                    // Row 284: the tab names its panel and its group for a driver.
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(tab, DockWire.TabAutomationId(key, panelId));
                    tab.Click += (_, _) => ChooseTab(key, panelId, panelIdx);
                    if (address is not null) { WireTearOut(tab, key, panelIdx); }
                    tabs.Children.Add(tab);
                    tabList.Add((id, tab));
                }
                var scroll = new ScrollViewer
                {
                    HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
                    VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
                };
                var groupKey = key;
                var chevron = new Button
                {
                    Content = "▾",
                    FontSize = 11,
                    Padding = new Thickness(6, 2, 6, 2),
                    MinWidth = 0,
                    MinHeight = 0,
                };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(chevron, key + "_collapse");
                ToolTipService.SetToolTip(chevron, "Collapse/Expand");
                chevron.Click += (_, _) => ToggleDockGroup(groupKey, "hand");
                // The 10-30 sitting, finding 7 (#774): the chevron and the menu sit at
                // the header's TRAILING edge whatever the tab count, in their own
                // `Auto` column; the tabs fill the `*` column (still the tear-out handle).
                var trailing = new StackPanel { Orientation = Orientation.Horizontal };
                trailing.Children.Add(chevron);
                // The panel menu (the owner's note 3, 2026-10-12): the core's rows
                // for the group's CURRENT panel, read when it is opened.
                var menuButton = new Button
                {
                    Content = "≡",
                    FontSize = 11,
                    Padding = new Thickness(6, 2, 6, 2),
                    MinWidth = 0,
                    MinHeight = 0,
                };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(menuButton, key + "_menu");
                ToolTipService.SetToolTip(menuButton, "Panel menu");
                menuButton.Click += (_, _) => RequestPanelMenu(groupKey, "hand");
                trailing.Children.Add(menuButton);
                var header = new Grid { Margin = new Thickness(4, 4, 4, 0) };
                header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                Grid.SetColumn(tabs, 0);
                Grid.SetColumn(trailing, 1);
                if (_freePanes)
                {
                    // The grip: there is always something to take the group by, however full the row is.
                    header.ColumnDefinitions.Insert(0, new ColumnDefinition { Width = GridLength.Auto });
                    Grid.SetColumn(tabs, 1);
                    Grid.SetColumn(trailing, 2);
                    var grip = new Border
                    {
                        Background = tabs.Background, Padding = new Thickness(2, 0, 4, 0),
                        Child = new TextBlock { Text = "⠿", FontSize = 11, Opacity = 0.6, IsHitTestVisible = false, VerticalAlignment = VerticalAlignment.Center },
                    };
                    WireTearOut(grip, key, null);
                    header.Children.Add(grip);
                }
                header.Children.Add(tabs);
                header.Children.Add(trailing);
                var body = new StackPanel();
                body.Children.Add(header);
                body.Children.Add(scroll);
                var frame = new Border
                {
                    BorderBrush = _paints.Edge,
                    BorderThickness = new Thickness(0, 0, 0, 1),
                    Child = body,
                };
                host.Children.Add(frame);
                // In range by construction: `LayoutWire.Dock` refuses an `active` outside its group.
                var active = g.Active;
                _dockGroups[key] = new DockGroup(new PaneView(this, frame, scroll, PaneAvailW, ids[active], topAligned: true), tabList, scroll, chevron, menuButton, frame, header);
                MarkDockTab(key, ids[active]);
                // The engine's collapse, drawn silently at build (the YAML seeds every group open).
                // #774: the menu is hidden while its group is collapsed.
                if (g.Collapsed) { scroll.Visibility = Visibility.Collapsed; chevron.Content = "▸"; menuButton.Visibility = Visibility.Collapsed; }
                // A group that no verb can name: its chevron is hidden, not inert.
                if (address is null) { chevron.Visibility = Visibility.Collapsed; }
            }
            var i = 0;
            foreach (var g in read.Groups) { BuildGroup(SbWinUi.Canvas.DockPaneKey(i++), g, _dockStack); }
            if (keyed is not null)
            {
                foreach (var b in _dockGroups.Values.SelectMany(d => d.Tabs.Select(t => t.Item2).Append(d.Chevron).Append(d.Menu)))
                {
                    if (Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(b) != keyed) { continue; }
                    b.Loaded += (_, _) => b.Focus(FocusState.Keyboard);
                }
            }
            // jas row 111 (spec #912): an ACT (Window > <panel>) that left a panel
            // newly on screen scrolls its group into the dock's view. A view act:
            // the layout is unchanged. It settles as the groups' plans arrive.
            var shown = snap.Cause == "act" ? LayoutWire.ShownGroup(_dockLast, read) : null;
            _dockLast = read;
            if (_freePanes && _room is { Dock.Collapsed: true }) { ShowLetters(); }
            if (shown is { } showIdx)
            {
                _dockShowKey = SbWinUi.Canvas.DockPaneKey(showIdx);
                _dockShowUntil = DateTime.UtcNow.AddSeconds(2);
                _dockShowLast = null;
                Report($"DOCK SHOW ASKED key={_dockShowKey} panel={read.Groups[showIdx].Panels[read.Groups[showIdx].Active]}");
            }
            // DOCK DRAWN counts the ANCHORED groups only: Q6.D compares it with the
            // `dock{i}` panes, and a floating group is not one.
            var docked = _dockGroups.Where(d => d.Key.StartsWith("dock", StringComparison.Ordinal)).ToList();
            // A republish after a verb (FP-4a) is REDRAWN, so Q6.D's DOCK DRAWN stays the load's.
            Report($"{(snap.Cause == "open" ? "DOCK DRAWN" : "DOCK REDRAWN")} name={snap.Name} groups={docked.Count} "
                 + $"tabs={docked.Sum(d => d.Value.Tabs.Count)}");
            DrawFloating(snap.LayoutJson, BuildGroup);
            // SB_DOCK_COLLAPSE=<group key>: the chevron replayed through its own
            // method, collapse then expand (Q6.DC). An unknown key is refused by name.
            // SB_DOCK_FLOAT=<dock key>:<x>,<y> (FP-4a): that anchored group detached to
            // a floating dock at (x, y), through the engine's `detach_group`, once.
            var floatKnob = Environment.GetEnvironmentVariable("SB_DOCK_FLOAT");
            if (!_dockFloatDone && !string.IsNullOrWhiteSpace(floatKnob))
            {
                _dockFloatDone = true;
                var parts = floatKnob.Trim().Split(':', ',');
                var inv = System.Globalization.CultureInfo.InvariantCulture;
                if (parts.Length == 3 && _dockGroups.ContainsKey(parts[0]) && parts[0].StartsWith("dock", StringComparison.Ordinal)
                    && int.TryParse(parts[0].AsSpan(4), System.Globalization.NumberStyles.None, inv, out var fi)
                    && double.TryParse(parts[1], System.Globalization.NumberStyles.Float, inv, out var fx)
                    && double.TryParse(parts[2], System.Globalization.NumberStyles.Float, inv, out var fy))
                {
                    _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.DetachGroup(_dockId, fi, fx, fy), Group = parts[0], Via = "synth" });
                }
                else
                {
                    Report($"RUSTFAIL DOCK FLOAT REFUSED value={floatKnob.Trim()} -- want <dock key>:<x>,<y> with a key of the {docked.Count} anchored group(s)");
                }
            }
            // R1-4b S1 (flask 829): every Left or Bottom anchored dock the engine
            // holds is named, so a run reads what the engine made. Nothing is
            // written when there is none, so every SB_DOCK baseline is unchanged.
            var anchoredAll = LayoutWire.AnchoredDocks(snap.LayoutJson);
            if (anchoredAll is null)
            {
                Report("RUSTFAIL EDGE DOCKS UNREADABLE -- the engine's anchored docks");
            }
            else if (anchoredAll.Any(a => a.Edge != "right"))
            {
                string Edge(string e) => anchoredAll.FirstOrDefault(a => a.Edge == e) is { } a
                    ? string.Create(System.Globalization.CultureInfo.InvariantCulture, $"dock{a.Dock.DockId}:{a.Dock.Groups.Count}") : "-";
                Report($"EDGE DOCKS left={Edge("left")} bottom={Edge("bottom")} cause={snap.Cause}");
            }
            // R1-4b S2: the rects are asked for on every draw that holds an edge
            // dock, with the cell as it is now (jas 823: never stored).
            _edgeDocks = anchoredAll?.Where(a => a.Edge is "left" or "bottom").ToList() ?? new List<LayoutWire.EdgeDock>();
            DrawEdgeDocks(BuildGroup);
            // jas 836 Low 1: the new frames stand at the last good rects while
            // their own answer is asked for, so a redraw never blanks them; the
            // answer then places them, or refuses by name.
            if (_edgeRects is { } lastRects && _edgeDocks.Count > 0
                && LayoutWire.EdgeRectsMissing(_edgeDocks, lastRects) is null) { PlaceEdgeDocks(lastRects); }
            else { _edgeRects = null; }
            if (_edgeDocks.Count > 0)
            {
                // SB_EDGE_ASK_TWICE=1 (R1-4b S6, jas 838 Low 2): the draw asks
                // twice, so the first answer lands behind a newer ask and must be
                // dropped as EDGE RECTS STALE; only the second draws.
                if (Environment.GetEnvironmentVariable("SB_EDGE_ASK_TWICE") == "1") { AskEdgeRects("draw"); }
                AskEdgeRects("draw");
            }
            else if (!_freePanes && _canvasCut != default)
            {
                // The last edge dock went: the canvas takes its strips back, and
                // an answer still in flight is stale (jas 838 Low 1).
                ++_edgeAskSeq;
                ApplyCanvasCut(default);
                Report($"EDGE DOCK DRAWN left=- bottom=- cut=0,0,0,0 cause={snap.Cause}");
            }
            // SB_DOCK_SNAP=<dock key>:<left|bottom> (R1-4b S1): that anchored group
            // is dropped ON that edge of the canvas cell, through the engine's own
            // drop-snap (`detach_group` with the cell as the viewport), once.
            var snapKnob = Environment.GetEnvironmentVariable("SB_DOCK_SNAP");
            if (!_dockSnapDone && !string.IsNullOrWhiteSpace(snapKnob))
            {
                _dockSnapDone = true;
                double cw = FloatLayer.ActualWidth, ch = FloatLayer.ActualHeight;
                if (LayoutWire.ParseDockSnap(snapKnob, docked.Count) is not { } sn)
                {
                    Report($"RUSTFAIL DOCK SNAP REFUSED value={snapKnob.Trim()} -- want <dock key>:<left|bottom> with a key of the {docked.Count} anchored group(s)");
                }
                else if (cw <= 0 || ch <= 0)
                {
                    Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                        $"RUSTFAIL DOCK SNAP REFUSED value={snapKnob.Trim()} -- the canvas cell is not laid out ({cw}x{ch})"));
                }
                else
                {
                    Report(string.Create(System.Globalization.CultureInfo.InvariantCulture,
                        $"DOCK SNAP SENT group=dock{sn.Idx} edge={sn.Edge} cell={cw}x{ch} via=synth"));
                    _dockSnapSent = true;
                    _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.DetachGroupToEdge(_dockId, sn.Idx, sn.Edge, cw, ch), Group = "snap", Via = "synth" });
                }
            }
            // SB_DOCK_FLOAT_TOUR=<dock key>,<dock key> (FP-6, Q6.FL): two groups
            // float, the first moves and is raised, both redock; one op at a time.
            var tourKnob = Environment.GetEnvironmentVariable("SB_DOCK_FLOAT_TOUR");
            if (!_floatTourAsked && !string.IsNullOrWhiteSpace(tourKnob))
            {
                _floatTourAsked = true;
                _floatTour = FloatTour.Parse(tourKnob, docked.Count);
                if (_floatTour is null)
                {
                    Report($"RUSTFAIL FLOAT TOUR REFUSED value={tourKnob.Trim()} -- want two distinct keys of the {docked.Count} anchored group(s)");
                }
                else
                {
                    SendFloatTourStep();
                }
            }
            var collapseKnob = Environment.GetEnvironmentVariable("SB_DOCK_COLLAPSE");
            // An edge group's key (R1-4b S5) exists only once SB_DOCK_SNAP's
            // answer is drawn, so the knob waits for that draw, not the load's.
            var collapseWaits = collapseKnob is not null && collapseKnob.Trim().StartsWith("edge", StringComparison.Ordinal)
                && _dockSnapSent && _edgeDocks.Count == 0;
            if (!_dockCollapseDone && !collapseWaits && !string.IsNullOrWhiteSpace(collapseKnob))
            {
                _dockCollapseDone = true;
                var ck = collapseKnob.Trim();
                if (_floatTour is not null && _floatTour.Names(ck))
                {
                    // Q-flask-4 (jas 844): the tour matches answers by group, so a
                    // collapse of its own key would race a step; refused, never raced.
                    Report($"RUSTFAIL DOCK COLLAPSE REFUSED key={ck} -- it is a key of SB_DOCK_FLOAT_TOUR, whose steps would read its answers");
                }
                else if (_dockGroups.ContainsKey(ck))
                {
                    // Through the engine, as the chevron goes: toggle, then toggle back.
                    ToggleDockGroup(ck, "synth");
                    ToggleDockGroup(ck, "synth");
                }
                else
                {
                    Report($"RUSTFAIL DOCK COLLAPSE REFUSED key={ck} -- the dock has {_dockGroups.Count} group(s)");
                }
            }
            // SB_PANEL_MENU_SYNTH=<group key>:<index>: the group's menu read, then
            // that item run, through the same commands the button and the flyout
            // send (Q6.PM). Anything it cannot read, or a group the dock lacks, is
            // refused by name.
            var menuKnob = Environment.GetEnvironmentVariable("SB_PANEL_MENU_SYNTH");
            if (!_panelMenuSynthDone && !string.IsNullOrWhiteSpace(menuKnob))
            {
                _panelMenuSynthDone = true;
                var pk = PanelMenuWire.SynthKnob(menuKnob);
                if (pk is null)
                {
                    Report($"RUSTFAIL PANEL MENU SYNTH REFUSED knob='{menuKnob.Trim()}' -- not <group key>:<index>");
                }
                else if (!_dockGroups.ContainsKey(pk.Value.Group))
                {
                    Report($"RUSTFAIL PANEL MENU SYNTH REFUSED group={pk.Value.Group} -- the dock has {_dockGroups.Count} group(s)");
                }
                else
                {
                    _panelMenuSynth = pk;
                    RequestPanelMenu(pk.Value.Group, "synth");
                }
            }
        }
        catch (Exception ex)
        {
            Report($"RUSTFAIL DOCK DRAW threw {ex.GetType().Name}: {ex.Message}");
        }
    }
    private bool _toolbarRefused;

    /// <summary>
    /// jas §274: the engine closed its last document (false) or an act opened
    /// one again (true). Closed, the surface is covered and no key reaches the
    /// engine's unshown model; the strip's own plan already draws no tab.
    /// </summary>
    private void OnDocumentOpenChanged(bool open)
    {
        NoDocumentCover.Visibility = open ? Visibility.Collapsed : Visibility.Visible;
        Report($"DOCUMENT SURFACE {(open ? "shown" : "hidden")} canvas-dips={Canvas.ActualWidth:0}x{Canvas.ActualHeight:0}");
    }

    /// <summary>Whether a document is open, so keys belong to it.</summary>
    private bool DocumentShown => NoDocumentCover.Visibility != Visibility.Visible;

    /// <summary>S2: whether the dialog layer is up, so input belongs to it.</summary>
    private bool DialogShown => DialogLayer.Visibility == Visibility.Visible;

    /// <summary>#783: the outside press a flyout's smoke holds, if any.</summary>
    private readonly OutsidePress _outsidePress = new();

    /// <summary>The smoke under a modal dialog, black at 0.15 (DIALOGS.md), and
    /// under a flyout (clear, and still hit-testable, unlike no brush).</summary>
    private readonly Microsoft.UI.Xaml.Media.SolidColorBrush _dialogDim =
        new(Microsoft.UI.ColorHelper.FromArgb(0x26, 0x00, 0x00, 0x00));
    private readonly Microsoft.UI.Xaml.Media.SolidColorBrush _dialogClear =
        new(Microsoft.UI.Colors.Transparent);

    /// <summary>S2: the view drawing the open dialog, rebuilt when the dialog's id changes.</summary>
    private PaneView? _dialogView;
    private string? _dialogViewId;
    private long _dialogViewW;

    /// <summary>
    /// #783: the rect, in the dialog layer's DIPs, of the panel control that
    /// opened the dialog, or null when no drawn view holds it. The layer spans
    /// the window's root grid, so the root's coordinates are the layer's.
    /// </summary>
    private (double X, double Y, double W, double H)? AnchorOf(DialogOpener? opener)
    {
        if (opener is null) { return null; }
        var views = DrawnViews();
        var el = views.FirstOrDefault(v => v._paneDrawnPanel == opener.Panel)?.ControlAt(opener.Path);
        if (el is null || el.ActualWidth <= 0 || el.ActualHeight <= 0) { return null; }
        var r = el.TransformToVisual((UIElement)Content)
                  .TransformBounds(new Windows.Foundation.Rect(0, 0, el.ActualWidth, el.ActualHeight));
        return (r.X, r.Y, r.Width, r.Height);
    }

    /// <summary>#783: the dismissing press ended; the smoke a close left up goes with it.</summary>
    private void EndOutsidePress()
    {
        if (!_outsidePress.Released()) { return; }
        DialogLayer.Visibility = Visibility.Collapsed;
        DialogFrame.Visibility = Visibility.Visible;
        Report("DIALOG SMOKE RELEASED");
    }

    /// <summary>
    /// S2: draw the engine's newest dialog reading. Open: the TOP dialog's plan
    /// through the panel materializer, in the modal layer. Closed: the layer
    /// goes. ⛔ UNREADABLE IS NOT CLOSED: the layer stays as it was, with a
    /// RUSTFAIL row, so a dialog the engine holds is never hidden by a guess.
    /// </summary>
    private void OnDialogChanged()
    {
        if (_canvas.Dialog is not { } snap) { return; }
        if (snap.Reading is not { } r)
        {
            Report($"RUSTFAIL DIALOG DRAW unreadable seq={snap.Seq} cause={snap.Cause} -- the layer is left as it was");
            return;
        }
        if (!r.Open)
        {
            var was = _dialogViewId;
            // #783: a flyout's dismissing press holds the clear smoke up, with
            // the frame gone, until that press is released.
            var held = !_outsidePress.HideOnClose();
            if (held) { (DialogFrame.Visibility, DialogSmoke.Background) = (Visibility.Collapsed, _dialogClear); }
            else { DialogLayer.Visibility = Visibility.Collapsed; }
            DialogScroll.Content = null;
            _dialogView = null;
            _dialogViewId = null;
            // The keyboard goes back to the drawing, and not to the next tab stop (APP.md, "Focus").
            if (was is not null) { CanvasFocus.Focus(FocusState.Programmatic); }
            if (was is not null) { Report($"DIALOG HIDDEN dialog={was} seq={snap.Seq} cause={snap.Cause}{(held ? " smoke=held" : "")}"); }
            return;
        }
        // A view's width is fixed at build, so a new dialog OR a new width
        // (a pop to a parent that declares another) builds a new one.
        var another = _dialogViewId != r.Id;
        if (_dialogView is null || another || _dialogViewW != snap.AvailW)
        {
            _dialogViewW = snap.AvailW;
            _dialogView = new PaneView(this, DialogFrame, DialogScroll, snap.AvailW, r.Id, topAligned: true, dialog: true);
            _dialogViewId = r.Id;
            DialogScroll.Width = snap.AvailW + 2 * PanePad;
        }
        // A tall dialog scrolls inside 80% of the window. Before the window's
        // first layout there is no height to take 80% of, so none is set.
        var windowH = ((FrameworkElement)Content).ActualHeight;
        if (windowH > 0) { DialogScroll.MaxHeight = windowH * 0.8; }
        DialogTitle.Text = r.Title;
        // #783: a flyout is a bare popover beside the control that opened it; a
        // modal dialog is dimmed, titled and centred.
        _outsidePress.Opened();
        var look = DialogWire.Look(r.Modal, r.Modal ? null : AnchorOf(snap.Opener));
        DialogSmoke.Background = look.Dim ? _dialogDim : _dialogClear;
        DialogTitleBar.Visibility = look.TitleBar ? Visibility.Visible : Visibility.Collapsed;
        DialogFrame.CornerRadius = new CornerRadius(look.Dim ? 8 : 4);
        var placed = look.Left.HasValue && look.Top.HasValue;
        DialogFrame.HorizontalAlignment = placed ? HorizontalAlignment.Left : HorizontalAlignment.Center;
        DialogFrame.VerticalAlignment = placed ? VerticalAlignment.Top : VerticalAlignment.Center;
        DialogFrame.Margin = placed
            ? new Thickness(look.Left.GetValueOrDefault(), look.Top.GetValueOrDefault(), 0, 0)
            : new Thickness(0);
        DialogFrame.Visibility = Visibility.Visible;
        var first = DialogLayer.Visibility != Visibility.Visible;
        DialogLayer.Visibility = Visibility.Visible;
        try { _dialogView.DrawPane(new PanelSnapshot(r.Id, r.PlanJson!, snap.Seq, snap.Cause)); }
        catch (Exception ex)
        {
            Report($"RUSTFAIL DIALOG DRAW threw {ex.GetType().Name}: {ex.Message}");
            return;
        }
        // The focus follows the dialog: into one that opens, and back into the
        // parent that a nested one leaves.
        if (first || another) { FocusDialogBox(r.Title); }
        var at = placed ? $"{look.Left:0.#},{look.Top:0.#}" : "centre";
        Report($"DIALOG SHOWN dialog={r.Id} depth={r.Depth} modal={(r.Modal ? "true" : "false")} avail-w={snap.AvailW} "
             + $"seq={snap.Seq} cause={snap.Cause} frame-dips={DialogFrame.ActualWidth:0}x{DialogFrame.ActualHeight:0} "
             + $"look={(look.Dim ? "modal" : "popover")} at-dips={at} opener={snap.Opener?.Widget ?? "-"}");
    }

    /// <summary>
    /// The focus into the dialog's own box (SCHEMA.md, "Keys While a Dialog Is
    /// Open"): Enter there is the default button's, Tab goes to the first control
    /// and Shift+Tab to the last. It was the close box's, whose Enter is Cancel
    /// (pressed on the Windows box, 2026-12-22). WinUI focuses only what Tab can
    /// stop at, so the box is a stop until the focus leaves it.
    /// </summary>
    private void FocusDialogBox(string name)
    {
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(DialogScroll, name);
        DialogScroll.IsTabStop = true;
        if (!DialogScroll.Focus(FocusState.Programmatic)) { Report("RUSTFAIL DIALOG FOCUS refused by the dialog's box"); }
    }

    /// <summary>A registry pane's new plan was published. Draw it, on the UI thread.</summary>
    private void OnPaneChanged(string key)
    {
        if (!_canvas.Panes.TryGetValue(key, out var snap)) { return; }
        if (key == SbWinUi.Canvas.CanvasPaneKey && !PlaceCanvasStrip(snap.PlanJson)) { return; }
        var view = key == SbWinUi.Canvas.ToolbarPaneKey ? _toolbar
                 : key == SbWinUi.Canvas.CanvasPaneKey ? _canvasStrip
                 : DockGroupView(key);
        if (view is null) { return; }
        try { view.DrawPane(snap); }
        catch (Exception ex)
        {
            Report($"RUSTFAIL {(key == SbWinUi.Canvas.ToolbarPaneKey ? "TOOLBAR" : $"PANE key={key}")} DRAW threw "
                 + $"{ex.GetType().Name}: {ex.Message}");
        }
        if (key.StartsWith("dock", StringComparison.Ordinal) || key.StartsWith("float", StringComparison.Ordinal)
            || key.StartsWith("edge", StringComparison.Ordinal)) { MarkDockTab(key, snap.PanelId); }
    }

    /// <summary>
    /// §255: size the canvas strip to the y at which the plan places the
    /// drawing surface, and move the surface (and its hit shield) down by the
    /// same. False, with a refusal row, when the plan does not place it.
    /// ⚠️ THE ONE RESIZE: the plan arrives after the surface's first layout, so
    /// the surface is resized once, here, when the strip first appears.
    /// </summary>
    private bool PlaceCanvasStrip(string plan)
    {
        if (PanelWire.SurfaceTop(plan, CanvasSurfaceId) is not { } top || top < 0)
        {
            Report($"RUSTFAIL CANVAS STRIP REFUSED -- the {CanvasPanelId} plan places no {CanvasSurfaceId}");
            if (!_canvasStripSettled) { _canvasStripSettled = true; Canvas.InvalidateArrange(); }
            return false;
        }
        _canvasStripSettled = true;
        if (NoDocumentCover.Child is null && PanelWire.Logo(plan) is { } logo) { ShowLogo(logo); }
        if (top == _canvasStripTop) { return true; }
        Report($"CANVAS STRIP height={top} was={(_canvasStripTop < 0 ? "none" : _canvasStripTop.ToString())} "
             + $"canvas-dips={Canvas.ActualWidth:0}x{Canvas.ActualHeight:0}");
        _canvasStripTop = top;
        CanvasStripHost.Height = top;
        CanvasStripHost.Visibility = top > 0 ? Visibility.Visible : Visibility.Collapsed;
        ApplySurfaceMargins();
        // A layout pass even when nothing moved (a zero strip), so the deferred
        // HITTARGET row is always written.
        Canvas.InvalidateArrange();
        return true;
    }

    /// <summary>The logo, pale, where the page shows it while no document is open.</summary>
    private async void ShowLogo(string svg)
    {
        var picture = new Image
        {
            Width = 54, Height = 24, Opacity = 0.25, Margin = new Thickness(0, 10, 12, 0),
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top,
        };
        NoDocumentCover.Child = picture;
        try
        {
            using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
            using (var writer = new Windows.Storage.Streams.DataWriter(stream))
            {
                writer.WriteBytes(System.Text.Encoding.UTF8.GetBytes(svg));
                await writer.StoreAsync();
                writer.DetachStream();
            }
            stream.Seek(0);
            var scale = Content?.XamlRoot?.RasterizationScale ?? 1.0;
            var source = new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource { RasterizePixelWidth = 54 * scale, RasterizePixelHeight = 24 * scale };
            var status = await source.SetSourceAsync(stream);
            picture.Source = source;
            Report($"LOGO status={status}");
        }
        catch (Exception ex) { Report($"RUSTFAIL LOGO {ex.GetType().Name}: {ex.Message}"); }
    }

    private readonly CanvasCursorHost _canvasCursorHost;
    private readonly CanvasCursorHost _hitShieldCursorHost;

    /// <summary>
    /// Row 528: wrap <c>Canvas</c> and <c>HitShield</c> in thin
    /// <see cref="CanvasCursorHost"/> grids at their exact positions in the
    /// root grid so the shell can set <c>ProtectedCursor</c> for the active
    /// tool without changing layout or z-order.
    /// </summary>
    // ⛔ Asked of Root, never of `child.Parent`: in this window's constructor
    // that still says null. Asked so, no host was ever made, no tool had its
    // cursor, and the canvas pane's frame lay over the drawing.
    private CanvasCursorHost WrapInCursorHost(FrameworkElement child)
    {
        var index = Root.Children.IndexOf(child);
        if (index < 0) { throw new InvalidOperationException($"{child.Name} does not stand in the window's grid"); }
        var host = new CanvasCursorHost();
        Grid.SetRow(host, Grid.GetRow(child));
        Grid.SetColumn(host, Grid.GetColumn(child));
        Root.Children.RemoveAt(index);
        Grid.SetRow(child, 0);
        Grid.SetColumn(child, 0);
        host.Children.Add(child);
        Root.Children.Insert(index, host);
        return host;
    }

    private void OnCursorChanged(string cursor)
    {
        _canvasCursorHost.SetCursorName(cursor);
        _hitShieldCursorHost.SetCursorName(cursor);
    }

    public MainWindow()
    {
        InitializeComponent();
        PaintParts();
        _canvasCursorHost = WrapInCursorHost(Canvas);
        _hitShieldCursorHost = WrapInCursorHost(HitShield);
        foreach (var host in new UIElement[] { PaneHost, ToolbarHost, CanvasStripHost }) { BlankPlacesGiveTheKeys(host); }
        _dock = new PaneView(this, PaneHost, PaneScroll, PaneAvailW, PaneFirstPanelId);
        _toolbar = new PaneView(this, ToolbarHost, ToolbarScroll, ToolbarAvailW, ToolbarPanelId, topAligned: true, ownName: "Toolbar");
        _canvasStrip = new PaneView(this, CanvasStripHost, CanvasStripScroll, CanvasStripAvailW, CanvasPanelId, topAligned: true, pad: 0, ownName: "Document tabs");
        // `RUSTPENDING`, not a bare name: a window that has reported nothing yet
        // must SAY so. The bare title used to be indistinguishable from a run
        // whose verdict had been blanked by a verdict-less last row.
        Title = SbWinUi.Canvas.ForPerson ? TitleVerdict.ForPerson("", false) : TitleVerdict.Compose(VerifyTitle, TitleVerdict.Empty);
        if (SbWinUi.Canvas.ForPerson) { StatusLine.Visibility = Visibility.Collapsed; }
        _ui = DispatcherQueue;
        _canvas = new global::SbWinUi.Canvas(Report);
        _canvas.SurfaceSettled = OnSurfaceSettled;
        _canvas.SceneCompleted = AfterScene;
        _canvas.MenuChanged = OnMenuChanged;
        _canvas.DocumentDirtyChanged = OnDocumentDirtyChanged;
        _canvas.DocumentNamed = name => { _personDocument = name; TitleForPerson(); };
        _canvas.Told = Tell;
        _canvas.CursorChanged = OnCursorChanged;
        _canvas.MenuKeyChord = InvokeByKey;
        _canvas.TabLeftCanvas = OnTabLeftCanvas;
        _canvas.HashTaken = OnHashTaken;
        _canvas.PanelChanged = OnPanelChanged;
        _canvas.PaneChanged = OnPaneChanged;
        _canvas.PanelMenuRead = OnPanelMenuRead;
        _canvas.RowMenuRead = OnRowMenuRead;
        _canvas.NameFieldChanged = ShowNameField;
        _canvas.RowToShow = (panel, row) => { foreach (var v in DrawnViews()) { v.ShowRow(panel, row); } };
        _canvas.PanelMenuPopup = OnPanelMenuPopup;
        _canvas.ScreenColorWanted = PickScreenColor;
        _canvas.DockChanged = OnDockChanged;
        _canvas.LayoutChanged = OnLayoutChanged;
        _canvas.EdgeRectsChanged = OnEdgeRectsChanged;
        // SB_MCP_PIPE=1 ((A) W1b): serve the agent pipe, one client at a time.
        // Its lines go to the render queue; the engine's answers come back
        // through the canvas to the pipe's outbox.
        if (Environment.GetEnvironmentVariable("SB_MCP_PIPE") == "1")
        {
            var pipe = new McpPipe(McpWire.PipeName(Environment.ProcessId), a => _canvas.McpAttach(a), l => _canvas.McpLine(l), Report);
            _canvas.McpOut = pipe.Write;
            _canvas.McpPendingChanged = OnMcpPendingChanged;
            _mcpPipe = pipe;
            pipe.Start();
        }
        // R1-4b S2: a resized cell re-asks the rects, while an edge dock exists.
        // The window's own size law decides the size first (O2b), as the
        // floating clamp's does: a zero is refused, never asked about.
        FloatLayer.SizeChanged += (_, e) =>
        {
            if (_edgeDocks.Count == 0) { return; }
            var decision = SurfacePolicy.Decide((uint)e.NewSize.Width, (uint)e.NewSize.Height, hasSurface: true);
            if (decision != Decision.Accept)
            {
                Report($"EDGE RECTS {decision} {(uint)e.NewSize.Width}x{(uint)e.NewSize.Height} -- the rects stay as they were");
                return;
            }
            AskEdgeRects("resize");
        };
        // FP-6: a resized canvas cell keeps every floating dock reachable, by the
        // engine's `clamp_floating_docks`; sent only while something floats.
        FloatLayer.SizeChanged += (_, e) =>
        {
            if (_floatDrawn == 0) { return; }
            // The window's own size law: a zero (a minimised window) is REFUSED,
            // never clamped to, or every floating dock would jump to the corner.
            var decision = SurfacePolicy.Decide((uint)e.NewSize.Width, (uint)e.NewSize.Height, hasSurface: true);
            if (decision != Decision.Accept)
            {
                Report($"FLOAT DOCK CLAMP {decision} {(uint)e.NewSize.Width}x{(uint)e.NewSize.Height} -- docks stay where they are");
                return;
            }
            _canvas.LayoutOp(new LayoutOpCmd
            {
                Op = LayoutWire.ClampFloatingDocks(e.NewSize.Width, e.NewSize.Height),
                Group = "float",
                Via = "resize",
            });
        };
        _canvas.DialogChanged = OnDialogChanged;
        _canvas.DocumentOpenChanged = OnDocumentOpenChanged;
        _canvas.SavePlaceWanted = ChooseSavePlace;
        _canvas.ExportPdfReady = SaveExportedPdf;
        _canvas.PanesChanged = OnPanesChanged;
        _canvas.TimersRequested = OnTimersRequested;
        _canvas.TimerAnswered = (panel, widget, opened) =>
        {
            var heldSent = LongPress(panel, widget).Answered(opened);
            Report($"TIMER ANSWERED panel={panel} widget={widget} opened={(opened ? "true" : "false")}"
                 + (heldSent ? " held-click=sent" : ""));
        };
        _canvas.CloseApproved = () =>
        {
            _closeApproved = true;
            Report("WINDOW CLOSE approved");
            Close();
        };
        DialogClose.Click += (_, _) => _canvas.DialogDismiss("close-box", all: true);
        DialogScroll.LostFocus += (_, e) =>
        {
            if (ReferenceEquals(e.OriginalSource, DialogScroll)) { DialogScroll.IsTabStop = false; }
        };
        // #783: a press on the smoke is a press OUTSIDE the dialog: it closes
        // everything that is open and does nothing else (DIALOGS.md). The smoke
        // keeps that press, captured and handled, to its release, so neither half
        // reaches beneath.
        DialogSmoke.PointerPressed += (_, e) =>
        {
            _outsidePress.Pressed();
            e.Handled = true;
            DialogSmoke.CapturePointer(e.Pointer);
            var at = e.GetCurrentPoint(DialogSmoke).Position;
            Report($"DIALOG OUTSIDE PRESS dialog={_dialogViewId} at-dips=({at.X:0},{at.Y:0})");
            _canvas.DialogDismiss("outside", all: true);
        };
        DialogSmoke.PointerReleased += (_, e) =>
        {
            e.Handled = true;
            DialogSmoke.ReleasePointerCapture(e.Pointer);
            EndOutsidePress();
        };
        DialogSmoke.PointerCaptureLost += (_, _) => EndOutsidePress();

        // ⭐ THE PANE IS SHOWN BEFORE THE FIRST LAYOUT, AND ONLY FOR THE APP
        // (W2-5, stop 5). Shown here, its column is already taken when the
        // panel's first `SizeChanged` arrives, so the surface is born at its
        // final size and opening the pane costs no resize at all. Every
        // measurement scene leaves it collapsed and keeps the surface it
        // always had. The plan itself is read after the scene has run -- see
        // `StartFirstLayout` -- because the engine does not exist yet.
        // The SAME comparison the scene dispatch makes (no trim), so the pane
        // is shown exactly when the `app` scene is the one that will run.
        if (string.Equals(EffectiveScene(), "app",
                          StringComparison.OrdinalIgnoreCase))
        {
            _paneWanted = true;
            PaneHost.Width = PaneAvailW + 2 * PanePad + PaneHost.BorderThickness.Left;
            PaneHost.Visibility = Visibility.Visible;
            // THE TOOLBAR PANE, ON BY DEFAULT since step 3 (2026-10-11), once
            // the pane verdicts were shown to read their own pane beside it
            // (#343). `SB_TOOLBAR=0` turns it off; `PaneKnobs.Toolbar` decides.
            // THE DOCK's tab groups, behind SB_DOCK=<layout name> (e.g. Default):
            // the dock column then holds the groups instead of the one pane.
            var dockKnob = EffectiveDock();
            if (!string.IsNullOrWhiteSpace(dockKnob))
            {
                _dockWanted = true;
                _dockName = dockKnob.Trim();
                _dockStack = new StackPanel();
                _dockScroll = new ScrollViewer
                {
                    HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
                    VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                    Content = _dockStack,
                };
                PaneHost.Child = _dockScroll;
                _dockStack.LayoutUpdated += (_, _) => ScrollShownGroupIntoView();
            }
            if (PaneKnobs.Toolbar(Environment.GetEnvironmentVariable("SB_TOOLBAR"), true) == "on")
            {
                _toolbarWanted = true;
                ToolbarHost.Width = ToolbarAvailW + 2 * PanePad + ToolbarHost.BorderThickness.Right;
                ToolbarHost.Visibility = Visibility.Visible;
            }
            // §255: THE CANVAS STRIP (document tabs), on by default under `app`;
            // `SB_CANVAS_TABS=0` turns it off. The same knob rule as the toolbar.
            _canvasStripWanted = PaneKnobs.Toolbar(Environment.GetEnvironmentVariable("SB_CANVAS_TABS"), true) == "on";
            _freePanes = _dockWanted && _toolbarWanted
                && (SbWinUi.Canvas.ForPerson || Environment.GetEnvironmentVariable("SB_PANES") == "1");
            if (_freePanes) { InstallPanes(); }
        }
        else if (PaneKnobs.Toolbar(Environment.GetEnvironmentVariable("SB_TOOLBAR"), false) == "refused")
        {
            // Refused, never ignored: only `app` opens panes.
            _toolbarRefused = true;
        }
        if (!_paneWanted && PaneKnobs.Toolbar(Environment.GetEnvironmentVariable("SB_CANVAS_TABS"), false) == "refused")
        {
            _canvasStripRefused = true;
        }

        // SB_FULLSCREEN: THE COPY COST IS FIXED BY SURFACE AREA, so pricing it
        // needs a run at the display's full resolution and not at whatever size
        // WinUI happens to give a new window. The default 1904x941 is 1.79 Mpx
        // against this display's 8.29 Mpx -- 22% -- so a copy priced only there
        // understates the full-screen cost by ~4.6x.
        //
        // Set BEFORE the panel is laid out, so the FIRST SizeChanged (the one
        // that starts the run) is already the fullscreen size. If this ran after
        // layout the run would report 4K in its label while measuring a small
        // window -- and the numbers would look entirely plausible.
        if (Environment.GetEnvironmentVariable("SB_FULLSCREEN") == "1")
        {
            AppWindow.SetPresenter(Microsoft.UI.Windowing.AppWindowPresenterKind.FullScreen);
        }

        // ⛔ SB_TOPMOST=1 -- BECAUSE THE HARNESS KEPT PHOTOGRAPHING ITS OWN
        // CONSOLE INSTEAD OF THIS WINDOW. On Windows 11 the console host is
        // Windows Terminal, whose window `-WindowStyle Hidden` DOES NOT
        // suppress, so a black console lands on the desktop AFTER this window and
        // covers the canvas. Measured 2026-09-01 across three consecutive runs.
        // Hiding consoles is whack-a-mole; owning the top of the z-order is not.
        //
        // OPT-IN, so every S-B and S-C timing already on record keeps meaning
        // what it meant: a run is only comparable to another run it shares its
        // flags with.
        if (Environment.GetEnvironmentVariable("SB_TOPMOST") == "1"
            && AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter op)
        {
            op.IsAlwaysOnTop = true;
        }

        // SizeChanged rather than Loaded: a SwapChainPanel has no useful size
        // until it has been laid out. A NAMED handler rather than a lambda, so
        // the width and height it decides on have a method a reader (and O2b's
        // text gate) can name.
        this.Canvas.SizeChanged += OnCanvasSizeChanged;
        this.Canvas.CompositionScaleChanged += OnCompositionScaleChanged;
        WirePointer();

        // ONE `jas_engine_free`, at Quit, on the thread that made the engine.
        Closed += OnWindowClosed;
        // jas §299: the X asks the engine first, as Quit does.
        AppWindow.Closing += OnAppWindowClosing;
    }

    /// <summary>Set once the engine named the window close.</summary>
    private bool _closeApproved;

    private void OnAppWindowClosing(Microsoft.UI.Windowing.AppWindow sender,
                                    Microsoft.UI.Windowing.AppWindowClosingEventArgs args)
    {
        Report($"WINDOW CLOSING asked approved={(_closeApproved ? "true" : "false")}");
        if (_closeApproved) { return; }
        args.Cancel = true;
        _canvas.RequestQuit("window");
    }

    // =======================================================================
    // COAT 4 — REAL POINTER INPUT
    // =======================================================================

    /// <summary>
    /// ⚠️ HIT-TESTABILITY IS A BRANCH, NOT A DISCOVERY (FREEZE §1.4 / A4, stop 8).
    ///
    /// A `SwapChainPanel` with no `Background` may not be hit-testable, and
    /// `Background` cannot be set on it (its own Remarks page says so). The docs
    /// do not settle it and NEITHER DOES THIS MACHINE -- the shell does not
    /// compile on the Mac this was written on, so the question is decided at the
    /// box and not here.
    ///
    /// So BOTH ARMS ARE BUILT and one switch chooses: `SB_HIT=panel` (the
    /// default) puts the handlers on the panel; `SB_HIT=sibling` reveals a
    /// transparent `Border` in the SAME grid cell (`MainWindow.xaml`,
    /// `Grid.Row="0"`) and puts the SAME handlers on that. A `Transparent`
    /// background is hit-testable where a null one is not, which is the whole
    /// mechanism. Either way the receipt says which arm ran (`hit=PANEL` /
    /// `hit=SIBLING`), so a row can never be read as evidence about the arm it
    /// did not take.
    ///
    /// An unrecognised value is REFUSED BY NAME rather than falling back to the
    /// default: a run asked for the sibling that quietly used the panel would
    /// report the wrong arm in the one field the branch exists to answer.
    /// </summary>
    private void WirePointer()
    {
        var hit = Environment.GetEnvironmentVariable("SB_HIT");
        UIElement target;
        if (string.IsNullOrWhiteSpace(hit) || string.Equals(hit, "panel", StringComparison.OrdinalIgnoreCase))
        {
            _hit = "PANEL";
            target = this.Canvas;
        }
        else if (string.Equals(hit, "sibling", StringComparison.OrdinalIgnoreCase))
        {
            _hit = "SIBLING";
            HitShield.Visibility = Visibility.Visible;
            target = HitShield;
        }
        else
        {
            _hit = "REFUSED";
            StatusLine.Text = $"FAILED - SB_HIT='{hit}' is not recognised";
            Report($"RUSTFAIL SB_HIT='{hit}' is not recognised; use 'panel' or 'sibling'");
            return;
        }

        target.PointerPressed += OnPointerPressed;
        target.PointerMoved += OnPointerMoved;
        target.PointerReleased += OnPointerReleased;
        target.DoubleTapped += OnCanvasDoubleTapped;
        target.PointerWheelChanged += OnPointerWheel;
        target.PointerCaptureLost += OnPointerCaptureLost;
        target.PointerCanceled += OnPointerCanceled;

        // W5-3b: KEYS. The canvas is a SwapChainPanel, which cannot take focus,
        // so keys are read where they bubble to: the window's root content.
        if (this.Content is UIElement root)
        {
            root.KeyDown += OnKeyDown;
            // Also a key whose going up something else has used: Alt's is the menu's.
            root.AddHandler(UIElement.KeyUpEvent, new KeyEventHandler(OnKeyUp), handledEventsToo: true);
            AccessKeyManager.IsDisplayModeEnabledChanged += (_, _) => OnMenuLettersChanged();
            // A window that loses the keyboard hears no key go up.
            this.Activated += (_, e) =>
            {
                if (e.WindowActivationState == WindowActivationState.Deactivated) { _canvas.KeyHeld("", false, 0); }
                else { FocusTheCanvas("activated"); }
            };
            root.CharacterReceived += OnCharacterReceived;
        }

        // ⛔⛔ WHERE THE HIT TARGET ACTUALLY IS, IN THE COORDINATES THE INJECTOR
        // AIMS IN. This is the one number nothing on either side reports, and
        // without it the two sides cannot be compared at all.
        //
        // The injector computes its press from `GetClientRect`, which is the
        // WINDOW client -- the top of Grid.Row 0. The hit target (panel or
        // sibling; both) lives in Grid.Row 1, BELOW the MenuBar. So the offset
        // below is exactly the amount by which every injected aim point is high,
        // and a press shallower than it lands in the menubar and is never raised
        // on this element.
        //
        // Measured context (STATUS-flask §48/§52, kenai): the window client is
        // 1481 physical tall against a 1370 physical canvas -- 112 px unexplained
        // -- while the injector presses 54 physical (36 DIP) from the client top.
        // ⚠️ REPORTED, NOT ASSERTED: if this offset is small the geometry is
        // innocent and the search moves on. The row exists so the next head does
        // not have to rebuild it.
        var reported = false;
        void OnceLaidOut(object? s2, object e2)
        {
            if (reported) { return; }
            var el = (FrameworkElement)target;
            if (el.ActualHeight <= 0) { return; }   // layout has not run yet
            // §255: the canvas strip moves the surface down when its plan
            // arrives, so an offset read before then aims every press high by
            // the strip's height. Wait until the strip is placed (or refused).
            if (_canvasStripWanted && !_canvasStripSettled) { return; }
            reported = true;
            el.LayoutUpdated -= OnceLaidOut;
            FocusTheCanvas("start");
            try
            {
                var origin = el.TransformToVisual(this.Content).TransformPoint(new Windows.Foundation.Point(0, 0));
                Report($"HITTARGET which={_hit} offset-dips=({origin.X:0.##},{origin.Y:0.##}) "
                     + $"size-dips={el.ActualWidth:0.##}x{el.ActualHeight:0.##} "
                     + $"root-dips={((FrameworkElement)this.Content).ActualWidth:0.##}x{((FrameworkElement)this.Content).ActualHeight:0.##}");
            }
            catch (Exception ex)
            {
                // A REFUSAL BY NAME. A transform that throws must not read as an
                // offset of zero, which is the innocent answer.
                Report($"RUSTFAIL HITTARGET could not be located: {ex.GetType().Name}: {ex.Message}");
            }
        }
        ((FrameworkElement)target).LayoutUpdated += OnceLaidOut;
    }

    /// <summary>
    /// ⭐ ONE ROW PER POINTER EVENT, WITH THE FIELDS THAT SAY WHERE IT CAME
    /// FROM. Off unless `SB_TRACE_POINTER` is set, because a drag writes one row
    /// per event and the receipt is also the oracle for every other assertion.
    ///
    /// ⛔ WHY IT EXISTS. `move != k` -- the shell counting more `PointerMoved`
    /// than the injector sent -- has now survived two waves. #115 named a
    /// candidate mechanism and #117 refuted it by measurement; #117 characterised
    /// the extras as periodic in the drag's DURATION and said, in its own words,
    /// "characterised, not identified"; #118 priced them rather than explaining
    /// them. `probe_hold.ps1` then excluded everything below this class: a bare
    /// Win32 window driven by the SAME injector at the SAME configurations reads
    /// arrivals == k exactly, in both the legacy mouse stack and the pointer
    /// stack, repainting or not. So the extras are raised ABOVE the message
    /// queue, and these are the fields that say which:
    ///
    ///   `frame` and `ts`  -- a duplicate of either means one input frame was
    ///                        raised twice; distinct values on every row mean
    ///                        genuinely new frames arrived at this app and not
    ///                        at the probe.
    ///   `pos`             -- an extra that repeats the previous position is a
    ///                        re-delivery; one that moves is real motion.
    ///   `intermediates`   -- WinUI coalesces into a frame and offers the parts
    ///                        here; a count above 1 is the platform saying it
    ///                        merged, which is the OPPOSITE of an extra.
    ///   `update`          -- `PointerUpdateKind`; `Other` on a synthesized
    ///                        update, a button kind on a real transition.
    ///
    /// The row carries no verdict prefix ON PURPOSE: it is a note, not an
    /// outcome, and since the title carries the RUN's verdict rather than the
    /// last row's (see <see cref="TitleVerdict"/>) a diagnostic row can no
    /// longer blank the oracle -- which is what would have made this trace
    /// unusable during a real sitting.
    /// </summary>
    private void TracePointer(string kind, PointerRoutedEventArgs e)
    {
        if (!_tracePointer) { return; }
        try
        {
            var p = e.GetCurrentPoint(Canvas);
            var inter = e.GetIntermediatePoints(Canvas);
            Report($"POINTER-TRACE kind={kind} id={e.Pointer.PointerId} "
                 + $"ts={p.Timestamp} frame={p.FrameId} "
                 + $"pos=({p.Position.X:F2},{p.Position.Y:F2}) "
                 + $"contact={p.IsInContact} update={p.Properties.PointerUpdateKind} "
                 + $"intermediates={(inter is null ? -1 : inter.Count)} "
                 + $"move-count={_moveCount} gesture-open={_gestureOpen}");
        }
        catch (Exception ex)
        {
            // A trace that throws must not take the gesture with it -- the run
            // is still a measurement of everything else.
            Report($"POINTER-TRACE unavailable: {ex.GetType().Name}: {ex.Message}");
        }
    }

    /// <summary>
    /// The drawing has the keyboard when nothing else does, as at the start: a
    /// tool's letter works before the first press. A focused control keeps it.
    /// </summary>
    private void FocusTheCanvas(string cause)
    {
        if (Content is not UIElement content || content.XamlRoot is not { } root) { return; }
        // The window's own scroller around the content hands no key to it. An open
        // menu or list stands outside the content too, and keeps the focus.
        var at = FocusManager.GetFocusedElement(root) as DependencyObject;
        if (at is not null && at is not ScrollViewer && !ReferenceEquals(at, content)) { return; }
        var took = CanvasFocus.Focus(FocusState.Programmatic);
        Report($"FOCUS TO CANVAS cause={cause} was={at?.GetType().Name ?? "none"} took={(took ? "true" : "false")}");
    }

    /// <summary>
    /// A press on a place of <paramref name="host"/> that is no control gives the
    /// drawing the keys, as a page does. The scroller around such a place takes the
    /// press, and hands the keyboard to the first field in it: the next letter was
    /// written into Stroke's weight and picked no tool. Heard after the scroller.
    /// </summary>
    private void BlankPlacesGiveTheKeys(UIElement host) =>
        host.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) =>
        {
            if (DialogShown) { return; }
            for (var at = e.OriginalSource as DependencyObject; at is not null && !ReferenceEquals(at, host);
                 at = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(at))
            {
                if (at is Control and not ScrollViewer) { return; }
            }
            CanvasFocus.Focus(FocusState.Pointer);
        }), handledEventsToo: true);

    /// <summary>
    /// Enter has ended the typing in a panel's box, or a list of a panel was used
    /// with the mouse (<paramref name="cause"/>), and the drawing has the keys again: the next letter picks a tool (WIDGET_EVENTS.md, "Using them on the page").
    /// </summary>
    private void KeysToTheDrawing(string cause = "enter")
    {
        var took = CanvasFocus.Focus(FocusState.Programmatic);
        Report($"FOCUS TO CANVAS cause={cause} took={(took ? "true" : "false")}");
    }

    /// <summary>Alt was held for something else than the menu: a drag, the wheel.</summary>
    private bool _altUsed;

    /// <summary>The wheel, or two fingers on a trackpad. What it does is the engine's.</summary>
    private void OnPointerWheel(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(this.Canvas).Properties;
        var mods = Mods(e);
        if ((mods & JasCore.ModAlt) != 0) { _altUsed = true; LeaveMenuLetters(); }
        var (dx, dy) = KeyWire.WheelWay(p.MouseWheelDelta, p.IsHorizontalMouseWheel, (mods & JasCore.ModShift) != 0);
        var (x, y) = Physical(e);
        _canvas.Wheel(x, y, dx, dy, mods);
        e.Handled = true;
    }

    private bool _rightPress;

    /// <summary>The menu at a right click on the drawing (<see cref="MenuWire.AtTheDrawing"/>).</summary>
    private void OpenDrawingMenu(Windows.Foundation.Point at)
    {
        var flyout = new MenuFlyout();
        foreach (var (id, label, isEnabled) in MenuWire.AtTheDrawing(id =>
            _menuItems.TryGetValue(id, out var line) ? (line.Text, line.IsEnabled) : null))
        {
            if (label is null) { flyout.Items.Add(new MenuFlyoutSeparator()); continue; }
            var item = MenuRow("at_" + id, label, null, isEnabled);
            item.Click += (_, _) =>
            {
                if (id == MenuWire.DeleteLine) { _canvas.Key(JasCore.KeyDelete, 0); }
                else { Invoke(_menuActions[id], id); }
            };
            flyout.Items.Add(item);
        }
        flyout.Closed += (_, _) => FocusTheCanvas("the drawing's menu");
        Report($"DRAWING MENU items={flyout.Items.Count}");
        flyout.ShowAt(Canvas, new Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions { Position = at });
    }

    private void OnPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        // Finding 13: a value typed into a panel and clicked away from onto the
        // canvas is committed BEFORE the press reaches the engine (the press may
        // deselect), then focus leaves the panel for the canvas's own.
        foreach (var view in DrawnViews()) { view.CommitFocusedEdit(); }
        CanvasFocus.Focus(FocusState.Pointer);
        // The right button draws nothing: where it goes up, the menu opens.
        _rightPress = !_gestureOpen && e.GetCurrentPoint(Canvas).Properties.IsRightButtonPressed;
        if (_rightPress)
        {
            LeaveMenuLetters();
            e.Handled = true;
            // So that it goes up here, wherever the pointer is by then.
            (sender as UIElement)?.CapturePointer(e.Pointer);
            return;
        }
        if (sender is UIElement el) { el.CapturePointer(e.Pointer); }
        TracePointer("PRESS", e);
        _gestureOpen = true;
        // ⛔ THE PRESS'S OWN FRAME IS SEEDED HERE, because XAML re-raises IT as
        // a `PointerMoved` too: the k=2 trace carries a MOVE at the press's
        // frame with `update=LeftButtonPressed` on it. Without this seed the
        // press's frame would be counted as the drag's first move.
        {
            var pressed = e.GetCurrentPoint(Canvas);
            _lastFrameId = pressed.FrameId;
            _lastTimestamp = pressed.Timestamp;
            _lastPosX = pressed.Position.X;
            _lastPosY = pressed.Position.Y;
        }
        _dupFrames = 0;
        _movesRaised = 0;
        _pointerId = e.Pointer.PointerId;
        _device = e.Pointer.PointerDeviceType.ToString();
        _pressCount++;
        _moveCount = 0;
        _releaseCount = 0;
        var (x, y) = Physical(e);
        _pressX = x;
        _pressY = y;
        _lastX = x;
        _lastY = y;
        if ((Mods(e) & JasCore.ModAlt) != 0) { _altUsed = true; }
        LeaveMenuLetters();
        _canvas.Pointer(JasCore.PointerPress, x, y, Mods(e));
        e.Handled = true;
    }

    /// <summary>
    /// ⭐ A HOVER IS FORWARDED, AND IT IS NOT A DRAG (W5-2). `MOD_DRAGGING`
    /// (`ffi_pointer.rs:35`) exists because the canvas has no such concept and
    /// the tool trait does -- `on_move`'s `dragging` -- so the shell is the only
    /// thing that knows. Inside a gesture a move carries it; outside one it does
    /// not, and it still reaches the tool, because `pen.yaml:83-85` draws its
    /// rubber band from `mouse_x/y` set on every `on_mousemove`, pressed or not,
    /// and captured-only forwarding starved it. That idle motion is SAFE for
    /// every tool -- no tool writes the document on an unpressed move -- is
    /// measured in the core over all of `TOOL_IDS`
    /// (`an_unpressed_move_changes_no_tools_document`); the pen's half is
    /// `the_pen_rubber_band_follows_an_unpressed_pointer`.
    /// </summary>
    private void OnPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (!_gestureOpen) { ForwardIdleMove(e); return; }

        // ⭐⭐ ONE INPUT FRAME IS ONE MOVE. THIS IS THE `move != k` DEFECT, AND
        // IT IS A RE-DELIVERY, NOT AN ARRIVAL.
        //
        // MEASURED on kenai 2026-09-06 with `SB_TRACE_POINTER=1`. k=2 at settle
        // 800 ms: `frame=4` was raised THREE times and `frame=5` TWICE, every
        // repeat carrying the SAME `FrameId` AND the SAME `Timestamp` AND the
        // same position. k=7 at settle 10 ms: seven moves, frames 4..10, each
        // raised exactly ONCE. So the repeats are XAML re-raising a frame the
        // shell has already applied, and they multiply with the IDLE GAP after
        // a frame -- which is precisely #117's "one extra per few hundred ms
        // while the button is held", seen from the other side.
        //
        // ⛔ AND IT IS NOT MERELY A COUNT. Every repeat also called
        // `_canvas.Pointer(PointerMove, ...)`, so the CORE was driven with a
        // point it had already been given, several times per stationary
        // moment. The counter was the visible half of a real defect.
        //
        // ⛔ EXCLUDED FIRST, BY MEASUREMENT, NOT BY ARGUMENT: `probe_hold.ps1`
        // drives a bare Win32 window with this harness's own injector at these
        // same configurations and reads arrivals == k EXACTLY -- in the legacy
        // mouse stack and in the pointer stack, repainting at 5 ms or not at
        // all. The injector, `SendInput`, the mouse stack, the pointer stack
        // and the message queue are therefore all innocent. #115's candidate
        // (positioned button events) was already refuted by #117.
        //
        // THE TEST IS THE WHOLE TRIPLE, not the frame id alone: a genuinely new
        // sample cannot share a predecessor's frame id, timestamp AND position,
        // so nothing real is dropped. Coalesced samples inside one frame are
        // offered through `GetIntermediatePoints`, which this shell does not
        // read -- so they were never separate events here to lose.
        // BEFORE THE DECISION. This is the third site of the identity described
        // on `_movesRaised`; counting it after the branch would make it a copy
        // of one of the other two rather than a witness over both.
        _movesRaised++;

        var pp = e.GetCurrentPoint(Canvas);
        if (_lastFrameId.HasValue
            && pp.FrameId == _lastFrameId.Value
            && pp.Timestamp == _lastTimestamp
            && pp.Position.X == _lastPosX
            && pp.Position.Y == _lastPosY)
        {
            // ⛔ COUNTED AND REPORTED, NEVER SILENTLY DROPPED. A shell that
            // quietly swallowed these would be indistinguishable from one where
            // they had stopped happening, and the next wave would have to
            // rediscover the whole finding.
            _dupFrames++;
            TracePointer("MOVE-DUP", e);
            e.Handled = true;
            return;
        }
        _lastFrameId = pp.FrameId;
        _lastTimestamp = pp.Timestamp;
        _lastPosX = pp.Position.X;
        _lastPosY = pp.Position.Y;

        TracePointer("MOVE", e);
        var (x, y) = Physical(e);
        _lastX = x;
        _lastY = y;
        _moveCount++;
        _canvas.Pointer(JasCore.PointerMove, x, y, Mods(e) | JasCore.ModDragging);
        e.Handled = true;
    }

    /// <summary>
    /// An unpressed move: forwarded with `MOD_DRAGGING` CLEAR, de-duplicated by
    /// the same frame/timestamp/position triple as a drag (XAML re-raises a
    /// hover frame as it re-raises a drag frame), and counted on NONE of the
    /// gesture's counters: `_moveCount` and `_movesRaised` are the `move == k`
    /// identity for one drag, and a hover between drags is not part of it. Its
    /// evidence is the `IDLE` / `IDLE-DUP` trace rows (SB_TRACE_POINTER=1).
    /// </summary>
    private void ForwardIdleMove(PointerRoutedEventArgs e)
    {
        var pp = e.GetCurrentPoint(Canvas);
        if (_lastIdleFrameId.HasValue
            && pp.FrameId == _lastIdleFrameId.Value
            && pp.Timestamp == _lastIdleTimestamp
            && pp.Position.X == _lastIdlePosX
            && pp.Position.Y == _lastIdlePosY)
        {
            TracePointer("IDLE-DUP", e);
            return;
        }
        _lastIdleFrameId = pp.FrameId;
        _lastIdleTimestamp = pp.Timestamp;
        _lastIdlePosX = pp.Position.X;
        _lastIdlePosY = pp.Position.Y;
        TracePointer("IDLE", e);
        var (x, y) = Physical(e);
        _canvas.Pointer(JasCore.PointerMove, x, y, Mods(e));
    }

    private void OnPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (_rightPress)
        {
            _rightPress = false;
            e.Handled = true;
            (sender as UIElement)?.ReleasePointerCapture(e.Pointer);
            var at = e.GetCurrentPoint(Canvas).Position;
            if (at.X >= 0 && at.Y >= 0 && at.X <= Canvas.ActualWidth && at.Y <= Canvas.ActualHeight) { OpenDrawingMenu(at); }
            return;
        }
        var (x, y) = Physical(e);
        EndGesture(x, y, Mods(e), "REAL");
        if (sender is UIElement el) { el.ReleasePointerCapture(e.Pointer); }
        e.Handled = true;
    }

    /// <summary>
    /// G11 step 3 (jas sections 756, 758): WinUI raises `DoubleTapped` on the
    /// second press, inside its gesture, so `DoubleClickGate` marks it and the
    /// release that closes the gesture sends the engine its double-click
    /// (`EndGesture`). Raised with no gesture open, it is sent at once, at the
    /// last point, and named by its own row, because no release row carries it.
    /// </summary>
    private void OnCanvasDoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (_doubleGate.OnDoubleTapped(_gestureOpen))
        {
            _canvas.Pointer(JasCore.PointerDoubleClick, _lastX, _lastY, 0);
            Report($"POINTER DOUBLE-AFTER-RELEASE at=({_lastX:F1},{_lastY:F1}) {_canvas.Tids()}");
        }
        e.Handled = true;
    }

    private void OnPointerCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        _rightPress = false;
        EndGesture(_lastX, _lastY, 0, "CAPTURE-LOST");
    }

    private void OnPointerCanceled(object sender, PointerRoutedEventArgs e)
    {
        _rightPress = false;
        EndGesture(_lastX, _lastY, 0, "CANCELED");
    }

    /// <summary>
    /// Close the gesture ONCE, whoever closes it.
    ///
    /// ⛔ IDEMPOTENT, AND THAT IS NOT DEFENSIVE CODING. `PointerCaptureLost`
    /// fires on EVERY normal release too -- `ReleasePointerCapture` raises it --
    /// so without the latch a clean drag would send two Releases to the core and
    /// the second would arrive with no gesture open. A closed gesture is a no-op
    /// here, and the row is written by whichever path actually closed it.
    /// </summary>
    private void EndGesture(double x, double y, uint mods, string kind)
    {
        if (!_gestureOpen) { return; }
        _gestureOpen = false;
        _releaseCount++;
        _canvas.Pointer(JasCore.PointerRelease, x, y, mods);
        // G11 step 3: a double marked on this gesture's press is sent AFTER its
        // release (the corpus's order), and before the report, so the probe
        // that follows reads the model the double left.
        var sendDouble = _doubleGate.TakeOnRelease(kind == "REAL");
        if (sendDouble) { _canvas.Pointer(JasCore.PointerDoubleClick, x, y, mods); }
        if (kind != "REAL")
        {
            Report($"POINTER CAPTURE-LOST reason={kind} id={_pointerId} device={_device} "
                 + $"hit={_hit} synthetic-release@=({x:F1},{y:F1}) {_canvas.Tids()}");
        }
        _canvas.PointerReport(new PointerReportCmd
        {
            Kind = kind == "REAL" ? "REAL" : "CAPTURE-LOST",
            PointerId = _pointerId,
            Device = _device,
            Hit = _hit,
            Press = _pressCount,
            Move = _moveCount,
            DupFrames = _dupFrames,
            MovesRaised = _movesRaised,
            Release = _releaseCount,
            Double = sendDouble ? 1 : 0,
            PressX = _pressX,
            PressY = _pressY,
            ReleaseX = x,
            ReleaseY = y,
        });
    }

    /// <summary>
    /// DIPs in, PHYSICAL PIXELS out, and the multiply never gets a matching
    /// divide on this side.
    ///
    /// `GetCurrentPoint(Canvas).Position` is in DIPs relative to the panel. The
    /// core takes PHYSICAL pixels (`ffi_pointer.rs:127`) and divides by the scale
    /// it was told (`:143`), so the shell multiplies and reports the scale with
    /// `jas_set_dpi_scale`. Under jas#16 -- the buffer is sized in DIPs and the
    /// compositor upscales -- the multiply-then-divide is an identity on the
    /// document coordinates, WHICH IS THE POINT: the same code is right before
    /// and after #16 lands, and the divide never lives in C#.
    /// </summary>
    private (double X, double Y) Physical(PointerRoutedEventArgs e)
    {
        // `PointerWire.Snap`: WinRT's Point is float32, and a whole pixel must
        // reach the core as one (the noise moved an E2E drag off the spec).
        var p = e.GetCurrentPoint(this.Canvas).Position;
        return (PointerWire.Snap(p.X * this.Canvas.CompositionScaleX), PointerWire.Snap(p.Y * this.Canvas.CompositionScaleY));
    }

    /// <summary>
    /// Enter in the open dialog. The ENGINE says whether it presses the default
    /// button (`dialog_key`), and is asked after the word that the Enter entered:
    /// both stand in one queue, in that order. `held`: repeated because it is held.
    /// </summary>
    private void DialogEnter(bool held)
    {
        var mods = KeyMods();
        _canvas.DialogEnter(KeyWire.Request("Enter", (mods & JasCore.ModShift) != 0, (mods & JasCore.ModAlt) != 0,
                                            (mods & JasCore.ModCmd) != 0, held: held)!);
    }

    /// <summary>
    /// W5-3b: the four NAMED keys go to the core as their control codes; the core
    /// routes them to the active tool (Escape cancels a marquee). A key typed into
    /// a text field is that field's, as on the web (`keyboard.rs`). The core's
    /// answer arrives on the render thread, so the event is not marked handled
    /// here and XAML's own handling proceeds, except for a Ctrl+letter chord,
    /// which the engine resolves and the menu's accelerator must not repeat.
    /// </summary>
    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        // Alt that goes down in the middle of a drag belongs to the drag.
        if (e.Key == Windows.System.VirtualKey.Menu && !e.KeyStatus.WasKeyDown) { _altUsed = _gestureOpen; }
        // S2: while a dialog is shown, no key reaches the document. Escape
        // dismisses it (`jas_dialog_dismiss`), from a dialog text box too, and an
        // Enter that the focused control has no use of its own for presses the
        // default button (SCHEMA.md, "Keys While a Dialog Is Open").
        if (DialogShown)
        {
            if (e.Key == Windows.System.VirtualKey.Escape && KeyMods() == 0 && !e.KeyStatus.WasKeyDown)
            {
                e.Handled = true;
                _canvas.DialogDismiss("escape");
            }
            if (e.Key == Windows.System.VirtualKey.Enter)
            {
                e.Handled = true;
                DialogEnter(e.KeyStatus.WasKeyDown);
            }
            // A chord that the focused field had no use for would run the menu's line behind the dialog.
            if ((KeyMods() & JasCore.ModCmd) != 0 && !TypesACharacter(e)) { e.Handled = true; }
            return;
        }
        // Escape ends a drag of rows, wherever the keyboard is.
        if (e.Key == Windows.System.VirtualKey.Escape && DrawnViews().Any(v => v.CancelRowDrag())) { e.Handled = true; return; }
        if (!DocumentShown || KeptByFocus(e.OriginalSource, (int)e.Key)) { return; }
        // AltGr is Ctrl and Alt to Windows: a character that it gives is typed, and no chord.
        if (KeyWire.TypedMods(KeyMods()) != KeyMods() && TypesACharacter(e)) { return; }
        if (!e.KeyStatus.WasKeyDown && HeldName(e, sender) is { } held) { _canvas.KeyHeld(held, true, KeyMods()); }
        uint code = e.Key switch
        {
            Windows.System.VirtualKey.Escape => JasCore.KeyEscape,
            Windows.System.VirtualKey.Enter => JasCore.KeyEnter,
            Windows.System.VirtualKey.Delete => JasCore.KeyDelete,
            Windows.System.VirtualKey.Back => JasCore.KeyBackspace,
            // The caret keys (the Type tool's #596 gaps). Tab is WinUI's focus
            // key, so it is the engine's only from the canvas's own focus
            // (`KeyWire.TakesTab`), and then it is kept from the traversal.
            Windows.System.VirtualKey.Tab when KeyWire.TakesTab(ReferenceEquals(e.OriginalSource, CanvasFocus))
                => JasCore.KeyTab,
            Windows.System.VirtualKey.Up => JasCore.KeyArrowUp,
            Windows.System.VirtualKey.Down => JasCore.KeyArrowDown,
            Windows.System.VirtualKey.Left => JasCore.KeyArrowLeft,
            Windows.System.VirtualKey.Right => JasCore.KeyArrowRight,
            Windows.System.VirtualKey.F2 => JasCore.KeyF2,
            Windows.System.VirtualKey.Home => JasCore.KeyHome,
            Windows.System.VirtualKey.End => JasCore.KeyEnd,
            _ => 0,
        };
        // A Tab left unhandled moves focus off the canvas, out of a text session.
        if (code == JasCore.KeyTab) { e.Handled = true; }
        var mods = KeyMods();
        // W5-3d, his "Ctrl-Z is not working": a COMMAND chord's character never
        // reaches `OnCharacterReceived` as a letter (Ctrl+Z arrives there as the
        // control character 0x1A, which it skips), so a Ctrl+letter is sent from
        // HERE, as the lowercase letter with MOD_CMD. The core acts on undo and
        // redo and leaves every other chord to the menu (`{"key"}` dispatch, jas §314).
        if (code == 0 && (mods & JasCore.ModCmd) != 0
            && e.Key >= Windows.System.VirtualKey.A && e.Key <= Windows.System.VirtualKey.Z)
        {
            code = (uint)'a' + (uint)(e.Key - Windows.System.VirtualKey.A);
            // jas §364: the ENGINE resolves this chord (`shortcuts.yaml` binds
            // every Ctrl+letter the menu shows), so the menu item's accelerator
            // must not run it a second time. Measured before this line: one
            // Ctrl+V pasted twice, by `{"key"}` and by `menu_paste`. The engine
            // RUNS only undo, redo and the clipboard verbs (W5-3c); any other
            // chord comes back `KeyUnhandled` naming its menu action, which
            // `InvokeByKey` runs (flask §556 finding H: until then Ctrl+A, G, S,
            // O, N, P and Q did nothing by key). With no document shown a chord
            // stays the accelerator's.
            e.Handled = true;
        }
        // The 10-30 sitting, finding 2: Ctrl+= and Ctrl+- (Zoom In, Zoom Out) take
        // the same route. They cannot be menu accelerators (one on VK_OEM_PLUS or
        // VK_OEM_MINUS left the View menu opening with zero items), so the engine
        // resolves `=`/`-` with MOD_CMD and InvokeByKey runs the item it names. The
        // digits too: an accelerator asks nobody whether a text is being typed.
        if (code == 0 && (mods & JasCore.ModCmd) != 0
            && ShortcutWire.ChordChar((int)e.Key) is { } chordChar)
        {
            code = (uint)chordChar;
            e.Handled = true;
        }
        // jas §644/#753: a key the focused PANEL binds (its `keyboard:` rows: the
        // tree's arrows, F2, Enter, Escape, Delete, Backspace) and every command
        // chord (row 119) go to the panel door, and are kept from XAML's own
        // focus navigation. A named key the panel does not bind comes back
        // `UnboundPanelKey` and is re-sent to the document (`Canvas.ApplyKey`);
        // a chord it does not bind runs on the door's menubar route (Ctrl+Z
        // undoes). Any other key is unchanged.
        if (code != 0 && PanelKeyTarget(e.OriginalSource as DependencyObject) is { } panel
            && PanelKeys.Forwards(code, (mods & JasCore.ModCmd) != 0))
        {
            e.Handled = true;
            _canvas.Key(code, mods, panel);
            return;
        }
        if (code == JasCore.KeyF2) { return; }
        // flask §1150 (jas §1147): a caret key is the document's only from the
        // app's own surface (the canvas's focus, or the root with nothing
        // focused); a focused control keeps it, unhandled, as on the web.
        if (!KeyWire.CaretToDocument(code, ReferenceEquals(e.OriginalSource, CanvasFocus),
                                     ReferenceEquals(e.OriginalSource, sender))) { return; }
        if (code != 0) { _canvas.Key(code, mods); }
    }

    /// <summary>A key that counts while it is held went up, wherever the focus is by now.</summary>
    private void OnKeyUp(object sender, KeyRoutedEventArgs e)
    {
        if (KeyWire.HeldName((int)e.Key, onSurface: true) is { } held) { _canvas.KeyHeld(held, false, KeyMods()); }
    }

    /// <summary>
    /// Alt alone opens the menu's letters (Alt, E, L runs Edit > Paste Preserving
    /// Layers). Alt held for a drag or the wheel must not: the next letter would
    /// run a menu line instead of taking a tool. WinUI keeps Alt's going up for
    /// itself then, so the engine is told here that the key is up.
    /// </summary>
    private void OnMenuLettersChanged()
    {
        var on = AccessKeyManager.IsDisplayModeEnabled;
        Report($"MENU LETTERS on={(on ? "true" : "false")} alt-used={(_altUsed ? "true" : "false")}");
        if ((KeyMods() & JasCore.ModAlt) == 0) { _canvas.KeyHeld("Alt", false, KeyMods()); }
        if (on && _altUsed) { DispatcherQueue.TryEnqueue(LeaveMenuLetters); }
    }

    private static void LeaveMenuLetters()
    {
        if (AccessKeyManager.IsDisplayModeEnabled) { AccessKeyManager.ExitDisplayMode(); }
    }

    private static bool KeptByFocus(object focused, int key) => KeyWire.KeptBy(
        focused is TextBox ? KeyWire.Focused.Field
        : focused is ComboBox or ComboBoxItem or Slider or RadioButton ? KeyWire.Focused.Chooser
        : focused is Microsoft.UI.Xaml.Controls.Primitives.ButtonBase ? KeyWire.Focused.Button : KeyWire.Focused.Other,
        key, (KeyMods() & JasCore.ModCmd) != 0, (KeyMods() & JasCore.ModShift) != 0);

    /// <summary>Whether this key, with what is held, gives a character on this keyboard.</summary>
    private static unsafe bool TypesACharacter(KeyRoutedEventArgs e)
    {
        const uint LeaveTheKeyboardAsItIs = 4;
        var keys = stackalloc byte[256];
        var text = stackalloc char[8];
        if (!GetKeyboardState(keys)) { return false; }
        var got = ToUnicodeEx((uint)e.Key, e.KeyStatus.ScanCode, keys, text, 8, LeaveTheKeyboardAsItIs, GetKeyboardLayout(0));
        return KeyWire.IsTyped(got, text[0]);
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern unsafe bool GetKeyboardState(byte* keys);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern IntPtr GetKeyboardLayout(uint thread);
    [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern unsafe int ToUnicodeEx(uint key, uint scan, byte* keys, char* text, int room, uint flags, IntPtr layout);

    private string? HeldName(KeyRoutedEventArgs e, object root) =>
        KeyWire.HeldName((int)e.Key, ReferenceEquals(e.OriginalSource, CanvasFocus) || ReferenceEquals(e.OriginalSource, root));

    /// <summary>
    /// flask §1146 (spec #1241): the engine left a canvas Tab unhandled (no tool
    /// captures the keyboard), so it goes on as WinUI's own focus traversal from
    /// the canvas: the next control in the window's focus order, or with Shift
    /// the previous one. `OnKeyDown` had to keep the key from XAML while the
    /// engine decided, so the move happens here, on its answer. Only while the
    /// canvas still holds focus: a click that moved focus meanwhile stands.
    /// The row is the witness: only a Tab that reached here writes it.
    /// </summary>
    private void OnTabLeftCanvas(bool previous)
    {
        if (Content?.XamlRoot is not { } root) { return; }
        var onCanvas = ReferenceEquals(FocusManager.GetFocusedElement(root), CanvasFocus);
        var moved = onCanvas && FocusManager.TryMoveFocus(
            previous ? FocusNavigationDirection.Previous : FocusNavigationDirection.Next,
            new FindNextElementOptions { SearchRoot = root.Content });
        Report($"FOCUS LEFT CANVAS key=Tab dir={(previous ? "previous" : "next")} "
             + $"on-canvas={(onCanvas ? "true" : "false")} moved={(moved ? "true" : "false")}");
    }

    /// <summary>
    /// jas §644: the content id of the panel a focused element sits in (an
    /// ancestor `PanelHost` names it, `*_panel_content`), or null outside one.
    /// </summary>
    private static string? PanelKeyTarget(DependencyObject? from)
    {
        for (var node = from; node is not null; node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
        {
            var id = Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(node);
            if (PanelKeys.IsPanelHost(id)) { return id; }
        }
        return null;
    }

    /// <summary>
    /// W5-3b: a CHARACTER goes to the core as the character it is ('p', 'V', '='),
    /// never a virtual-key number; the core resolves it against shortcuts.yaml.
    /// Control characters are skipped: Escape, Enter and Backspace also arrive
    /// here as 0x1B / 0x0D / 0x08, and `OnKeyDown` has already sent them.
    /// </summary>
    private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        if (DialogShown || !DocumentShown || e.OriginalSource is TextBox || KeptByFocus(e.OriginalSource, e.Character)) { return; }
        if (KeyWire.Joined(ref _firstHalf, e.Character) is not uint c || c < 0x20 || c == 0x7F) { return; }
        _canvas.Key(c, KeyWire.TypedMods(KeyMods()), repeat: e.KeyStatus.WasKeyDown);
    }

    /// <summary>The first half of a character that comes in two (<see cref="KeyWire.Joined"/>).</summary>
    private char _firstHalf;

    /// <summary>Shift/Alt/Ctrl as `MOD_*` for a key, read from the keyboard state.</summary>
    private static uint KeyMods()
    {
        uint m = 0;
        if (IsKeyDown(Windows.System.VirtualKey.Shift)) { m |= JasCore.ModShift; }
        if (IsKeyDown(Windows.System.VirtualKey.Menu)) { m |= JasCore.ModAlt; }
        if (IsKeyDown(Windows.System.VirtualKey.Control)) { m |= JasCore.ModCmd; }
        return m;
    }

    /// <summary>
    /// Shift -> MOD_SHIFT, Menu -> MOD_ALT. The bit values are ABI
    /// (`ffi_pointer.rs:30-35`); this MIRRORS them and never renumbers.
    /// </summary>
    private static uint Mods(PointerRoutedEventArgs e)
    {
        uint m = 0;
        var k = e.KeyModifiers;
        if ((k & Windows.System.VirtualKeyModifiers.Shift) != 0) { m |= JasCore.ModShift; }
        if ((k & Windows.System.VirtualKeyModifiers.Menu) != 0) { m |= JasCore.ModAlt; }
        return m;
    }

    /// <summary>
    /// The scale moved (a DPI change, or the window dragged to another panel),
    /// so BOTH halves of the scale chain move with it: the core is told the new
    /// scale, and the surface is re-derived in physical pixels from the SAME
    /// DIP size the panel still has.
    ///
    /// ⚠️ THE SECOND HALF IS THE ONE THAT WAS MISSING. `SizeChanged` does not
    /// fire when only the scale changes -- the panel's DIP size is unchanged --
    /// so a shell that only forwarded the scale would keep a surface sized for
    /// the old rasterisation and report it as current. It is routed through
    /// <c>Canvas.Resize</c>, which decides again, so a zero cannot enter here by
    /// a door `SizeChanged` does not open.
    /// </summary>
    private void OnCompositionScaleChanged(SwapChainPanel sender, object args)
    {
        _canvas.SetDpiScale(sender.CompositionScaleX);
        if (!_started || !_canvas.HasSurface) { return; }

        var scaleX = sender.CompositionScaleX <= 0 ? 1f : sender.CompositionScaleX;
        var scaleY = sender.CompositionScaleY <= 0 ? 1f : sender.CompositionScaleY;
        var w = (uint)(sender.ActualWidth * scaleX);
        var h = (uint)(sender.ActualHeight * scaleY);
        if (w == _canvas.Width && h == _canvas.Height) { return; }

        // SB_SIZE pins the surface; the same mutual exclusion the resize path
        // states applies here, and for the same reason.
        if (!string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable("SB_SIZE"))) { return; }

        Report($"SCALE CHANGED composition-scale={scaleX:0.###}x{scaleY:0.###} "
             + $"client-dips={sender.ActualWidth:F0}x{sender.ActualHeight:F0} "
             + $"surface-request={w}x{h} {_canvas.Tids()}");
        _canvas.Resize(w, h, "SCALE");
    }

    /// <summary>
    /// ⭐ THE STARTUP RECEIPT, AND ITS POINT IS THAT THE HARNESS CAN ASSERT THE
    /// MANIFEST RATHER THAN INFER IT.
    ///
    /// The first run on the box diagnosed DPI-unawareness from a RATIO --
    /// `client-width / surface-width = 2856/1904 = 1.5` across two receipts
    /// written by two different programs. That reading was right, and it is the
    /// wrong kind of evidence to have to reconstruct: the app's own `scale=1`
    /// was TRUE from inside its virtualised view, so nothing in its log could
    /// contradict it. This row asks the OS what awareness it actually gave this
    /// window and what DPI it actually reports for it, so a manifest that failed
    /// to take effect says so in one field instead of being deduced from two
    /// numbers a page apart.
    ///
    /// ⚠️ `GetAwarenessFromDpiAwarenessContext` CANNOT DISTINGUISH PerMonitorV2
    /// FROM PerMonitor(v1): both answer `DPI_AWARENESS_PER_MONITOR_AWARE`. The
    /// pair to assert is therefore that field TOGETHER WITH
    /// `dpi-for-window`, which reads 96 for a virtualised window and the panel's
    /// real DPI (144 at 150%) for an aware one.
    /// </summary>
    private void ReportStartup(uint surfaceW, uint surfaceH)
    {
        var awareness = "UNKNOWN";
        var dpi = "n/a";
        try
        {
            var hwnd = (HWND)Microsoft.UI.Win32Interop.GetWindowFromWindowId(AppWindow.Id);
            awareness = PInvoke.GetAwarenessFromDpiAwarenessContext(
                PInvoke.GetWindowDpiAwarenessContext(hwnd)).ToString();
            dpi = PInvoke.GetDpiForWindow(hwnd).ToString();
        }
        catch (Exception ex)
        {
            // NAMED, never silent: a row that omitted the field would read
            // exactly like a build whose manifest was never applied.
            awareness = $"UNREADABLE({ex.GetType().Name})";
        }

        Report($"STARTUP dpi-awareness={awareness} dpi-for-window={dpi} "
             + $"composition-scale={this.Canvas.CompositionScaleX:0.###}x"
             + $"{this.Canvas.CompositionScaleY:0.###} "
             + $"client-dips={this.Canvas.ActualWidth:F0}x{this.Canvas.ActualHeight:F0} "
             + $"surface-request={surfaceW}x{surfaceH} {_canvas.Tids()}");
    }

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        Report("WINDOW CLOSED");
        _canvas.Quit();
        _canvas.Dispose();
    }

    // =======================================================================
    // THE SURFACE — every dimension through SurfacePolicy.Decide
    // =======================================================================

    /// <summary>
    /// ⭐ F-6's REPAIR AT THE REAL LINK. Three `Math.Max(..., 1)` sites became one
    /// pure decision with three answers, and the answer is on the receipt.
    ///
    /// The handler decides FIRST so it can name the policy SOURCE
    /// (`policy=EVENT` -- this came through the window manager, not through a
    /// probe). `Canvas.Resize` decides again because it is the only door to
    /// `ResizeBuffers`; `Decide` is pure, so the second reading cannot disagree
    /// with the first.
    /// </summary>
    private void OnCanvasSizeChanged(object sender, SizeChangedEventArgs e)
    {
        // ⭐ DIPs IN, PHYSICAL PIXELS OUT, AND THE MULTIPLY IS THE OTHER HALF OF
        // THE MANIFEST. `e.NewSize` is XAML's, so it is DIPs whatever the
        // display does; `CompositionScaleX/Y` is what the compositor will
        // rasterise those DIPs at. Sized in DIPs the swapchain would be 1904 px
        // wide behind a panel occupying 2856 device pixels and the compositor
        // would upscale it -- and the pointer path, which multiplies by the same
        // scale (see `Physical`), would then address a surface 1.5x larger than
        // the one that exists.
        //
        // Before the manifest this multiply was an identity (an unaware process
        // is told its scale is 1) and the defect was invisible for that reason;
        // it is the manifest that makes the scale real, so the two land in one
        // change and not in two.
        var scaleX = this.Canvas.CompositionScaleX <= 0 ? 1f : this.Canvas.CompositionScaleX;
        var scaleY = this.Canvas.CompositionScaleY <= 0 ? 1f : this.Canvas.CompositionScaleY;
        var w = (uint)(e.NewSize.Width * scaleX);
        var h = (uint)(e.NewSize.Height * scaleY);
        var decision = SurfacePolicy.Decide(w, h, _canvas.HasSurface);

        // The squeeze's answer, WHATEVER IT IS, before any early return below
        // can swallow it. A refusal, a deferral and an accept are three
        // different findings about the window manager and all three used to
        // leave the same silence.
        if (_squeezePending) { ReportSqueezeDelivered($"{w}x{h}", decision.ToString()); }

        if (decision == Decision.Refuse)
        {
            // THE SWAPCHAIN IS NOT TOUCHED AND THE LAST GOOD SURFACE STANDS. The
            // clamp this replaced said `resized to 1184x1` and reported success.
            StatusLine.Text = $"REFUSED {w}x{h} - surface stays {_canvas.Width}x{_canvas.Height}";
            Report($"RESIZE REFUSED {w}x{h} — surface stays {_canvas.Width}x{_canvas.Height} "
                 + $"policy=EVENT {_canvas.Tids()}");
            return;
        }
        if (decision == Decision.Defer)
        {
            // Before Attach a zero is normal and refusing would brick startup.
            Report($"RESIZE DEFERRED {w}x{h} — no surface yet policy=DEFER {_canvas.Tids()}");
            return;
        }

        if (!_started)
        {
            StartFirstLayout(w, h);
            return;
        }

        // ⚠️ SB_SIZE AND A RESIZE ARE MUTUALLY EXCLUSIVE, and this is the one
        // decision the merge had to make rather than inherit. SB_SIZE exists to
        // pin the swapchain at a stated physical size so a number can be
        // attributed to it; a later resize moves the surface out from under that
        // pin. Honouring both would produce a run LABELLED with the forced size
        // and MEASURED at another. So the pin wins and the resize is REFUSED BY
        // NAME rather than silently ignored.
        if (!string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable("SB_SIZE")))
        {
            Report($"RUSTFAIL SB_SIZE pins the surface; a resize to {w}x{h} would "
                 + "measure a size the run is not labelled with. Use one or the other.");
            StatusLine.Text = "FAILED - SB_SIZE and SB_RESIZE are mutually exclusive";
            return;
        }

        _canvas.Resize(w, h, "EVENT");
    }

    /// <summary>
    /// First layout: bind the core, build the surface on the render thread, and
    /// enqueue the scene. NOTHING here paints, and nothing here waits.
    /// </summary>
    private void StartFirstLayout(uint w, uint h)
    {
        _started = true;
        try
        {
            // SB_TOOL=<index> PICKS A TOOL FROM THE CORE'S LIST (`jas_tool_count`,
            // `TOOL_IDS` in ffi_pointer.rs). W5-2 lifted the refusal of every tool
            // but 0: idle motion is now forwarded (see `OnPointerMoved`), and the
            // core proves it safe for all of them
            // (`an_unpressed_move_changes_no_tools_document`). ⚠️ KEYS AND
            // DOUBLE-CLICK ARE STILL NOT FORWARDED (W5-3), so a tool that commits
            // on Enter or a double-click cannot commit that way here.
            // ⛔ A VALUE THAT IS NOT AN INDEX IS REFUSED BY NAME: a run that asked
            // for a tool and silently got selection would report a gesture the
            // tool never saw.
            // SB_TOOL is resolved AFTER `JasCore.Bind()` below: it calls the core,
            // and before Bind the DLL is not found (every SB_TOOL run died so, 10-10
            // to 10-11, unseen until an input script named its tool).

            // SB_SIZE=WxH -- A MEASUREMENT INPUT, AND DELIBERATELY NOT THE FIX
            // for jas#16. `e.NewSize` is in DIPs; at 150% scaling a 3840x2160
            // display reports 2560x1440, so every surface this harness measured
            // was 3.60 Mpx. The real fix is the inverse matrix transform and it
            // is booked work. This is the narrower thing: an explicit size input
            // that sizes the SWAPCHAIN in physical pixels.
            var forced = Environment.GetEnvironmentVariable("SB_SIZE");
            if (!string.IsNullOrWhiteSpace(forced))
            {
                if (TryParseSize(forced, out var fw, out var fh) && fw > 0 && fh > 0)
                {
                    w = fw;
                    h = fh;
                }
                else
                {
                    // REFUSE LOUDLY. A malformed SB_SIZE that silently fell back
                    // to the DIP size would produce a run labelled 4K and
                    // measured at 3.6 Mpx -- the exact confusion this input
                    // exists to end, wearing the label of its own cure.
                    Report($"SBFAIL bad SB_SIZE '{forced}' (want WxH)");
                    StatusLine.Text = $"FAILED - bad SB_SIZE '{forced}'";
                    return;
                }
            }

            JasCore.Bind();

            // SB_TOOL is an index OR a tool name (an input script names its tool),
            // resolved against the core's own list (`ToolKnob.Resolve`), so no tool
            // list is copied into the shell.
            var tool = Environment.GetEnvironmentVariable("SB_TOOL");
            if (!string.IsNullOrWhiteSpace(tool))
            {
                var count = (int)JasCore.jas_tool_count();
                var names = new List<string>(count);
                for (var t = 0; t < count; t++)
                {
                    var ptr = JasCore.jas_tool_name((nuint)t, out var len);
                    names.Add(ptr == IntPtr.Zero ? "" : System.Runtime.InteropServices.Marshal.PtrToStringUTF8(ptr, (int)len));
                }
                var index = ToolKnob.Resolve(tool, names);
                if (index < 0)
                {
                    StatusLine.Text = $"FAILED - SB_TOOL='{tool}' is not a tool";
                    Report($"RUSTFAIL SB_TOOL='{tool}' is refused: not an index below the "
                         + $"core's {count} tool(s), nor one of their names");
                    return;
                }
                _canvas.ToolIndex = (nuint)index;
            }

            // `original`'s referent, RECORDED rather than recomputed later. It is
            // an AppWindow size (what SB_RESIZE sets), not a surface size (what
            // the hash is of) -- the two differ by the chrome and the status row,
            // which is why O1 compares at the OBSERVED surface and refuses a
            // mismatch instead of asserting the requested one.
            _originalSize = AppWindow.Size;

            // The startup receipt, written BEFORE the surface exists because
            // what it carries is a property of the process and the window, not
            // of the swapchain.
            ReportStartup(w, h);

            if (!_canvas.Attach(_ui, this.Canvas, w, h,
                                this.Canvas.CompositionScaleX, this.Canvas.CompositionScaleY))
            {
                _started = false;   // a DEFERRED first layout tries again next pass
                return;
            }

            // ⭐ AN EMPTY SB_SCENE RESOLVES TO `benchmark` IN A BUILD TREE (FREEZE
            // §1.2 / A8), and to `app` in an installed layout (`EffectiveScene`).
            // `RenderFrame` was what ran when the knob was unset, and the
            // committed 4K sweep never set it -- so every historical invocation
            // keeps its meaning, and the sweep now names the scene explicitly so
            // its receipts say what they ran. An unrecognised value is refused by
            // name on the render thread.
            var scene = EffectiveScene();

            // O1's walk hashes at every stop. Decided HERE, from the scene name,
            // rather than inside the walk: the walk is generic and the hashing
            // is one scene's requirement, and a walk that hashed for everybody
            // would put a hash row into every benchmark receipt on record.
            _hashEveryStep = string.Equals(scene, "retained", StringComparison.OrdinalIgnoreCase);

            _canvas.Scene(scene);

            // ⭐ THE PANE'S FIRST PANEL (W2b-3): `SB_PANEL` names it by content
            // id, and unset means Align. The id is not checked here: an id the
            // core does not hold is the core's refusal (`RUSTFAIL PANEL
            // REFUSED`, from the empty plan), never a guess made in C#.
            // ⛔ SET ON ANY OTHER SCENE IT IS REFUSED, NEVER IGNORED, for Q6's
            // reason below. The SAME predicate as `SB_PANEL_SYNTH` (whitespace
            // is unset).
            var firstPanel = PaneFirstPanelId;
            var panelKnob = Environment.GetEnvironmentVariable("SB_PANEL");
            if (!string.IsNullOrWhiteSpace(panelKnob))
            {
                if (_paneWanted) { firstPanel = panelKnob; }
                else
                {
                    Report($"RUSTFAIL PANEL FIRST REFUSED panel={PanelWire.RowValue(panelKnob)} -- SB_PANEL "
                         + $"needs SB_SCENE=app, the one scene that opens the pane; this run is '{scene}'");
                }
            }
            _paneFirstPanel = firstPanel;
            _dock._paneDrawnPanel = firstPanel;

            // AFTER the scene, so the app's own preload has landed and the plan
            // is read against the document a person will actually see. The
            // queue is ordered, so this is a sequence, not a race.
            if (_dockWanted)
            {
                _canvas.OpenDock(_dockName, PaneAvailW);
                // Row 312 (jas STATUS-flask 1076): the engine owns the dock's width.
                // Seed it with the width drawn now, so no plan moves at launch; from
                // here on the dock is drawn at the width each answer carries.
                if (!_freePanes)
                {
                    _canvas.LayoutOp(new LayoutOpCmd { Op = LayoutWire.ResizeDock(PaneHost.Width), Group = SplitterGroup, Via = "seed" });
                    AddDockSplitter();
                }
                // SB_DOCK_SWITCH=<key>:<content id>: one tab switch, queued after the
                // dock opens, exactly as a tab's click queues it.
                var sw = Environment.GetEnvironmentVariable("SB_DOCK_SWITCH");
                if (!string.IsNullOrWhiteSpace(sw))
                {
                    var at = sw.IndexOf(':');
                    if (at <= 0) { Report($"RUSTFAIL DOCK SWITCH REFUSED -- SB_DOCK_SWITCH='{sw}' is not <key>:<panel>"); }
                    else { _canvas.OpenPane(sw[..at].Trim(), sw[(at + 1)..].Trim(), PaneAvailW); }
                }
            }
            else if (_paneWanted) { _canvas.OpenPanel(firstPanel, PaneAvailW, "app"); }
            if (_toolbarWanted)
            {
                _canvas.OpenPane(SbWinUi.Canvas.ToolbarPaneKey, ToolbarPanelId, _freePanes ? FreeToolbarW : ToolbarAvailW);
                // SB_TOOLBAR_SYNTH=<widget>: one click on a toolbar control, queued
                // after the open, through the method a person's click reaches --
                // the toolbar's twin of SB_PANEL_SYNTH, so its routing is driven.
                var tbSynth = Environment.GetEnvironmentVariable("SB_TOOLBAR_SYNTH");
                if (!string.IsNullOrWhiteSpace(tbSynth))
                {
                    _canvas.PanelClick(new PanelClickCmd
                    {
                        PanelId = ToolbarPanelId, Widget = tbSynth.Trim(), Via = "synth:toolbar", Event = "click",
                    });
                }
            }
            if (_canvasStripWanted)
            {
                _canvas.OpenPane(SbWinUi.Canvas.CanvasPaneKey, CanvasPanelId, CanvasStripAvailW);
            }
            if (!_toolbarWanted
                && !string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable("SB_TOOLBAR_SYNTH")))
            {
                // Refused, never ignored: a toolbar click with no toolbar open.
                Report("RUSTFAIL TOOLBAR SYNTH REFUSED -- SB_TOOLBAR_SYNTH needs the toolbar open: SB_SCENE=app and SB_TOOLBAR not 0");
            }
            if (_canvasStripRefused)
            {
                Report($"RUSTFAIL CANVAS TABS REFUSED -- SB_CANVAS_TABS needs SB_SCENE=app, the one scene "
                     + $"that opens panes; this run is '{scene}'");
            }
            if (_toolbarRefused)
            {
                Report($"RUSTFAIL TOOLBAR REFUSED -- SB_TOOLBAR needs SB_SCENE=app, the one scene "
                     + $"that opens panes; this run is '{scene}'");
            }

            // ⭐ Q6's SYNTHETIC ARM (W2-6), queued AFTER the open so it runs on
            // the plan the pane is drawn from -- whichever panel is first. The
            // knob names a widget id; the render thread refuses by name one the
            // plan does not hold.
            // ⛔ SET ON ANY OTHER SCENE IT IS REFUSED, NEVER IGNORED: no other
            // scene opens the pane, and a knob accepted and ignored produces a
            // full green run of an experiment nobody asked for.
            // The SAME predicate as the knob's other readers (whitespace is unset).
            var synth = Environment.GetEnvironmentVariable("SB_PANEL_SYNTH");
            if (!string.IsNullOrWhiteSpace(synth))
            {
                if (_paneWanted) { _canvas.PanelSynth(firstPanel, synth); }
                else
                {
                    Report($"RUSTFAIL PANEL SYNTH REFUSED widget={synth} -- SB_PANEL_SYNTH needs "
                         + $"SB_SCENE=app, the one scene that opens the pane; this run is '{scene}'");
                }
            }

            QueueValueSynth(firstPanel, scene);
        }
        catch (Exception ex)
        {
            // Swallowing would leave a blank canvas and a cheerful status, which
            // is the vacuous-success shape this whole branch exists to refuse.
            StatusLine.Text = $"FAILED — {ex.GetType().Name}: {ex.Message}";
            Report($"RUSTFAIL {ex.GetType().Name}: {ex.Message}");
            // A window title holds one line; an interop failure needs the FRAME.
            try
            {
                File.WriteAllText(
                    Path.Combine(AppContext.BaseDirectory, "sb-error.txt"),
                    ex.ToString());
            }
            catch { /* diagnostics must never become the failure */ }
        }
    }

    /// <summary>
    /// Runs ONCE, on the UI thread, after the scene has finished on the render
    /// thread.
    ///
    /// ⛔ NOT AT THE END OF `StartFirstLayout`, AND THAT IS A RACE THIS DESIGN
    /// HAD TO ANSWER. `Attach` is now asynchronous: it starts a thread and
    /// enqueues. A probe fired straight after it would ask
    /// `SurfacePolicy.Decide(0, 0, hasSurface)` while `hasSurface` was still
    /// false and get DEFER -- the answer for a startup that has not happened yet,
    /// printed on a row about a surface that exists. O6's `policy=PROBE` control
    /// would then be measuring the race and not the policy.
    /// </summary>
    private void AfterScene()
    {
        if (_afterSceneDriven) { return; }
        _afterSceneDriven = true;
        MaybeProbeSurface();
        MaybeSqueeze();
        MaybeDriveResize();
    }

    /// <summary>
    /// `SB_SURFACE_PROBE=WxH` drives <c>SurfacePolicy.Decide</c> DIRECTLY.
    ///
    /// The POLICY FUNCTION's own control, and it is deliberately not a substitute
    /// for the real link: `SB_SQUEEZE` drives a genuine zero-height
    /// `SizeChanged` through the window manager (`policy=EVENT`), and this drives
    /// the same decision procedure with a value nobody had to squeeze a window to
    /// obtain (`policy=PROBE`). Two routes, one function. The ACCEPT arm is here
    /// too -- `SB_SURFACE_PROBE=1000x600` resizes -- because a refusal arm alone
    /// is satisfied by a function that refuses everything.
    /// </summary>
    private void MaybeProbeSurface()
    {
        var probe = Environment.GetEnvironmentVariable("SB_SURFACE_PROBE");
        if (string.IsNullOrWhiteSpace(probe)) { return; }
        if (!TryParseSize(probe, out var pw, out var ph))
        {
            Report($"RUSTFAIL SB_SURFACE_PROBE malformed: '{probe}' (want WxH)");
            return;
        }

        var decision = SurfacePolicy.Decide(pw, ph, _canvas.HasSurface);
        if (decision == Decision.Refuse)
        {
            Report($"RESIZE REFUSED {pw}x{ph} — surface stays {_canvas.Width}x{_canvas.Height} "
                 + $"policy=PROBE {_canvas.Tids()}");
            return;
        }
        if (decision == Decision.Defer)
        {
            Report($"RESIZE DEFERRED {pw}x{ph} — no surface yet policy=PROBE {_canvas.Tids()}");
            return;
        }
        Report($"RESIZE ACCEPTED {pw}x{ph} policy=PROBE {_canvas.Tids()}");
        _canvas.Resize(pw, ph, "PROBE");
    }

    /// <summary>
    /// `SB_SQUEEZE=1` -- 0x0 THROUGH THE REAL LINK (FREEZE O6 / A6, R6).
    ///
    /// The panel is the STAR ROW of a two-row grid, so squeezing the window to
    /// the status line's own height leaves the panel with nothing: `SizeChanged`
    /// then fires with height 0 through the window manager, which is the event
    /// the clamp used to swallow. `PreferredMinimumHeight = 1` is what lets the
    /// window get that small at all -- without it the manager stops at its own
    /// minimum and the experiment silently measures a window that never shrank.
    ///
    /// The presenter is grabbed by name and REFUSED by name if it is the wrong
    /// kind, rather than skipped: a squeeze that did not happen must not read as
    /// a squeeze that was accepted.
    /// </summary>
    private void MaybeSqueeze()
    {
        if (Environment.GetEnvironmentVariable("SB_SQUEEZE") != "1") { return; }
        if (AppWindow.Presenter is not Microsoft.UI.Windowing.OverlappedPresenter op)
        {
            Report("RUSTFAIL SB_SQUEEZE needs an OverlappedPresenter; this window has "
                 + $"{AppWindow.Presenter.Kind}");
            return;
        }
        op.PreferredMinimumHeight = 1;
        var target = (int)Math.Ceiling(
            StatusLine.ActualHeight + StatusLine.Margin.Top + StatusLine.Margin.Bottom);

        // READ BACK, NOT ASSUMED. `PreferredMinimumHeight` is a PREFERENCE: the
        // window manager enforces its own floor for a window with a caption, and
        // whether it honours 1 is precisely the question O6.1 could not answer
        // from the log. So the value the presenter reports after the write goes
        // on the receipt beside the height that was actually delivered.
        _squeezeMinHeight = $"{op.PreferredMinimumHeight}";
        _squeezeRequestedHeight = target;
        _squeezePending = true;

        Report($"SQUEEZE requesting window height {target} (status row) from {AppWindow.Size.Height} "
             + $"min-height policy={_squeezeMinHeight} {_canvas.Tids()}");
        _ui.TryEnqueue(() =>
        {
            try
            {
                AppWindow.Resize(new SizeInt32(AppWindow.Size.Width, target));
            }
            catch (Exception ex)
            {
                Report($"RUSTFAIL squeeze request {ex.GetType().Name}: {ex.Message}");
                ReportSqueezeDelivered("THREW", "NONE");
                return;
            }
            ArmSqueezeDeadline();
        });
    }

    /// <summary>
    /// ⛔ A ROW IN EVERY OUTCOME, INCLUDING SILENCE. If the window manager never
    /// delivers a `SizeChanged` at all, the absence is the finding -- and an
    /// absence cannot be read out of a log. So the request arms a bounded
    /// deadline, and the row it writes is DISTINCT from every row a delivered
    /// `SizeChanged` can write (`delivered NONE`).
    ///
    /// One shot, and it is held in a field so it cannot be collected before it
    /// fires.
    /// </summary>
    private void ArmSqueezeDeadline()
    {
        var timer = _ui.CreateTimer();
        _squeezeTimer = timer;
        timer.Interval = TimeSpan.FromMilliseconds(SqueezeDeadlineMs);
        timer.IsRepeating = false;
        timer.Tick += (s, e) =>
        {
            timer.Stop();
            if (!_squeezePending) { return; }
            ReportSqueezeDelivered("NONE", "NONE");
        };
        timer.Start();
    }

    /// <summary>
    /// The squeeze's answer, written ONCE. `delivered` is the client size the
    /// panel was actually given in PHYSICAL pixels (or `NONE` when nothing
    /// arrived); `policy` is what <see cref="SurfacePolicy.Decide"/> answered
    /// about it.
    ///
    /// ⚠️ IT IS A RECEIPT, NOT A VERDICT. If a zero client height turns out to
    /// be unreachable through an `OverlappedPresenter` -- the window manager's
    /// own minimum for a captioned window standing above
    /// `PreferredMinimumHeight` -- then O6.1's REFUSED row is unproducible by
    /// this route and the delivered height is what says so. The policy is NOT
    /// relaxed to make the assertion pass; a `Decide` that refused a height the
    /// window manager never sent would be an oracle agreeing with itself.
    /// </summary>
    private void ReportSqueezeDelivered(string delivered, string policy)
    {
        if (!_squeezePending) { return; }
        _squeezePending = false;
        // The deadline has done its job either way; a timer left running would
        // fire into a flag that is already false and read as a second answer.
        _squeezeTimer?.Stop();
        // The verdict prefix: on an `o6` squeeze run this receipt is the LAST
        // row of the run, so it is what the window title carries and what the
        // session-1 oracle reads (see Canvas.PaintAndHash). RUSTOK is about the
        // RECEIPT having been written, not about the squeeze having landed --
        // `delivered NONE` is a legitimate outcome and O6.1 is what prices it.
        Report($"RUSTOK SQUEEZE delivered {delivered} (requested height {_squeezeRequestedHeight}; "
             + $"min-height policy={_squeezeMinHeight}) policy={policy} {_canvas.Tids()}");
    }

    /// <summary>
    /// `SB_RESIZE=1000x600,original` -- A LIST, and `original` is a SENTINEL.
    ///
    /// ⛔ WHY A LIST AT ALL (FREEZE O1 / A12). O1 needs the surface to go AWAY and
    /// COME BACK so the retained document can be proven identical across the
    /// round trip. One size cannot express that. And `original` cannot be written
    /// as a literal by the harness, because `SB_RESIZE` sets a WINDOW size
    /// (`AppWindow.Resize`) while the hash is of the SURFACE (client DIPs): a
    /// window size fed back returns a SMALLER surface, so `H0 == H2` could not be
    /// produced as v1 wrote it. The sentinel resolves to the AppWindow size
    /// RECORDED at first layout.
    ///
    /// STEPPED BY RECEIPT, NOT BY SLEEP: each step is posted when the previous
    /// one has actually landed on the render thread (`SurfaceSettled`). A sleep
    /// would measure the sleep, and a sleep that was too short would compare two
    /// surfaces while one of them was mid-flight.
    ///
    /// Posted through the dispatcher rather than called inline: the first
    /// SizeChanged may still be on the stack, and resizing from inside a layout
    /// pass is how a reentrancy fault gets blamed on the graphics code. A
    /// malformed value REFUSES LOUDLY instead of falling back to no resize.
    /// </summary>
    private void MaybeDriveResize()
    {
        if (_resizeSteps.Count > 0) { DriveNextResize(); return; }

        var spec = Environment.GetEnvironmentVariable("SB_RESIZE");
        if (string.IsNullOrWhiteSpace(spec)) { return; }

        var steps = new List<string>();
        foreach (var raw in spec.Split(','))
        {
            var token = raw.Trim();
            if (token.Length == 0) { continue; }
            if (string.Equals(token, "original", StringComparison.OrdinalIgnoreCase))
            {
                steps.Add("original");
                continue;
            }
            if (!TryParseSize(token, out var rw, out var rh) || rw < 1 || rh < 1)
            {
                StatusLine.Text = $"FAILED — SB_RESIZE malformed: '{spec}' (want WxH[,WxH|original]...)";
                Report($"RUSTFAIL SB_RESIZE malformed at '{token}' in '{spec}' "
                     + "(want WxH, or the sentinel 'original', comma-separated)");
                return;
            }
            steps.Add(token);
        }
        if (steps.Count == 0)
        {
            Report($"RUSTFAIL SB_RESIZE '{spec}' names no steps");
            return;
        }

        _resizeSteps = steps;
        _resizeStep = 0;
        DriveNextResize();
    }

    /// <summary>
    /// A surface settled. Under `SB_SCENE=retained` that is not the end of a
    /// step -- the hash is.
    ///
    /// ⛔ THE STEP IS NOT ADVANCED FROM HERE UNDER `retained`, AND THAT IS A
    /// RACE THIS DESIGN HAD TO ANSWER. Posting the next `AppWindow.Resize` the
    /// moment the previous one settles lets the hash command and the next
    /// resize be drained in ONE batch -- and a batch paints once. The row would
    /// then carry the OLD step's label over the NEW step's pixels: a hash that
    /// looks perfectly well-formed and describes the wrong surface, which is the
    /// one failure O1 could not detect from its own rows.
    /// </summary>
    private void OnSurfaceSettled()
    {
        if (!_hashEveryStep || _resizeStep == 0)
        {
            DriveNextResize();
            return;
        }

        // The LABEL names the stop, not the ordinal, because the harness asserts
        // by name: `A'` is the return to `original` (O1's H2) and `H<i>` is the
        // i-th away size (H1). A list with more stops keeps numbering.
        var token = _resizeSteps[_resizeStep - 1];
        var label = string.Equals(token, "original", StringComparison.OrdinalIgnoreCase)
            ? "A'"
            : $"H{_resizeStep}";
        _awaitingStepHash = true;
        _canvas.Hash(label);
    }

    /// <summary>A hash row landed. Only a STEP's hash owes the next step.</summary>
    private void OnHashTaken()
    {
        if (!_awaitingStepHash) { return; }
        _awaitingStepHash = false;
        DriveNextResize();
    }

    private void DriveNextResize()
    {
        if (_resizeStep >= _resizeSteps.Count) { return; }
        var token = _resizeSteps[_resizeStep];
        _resizeStep++;

        SizeInt32 target;
        if (string.Equals(token, "original", StringComparison.OrdinalIgnoreCase))
        {
            target = _originalSize;
        }
        else if (TryParseSize(token, out var rw, out var rh))
        {
            target = new SizeInt32((int)rw, (int)rh);
        }
        else
        {
            Report($"RUSTFAIL SB_RESIZE step '{token}' did not parse on its second reading");
            return;
        }

        Report($"RESIZE STEP {_resizeStep}/{_resizeSteps.Count} '{token}' -> window "
             + $"{target.Width}x{target.Height} {_canvas.Tids()}");
        _ui.TryEnqueue(() =>
        {
            try
            {
                AppWindow.Resize(target);
            }
            catch (Exception ex)
            {
                StatusLine.Text = $"FAILED — resize request threw {ex.GetType().Name}";
                Report($"RUSTFAIL resize request {ex.GetType().Name}: {ex.Message}");
            }
        });
    }

    /// <summary>
    /// `WxH` -> two unsigned numbers. ZERO IS A LEGAL PARSE and that is the
    /// point: `SB_SURFACE_PROBE=0x0` must reach <c>SurfacePolicy.Decide</c> to be
    /// refused BY THE POLICY, not rejected by the parser and reported as a typo.
    /// Callers that need a positive size say so themselves.
    /// </summary>
    private static bool TryParseSize(string spec, out uint w, out uint h)
    {
        w = 0;
        h = 0;
        var parts = spec.Split('x', 'X');
        return parts.Length == 2
            && uint.TryParse(parts[0], out w)
            && uint.TryParse(parts[1], out h);
    }

    // =======================================================================
    // THE RECEIPT
    // =======================================================================

    /// <summary>
    /// The dock layout: <c>SB_DOCK</c> when set, else <c>Default</c> in an
    /// installed layout (a bare launch of the zip showed one panel behind a
    /// picker, STATUS-flask 884) and none in a build tree, as before.
    /// </summary>
    internal static string? EffectiveDock()
    {
        var dock = Environment.GetEnvironmentVariable("SB_DOCK");
        if (!string.IsNullOrWhiteSpace(dock)) { return dock; }
        return JasCore.IsInstalled ? "Default" : null;
    }

    /// <summary>
    /// The scene that runs: <c>SB_SCENE</c> when set, else the APP in an
    /// installed layout (the zip a person unzips sets no variables, and found
    /// the benchmark scene with an empty menu bar, STATUS-flask 882) and the
    /// benchmark in a build tree, as before. The ONE reading of the default:
    /// the pane decision and the scene dispatch both call it, so they cannot
    /// disagree about which scene runs.
    /// </summary>
    internal static string EffectiveScene()
    {
        var scene = Environment.GetEnvironmentVariable("SB_SCENE");
        if (!string.IsNullOrWhiteSpace(scene)) { return scene; }
        return JasCore.IsInstalled ? "app" : "benchmark";
    }

    /// <summary>
    /// Publish the outcome INTO THE LOG AND THE WINDOW TITLE -- split, serialised,
    /// and never silent (FREEZE §1.3 / A9).
    ///
    /// THE LOG APPEND HAPPENS ON THE CALLING THREAD UNDER ONE STATIC LOCK. Most
    /// callers are the render thread; the refusals are the UI thread. Two threads
    /// appending one file inside the bare `catch` this method used to have would
    /// LOSE ROWS, and the receipt is the oracle.
    ///
    /// THE TITLE AND STATUS WRITE IS POSTED TO THE UI THREAD, FIRE-AND-FORGET.
    /// `Title` and `StatusLine.Text` are XAML and must be touched there; a
    /// blocking hand-over from the render thread would be stop 2's deadlock by a
    /// third door.
    ///
    /// ⛔ AND THE TITLE CARRIES THE RUN'S VERDICT, NOT THIS ROW'S. It used to
    /// carry the row, which meant any caller that wrote no `RUSTOK `/`RUSTFAIL `
    /// blanked the oracle's verdict — three successful runs failed that way on
    /// kenai 2026-09-04, and there are twenty-odd such callers, not the three
    /// PR #118 prefixed by name. <see cref="TitleVerdict"/> holds the rule and
    /// `../sb_winui_tests/` drives it with no desktop; the STATUS LINE still
    /// shows this row alone, because a human at the window wants the row.
    ///
    /// AND A CAUGHT EXCEPTION PUTS `RECEIPT-LOST` IN THE TITLE. The old bare
    /// `catch { }` said "diagnostics must never become the failure", which is
    /// right, but it made a lost receipt indistinguishable from a run that had
    /// nothing to say -- and the session-1 oracle reads titles.
    ///
    /// The title is a channel that is known to work, carrying a value only a real
    /// paint attempt can produce; the file is how a measurement reaches session 0,
    /// which cannot see session 1's titles. Both, because they answer different
    /// questions.
    /// </summary>
    // =======================================================================
    // FINDING 1 (the 10-30 sitting; the engine half is #771): PRESS-AND-HOLD.
    // A slot's `mouse_down` reply asks for a timer; this side runs the clock
    // and, on the tick, sends `{"event": "timer", "value": id, "seq": n}` (the
    // start's own seq, jas 864 item 4) back through
    // the same panel door. The engine keeps the effects and decides; a tick
    // that raced a release is its StaleTimer, a no-op.
    // =======================================================================

    private readonly PendingTimers<DispatcherQueueTimer> _behaviorTimers = new();
    private readonly Dictionary<(string Panel, string Widget), LongPressGate> _longPress = new();

    /// <summary>The click gate of one press-and-hold button, made on first use.</summary>
    internal LongPressGate LongPress(string panel, string widget)
    {
        if (!_longPress.TryGetValue((panel, widget), out var gate))
        {
            gate = new LongPressGate();
            _longPress[(panel, widget)] = gate;
        }
        return gate;
    }

    private void OnTimersRequested(string panel, string widget, string? path, IReadOnlyList<TimerWire.Act> acts)
    {
        foreach (var act in acts)
        {
            _behaviorTimers.Take(panel, act.Id)?.Stop();
            if (act.Cancel) { continue; }
            // Starting an id that is already pending REPLACES it (#771): the old
            // one was stopped above.
            var timer = _ui.CreateTimer();
            timer.Interval = TimeSpan.FromMilliseconds(act.DelayMs);
            timer.IsRepeating = false;
            var id = act.Id;
            var seq = act.Seq;
            timer.Tick += (_, _) =>
            {
                timer.Stop();
                _behaviorTimers.Take(panel, id);
                LongPress(panel, widget).TickSent();
                Report($"TIMER TICK panel={panel} widget={widget} id={id}");
                _canvas.PanelClick(new PanelClickCmd
                {
                    PanelId = panel,
                    Widget = widget,
                    Path = path,
                    Via = "hand",
                    Event = "timer",
                    Value = id,
                    Seq = seq,
                });
            };
            _behaviorTimers.Put(panel, id, timer);
            timer.Start();
        }
    }

    private void Report(string status)
    {
        string? lost = null;
        try
        {
            var path = System.IO.Path.Combine(AppContext.BaseDirectory, "sb-runs.log");
            var mode = Environment.GetEnvironmentVariable("SB_MODE") ?? "(default:offscreen)";
            var size = Environment.GetEnvironmentVariable("SB_SIZE") ?? "(window)";
            var frames = Environment.GetEnvironmentVariable("SB_FRAMES") ?? "(default:60)";
            var line = $"{DateTime.Now:HH:mm:ss}\tSB_MODE={mode}\tSB_SIZE={size}\t"
                     + $"SB_FRAMES={frames}\t{status}\n";
            lock (LogLock)
            {
                System.IO.File.AppendAllText(path, line);
            }
        }
        catch (Exception ex)
        {
            lost = $"RECEIPT-LOST {ex.GetType().Name}";
        }

        var text = lost is null ? status : $"{lost} | {status}";

        // THE FOLD, NOT THE LAST ROW. `text` is what a human reads; the verdict
        // that reaches the title is the RUN's, so a row with no verdict on it
        // (`A'`, `UI-STALL DONE`, `SQUEEZE requesting …`, `DUMP`, `SCALE
        // CHANGED`, …) updates the text and leaves the verdict standing. The
        // fold is taken here, on the reporting thread and under the same lock as
        // the append, so the title cannot be composed from a half-updated value.
        //
        // ⛔ THE FOLD AND THE ENQUEUE ARE ONE CRITICAL SECTION. Composing under
        // the lock and enqueuing outside it would let two reporting threads
        // interleave — B composes and posts its title, then A posts the older
        // one it composed first — and the title the oracle reads would be a
        // STALE verdict. `TryEnqueue` neither blocks nor runs the callback
        // inline, so there is nothing here to deadlock against.
        lock (LogLock)
        {
            _titleVerdict = TitleVerdict.Fold(_titleVerdict, text);
            if (SbWinUi.Canvas.ForPerson) { return; }
            var title = TitleVerdict.Compose(VerifyTitle, _titleVerdict);
            _ui.TryEnqueue(() =>
            {
                Title = title;
                StatusLine.Text = text;
            });
        }
    }

    // =======================================================================
    // W4 — THE MENUBAR, MATERIALIZED
    //
    // ⛔ NOT ONE MENU ITEM IS AUTHORED HERE. The labels, shortcuts, dividers and
    // submenu titles come from `jas_menu_structure`; `enabled` and `checked`
    // come from `jas_menu_state`; the two are joined on `path`. This class
    // still calls no core function — it reads the JSON `Canvas` published and
    // turns it into WinUI controls, which is what "materializer" means.
    // =======================================================================

    /// <summary>
    /// The `Seq` of the snapshot currently drawn.
    ///
    /// `Canvas.PostToUi` drops `TryEnqueue`'s bool and returns silently when the
    /// queue is null, so a menu announcement CAN vanish, and the failure mode is
    /// a stale menubar with no diagnostic at all — an item enabled that should
    /// not be, which §7 stop 3 is written about.
    ///
    /// ⛔ BUT A JUMP IN `Seq` IS NOT THAT EVIDENCE, AND IT WAS READ AS IF IT WERE.
    /// This handler reads whichever `Menu` is CURRENT, so a burst of publications
    /// is drawn once at its newest seq — a jump — and the notifications behind
    /// it re-read that seq. kenai 2026-09-16 (W2-7's q6 replay): seq 1, 2, 6, 6,
    /// 6, 6, six deliveries of six publications, and P4.2 red on `missed=3`.
    /// `missed=` stays on the row as a reading; the loss is decided by
    /// <see cref="_menuDelivered"/> against the render thread's `MENU PUBLISHED`.
    /// </summary>
    private long _menuDrawnSeq = 0;

    /// <summary>
    /// Menu notifications this thread has handled, counting the current one,
    /// and how many of them found their snapshot already drawn (P4.2).
    ///
    /// ⭐ THE CONSUMER'S HALF OF P4.2. Every publication posts exactly one
    /// notification (`Canvas.ApplyMenuRefresh`), so `delivered` equal to the
    /// newest `MENU PUBLISHED` seq means none was lost — including the LAST one,
    /// which no UI-side reading alone can see. `coalesced` is the benign half of
    /// a `Seq` jump: latest-wins, by design, and never a loss.
    /// </summary>
    private long _menuDelivered = 0;
    private long _menuCoalesced = 0;

    /// <summary>
    /// Shortcut specs this rebuild could not turn into an accelerator.
    ///
    /// ⛔ IT EXISTS BECAUSE THE REFUSAL HAD NO READER. Measured 2026-09-09:
    /// `MENU SHORTCUT UNPARSED 'Ctrl+='` and `'Ctrl+-'` were written twice per
    /// rebuild, in a log line nothing read. ⇒ A producer needs a consumer that
    /// can red: the count goes on the MENU row, where P4 reads it, so the
    /// number CHANGING is visible instead of merely being printed.
    /// Since #766 (the 10-30 sitting, finding 2) the expected count is ZERO.
    /// `ShortcutWire.Parse` maps every menubar.yaml shortcut, and Ctrl+= and
    /// Ctrl+- return null from `Accelerator` WITHOUT counting, by design:
    /// OnKeyDown owns them, because an accelerator on an OEM key empties the
    /// View menu.
    /// ⚠️ It is REPORTED, not asserted to be zero: a shortcut a later menubar
    /// adds that this parse refuses shows here first.
    /// </summary>
    private int _shortcutsUnparsed = 0;

    /// <summary>
    /// A new menu reading arrived. Rebuild, on the UI thread, from the snapshot.
    ///
    /// ⛔ PUSHED, NOT POLLED, AND NEVER PER FRAME. This fires when the CORE's
    /// answer changes — startup, an open, a mutation — and `menu-rebuilds` on
    /// the row is what makes a regression to per-frame visible rather than
    /// merely slow (§7 stop 4).
    /// </summary>
    private void OnMenuChanged()
    {
        // Counted BEFORE anything can return: a notification that arrived was
        // delivered, whether or not it could be drawn.
        _menuDelivered++;
        var snap = _canvas.Menu;
        if (snap is null) { return; }
        if (snap.Seq == _menuDrawnSeq) { _menuCoalesced++; }
        try
        {
            var (items, enabled) = BuildMenu(snap);

            // ⭐ P4's RECEIPT. `disabled` is on the row and not derived by a
            // reader, because the transition across an open is what catches a
            // shell that hard-codes `Save` as always-enabled — the one defect
            // the text gate explicitly cannot see.
            //
            // ⛔ `state-age=0` IS A CONSTANT HERE AND SAYS SO. The design block
            // budgeted a one-open staleness for an `Opening`-pull; this shell
            // is PUSHED, so the drawn snapshot is always the newest published
            // one. The field stays on the row rather than being dropped: a
            // reader comparing runs across the change needs to see that the
            // number went to zero, not that the column vanished.
            // A gap means the snapshot drawn is newer than the last one drawn:
            // a COALESCE or a LOSS, and this row cannot tell which. A
            // re-read of the same seq computes -1 and prints 0, and is counted
            // in `coalesced=` instead. P4.2 decides loss from `delivered=`.
            var missed = snap.Seq - _menuDrawnSeq - 1;
            Report($"MENU rebuilds={snap.Seq} items={items} enabled={enabled} "
                 + $"disabled={items - enabled} seq={snap.Seq} state-age=0 "
                 + $"missed={(missed > 0 ? missed : 0)} "
                 + $"delivered={_menuDelivered} coalesced={_menuCoalesced} "
                 + $"shortcuts-unparsed={_shortcutsUnparsed}");
            _menuDrawnSeq = snap.Seq;

            // SB_MENU_SYNTH=<menu item id>: ONE choice of that item, after the
            // first menubar is built, through the method a person's click
            // reaches (`Invoke`). An id the menubar does not hold is refused by
            // name, never ignored.
            var menuSynth = Environment.GetEnvironmentVariable("SB_MENU_SYNTH");
            if (!_menuSynthDone && !string.IsNullOrWhiteSpace(menuSynth))
            {
                _menuSynthDone = true;
                var synthId = menuSynth.Trim();
                if (_menuActions.TryGetValue(synthId, out var synthAction))
                {
                    Report($"MENU SYNTH item={synthId} action={synthAction}");
                    Invoke(synthAction, synthId);
                }
                else
                {
                    Report($"RUSTFAIL MENU SYNTH REFUSED item={synthId} -- the menubar holds no such item ({_menuActions.Count} items)");
                }
            }

            // SB_DIALOG_OPEN=<dialog id> (+ SB_DIALOG_PARAMS): the engine opener
            // (piece 2), once, at the same moment as SB_MENU_SYNTH, for a dialog
            // no menubar item opens. A malformed knob is refused by name.
            if (!_dialogOpenDone)
            {
                var (dlgId, dlgParams, dlgRefusal) = PanelWire.DialogOpenKnob(
                    Environment.GetEnvironmentVariable("SB_DIALOG_OPEN"),
                    Environment.GetEnvironmentVariable("SB_DIALOG_PARAMS"));
                if (dlgRefusal is not null)
                {
                    _dialogOpenDone = true;
                    Report($"RUSTFAIL DIALOG OPEN REFUSED -- {dlgRefusal}");
                }
                else if (dlgId is not null)
                {
                    _dialogOpenDone = true;
                    Report($"DIALOG OPEN KNOB dialog={dlgId} params={dlgParams}");
                    _canvas.DialogOpen(dlgId, dlgParams);
                }
            }
        }
        catch (Exception ex)
        {
            // A menubar that failed to build must SAY so. A silently empty
            // MenuBar over a healthy status line is the ambiguous failure this
            // shell keeps refusing.
            Report($"RUSTFAIL MENU BUILD threw {ex.GetType().Name}: {ex.Message}");
        }
    }

    /// <summary>Each built menu item's action, by its id: what SB_MENU_SYNTH reads.</summary>
    private readonly Dictionary<string, string> _menuActions = new(StringComparer.Ordinal);
    /// <summary>Each built menu item, by its id: whether a key's menu action may run it.</summary>
    private readonly Dictionary<string, MenuFlyoutItem> _menuItems = new(StringComparer.Ordinal);

    /// <summary>
    /// flask §556 finding H: a Ctrl+letter chord `OnKeyDown` kept from the
    /// menu's accelerator, and the engine did not run, comes back naming its
    /// action. Run it as the accelerator would have, through the method a click
    /// reaches (`Invoke`), and only when its item is drawn and enabled: an
    /// accelerator never fires on a disabled item. Refused by name otherwise.
    /// </summary>
    private void InvokeByKey(string action)
    {
        foreach (var (id, itemAction) in _menuActions)
        {
            if (itemAction != action || !_menuItems.TryGetValue(id, out var item)) { continue; }
            if (!item.IsEnabled) { Report($"MENU KEY DISABLED item={id} action={action}"); return; }
            Report($"MENU KEY item={id} action={action}");
            Invoke(action, id);
            return;
        }
        Report($"RUSTFAIL MENU KEY REFUSED action={action} -- the menubar holds no item that runs it ({_menuActions.Count} items)");
    }
    private bool _menuSynthDone;
    private bool _dialogOpenDone;

    /// <summary>
    /// Join the two passes on `path` and materialize the result.
    ///
    /// The structure is a flat pre-order list of `{path, kind, id, label,
    /// action, shortcut, dynamic}`; the state is `{path, action, enabled,
    /// checked}`. A `path` of length 1 is a top-level menu, length 2 an entry in
    /// it, length 3 an entry in a submenu.
    /// </summary>
    private (int Items, int Enabled) BuildMenu(MenuSnapshot snap)
    {
        // PER REBUILD, not cumulative: the row reports what THIS menubar could
        // not attach, so two runs are comparable.
        _shortcutsUnparsed = 0;
        using var structure = System.Text.Json.JsonDocument.Parse(snap.StructureJson);
        // ⛔ NOT `state` — see the note in `Canvas.ApplyMenuRefresh`: that token
        // is the workspace context's own spelling and the materializer gate bans
        // it in shell code. The gate is right to be unable to tell a local from
        // the real thing.
        using var menuState = System.Text.Json.JsonDocument.Parse(snap.StateJson);

        // path -> enabled, from the DYNAMIC half. Absent means "the core did not
        // evaluate this node", which is true of menus, submenus and separators.
        var enabled = new Dictionary<string, bool>();
        var marks = new Dictionary<string, bool>();
        foreach (var row in menuState.RootElement.EnumerateArray())
        {
            if (MenuWire.Mark(row) is { } mark) { marks[PathKey(row)] = mark; }
            enabled[PathKey(row)] = row.TryGetProperty("enabled", out var e)
                                    && e.ValueKind == System.Text.Json.JsonValueKind.True;
        }

        Menu.Items.Clear();
        var items = 0;
        var onCount = 0;
        MenuBarItem? top = null;
        MenuFlyoutSubItem? sub = null;
        var subPath = "";

        foreach (var node in structure.RootElement.EnumerateArray())
        {
            var kind = node.GetProperty("kind").GetString();
            var path = node.GetProperty("path");
            var label = Str(node, "label");

            if (kind == "menu")
            {
                var (topText, topKey) = MenuWire.Label(label);
                top = new MenuBarItem { Title = topText, AccessKey = topKey };
                // jas §392: the group's node id, so a UI Automation driver can
                // name the menu it opens.
                var topId = Str(node, "id") ?? "";
                if (topId.Length > 0) { Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(top, topId); }
                Menu.Items.Add(top);
                sub = null;
                continue;
            }
            if (top is null) { continue; }

            // A node outside the open submenu closes it.
            //
            // ⛔ THE TRAILING COMMA IS LOAD-BEARING. Without it `"0,20"` starts
            // with `"0,2"`, so the 21st entry of a menu would be adopted as a
            // child of a submenu at index 2 — a prefix collision, which is the
            // shape this seat lost a sitting to once (`scale` matching inside
            // `composition-scale=`). Comparing depth-aware prefixes is what
            // makes this a path test rather than a string test.
            if (sub is not null && !PathKey(path).StartsWith(subPath + ",", StringComparison.Ordinal))
            {
                sub = null;
            }

            switch (kind)
            {
                case "separator":
                    AddTo(top, sub, new MenuFlyoutSeparator());
                    break;

                case "submenu":
                    var (subText, subKey) = MenuWire.Label(label);
                    var node_sub = new MenuFlyoutSubItem { Text = subText, AccessKey = subKey };
                    AddTo(top, sub, node_sub);
                    // The rows that change are the engine's, before the lines of
                    // the menu file. One that it gives no rows yet cannot be opened.
                    if (node.TryGetProperty("dynamic", out var dyn) && dyn.ValueKind == System.Text.Json.JsonValueKind.True)
                    {
                        var subId = Str(node, "id") ?? "";
                        if (subId.Length > 0) { Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(node_sub, subId); }
                        AddRows(node_sub, subId, snap.RowsJson);
                    }
                    sub = node_sub;
                    subPath = PathKey(path);
                    break;

                case "item":
                    var action = Str(node, "action") ?? "";
                    var isOn = enabled.TryGetValue(PathKey(path), out var on) && on;
                    items++;
                    if (isOn) { onCount++; }
                    var (itemText, itemKey) = MenuWire.Label(label);
                    // ⛔ BOTH BOOLEANS ARE THE CORE'S. This shell evaluates no
                    // `enabled_when` and no `checked_when`; it reads the answers.
                    var itemId = Str(node, "id") ?? "";
                    // jas §392: a menu step names the item by this node id.
                    var item = MenuRow(itemId, itemText, marks.TryGetValue(PathKey(path), out var m) ? m : null, isOn);
                    item.AccessKey = itemKey;
                    var shortcut = Str(node, "shortcut");
                    var accel = Accelerator(shortcut);
                    if (accel is not null) { item.KeyboardAccelerators.Add(accel); }
                    // A chord the key handler owns (Ctrl+=, Ctrl+-) has no
                    // accelerator to draw its text, so the item shows the spec's.
                    else if (ShortcutWire.Parse(shortcut) is { } owned
                             && ShortcutWire.ChordChar(owned.Key) is not null)
                    {
                        item.KeyboardAcceleratorTextOverride = shortcut;
                    }
                    if (itemId.Length > 0)
                    {
                        _menuActions[itemId] = action;
                        _menuItems[itemId] = item;
                    }
                    item.Click += (_, _) => Invoke(action, itemId);
                    AddTo(top, sub, item);
                    break;

                default:
                    // `unknown` — the core refused to categorise a bundle node.
                    // Drawn as nothing and REPORTED, never as a divider.
                    Report($"MENU UNKNOWN NODE path={PathKey(path)} — the core would "
                         + "not categorise it; nothing was drawn for it");
                    break;
            }
        }
        return (items, onCount);
    }

    /// <summary>A menu line, with room for its check mark where it can have one.</summary>
    private static MenuFlyoutItem MenuRow(string id, string text, bool? mark, bool isEnabled)
    {
        if (mark is { } on)
        {
            var marked = new ToggleMenuFlyoutItem { Text = text, IsChecked = on, IsEnabled = isEnabled };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(marked, id);
            return marked;
        }
        var plain = new MenuFlyoutItem { Text = text, IsEnabled = isEnabled };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(plain, id);
        return plain;
    }

    /// <summary>Draw the engine's rows of a submenu, if it gives any.</summary>
    private void AddRows(MenuFlyoutSubItem sub, string id, string rowsJson)
    {
        if (MenuWire.Rows(rowsJson, id) is not { Count: > 0 } rows) { return; }
        foreach (var (row, label, mark, isEnabled) in rows)
        {
            if (label is null) { sub.Items.Add(new MenuFlyoutSeparator()); continue; }
            var item = MenuRow($"{id}_{row}", label, mark, isEnabled);
            item.Click += (_, _) => _canvas.MenuAction(new MenuActionCmd { ItemId = id, Row = row });
            sub.Items.Add(item);
        }
    }

    private static void AddTo(MenuBarItem top, MenuFlyoutSubItem? sub, MenuFlyoutItemBase item)
    {
        if (sub is not null) { sub.Items.Add(item); } else { top.Items.Add(item); }
    }

    private static string PathKey(System.Text.Json.JsonElement node)
    {
        var p = node.ValueKind == System.Text.Json.JsonValueKind.Array
            ? node
            : node.GetProperty("path");
        return string.Join(",", p.EnumerateArray().Select(x => x.GetInt32()));
    }

    private static string? Str(System.Text.Json.JsonElement node, string name) =>
        node.TryGetProperty(name, out var v)
        && v.ValueKind == System.Text.Json.JsonValueKind.String
            ? v.GetString()
            : null;

    /// <summary>
    /// `"Ctrl+Shift+S"` -> a `KeyboardAccelerator`, or null.
    ///
    /// ⛔ AN UNPARSEABLE SHORTCUT RETURNS NULL AND IS REPORTED, never guessed.
    /// A wrong accelerator is worse than none: it silently steals a keystroke
    /// from another control and the menu still looks right.
    /// </summary>
    private KeyboardAccelerator? Accelerator(string? spec)
    {
        if (string.IsNullOrWhiteSpace(spec)) { return null; }
        if (ShortcutWire.Parse(spec) is not { } chord)
        {
            _shortcutsUnparsed++;
            Report($"MENU SHORTCUT UNPARSED '{spec}' — no accelerator was attached, "
                 + "which is deliberate: a wrong one steals a keystroke silently");
            return null;
        }
        // Ctrl+= and Ctrl+- are OnKeyDown's (ShortcutWire.ChordChar), never an
        // accelerator: on VK_OEM_PLUS/MINUS one empties the View menu.
        if (ShortcutWire.ChordChar(chord.Key) is not null) { return null; }
        var mods = Windows.System.VirtualKeyModifiers.None;
        if (chord.Ctrl) { mods |= Windows.System.VirtualKeyModifiers.Control; }
        if (chord.Shift) { mods |= Windows.System.VirtualKeyModifiers.Shift; }
        if (chord.Alt) { mods |= Windows.System.VirtualKeyModifiers.Menu; }
        return new KeyboardAccelerator { Key = (Windows.System.VirtualKey)chord.Key, Modifiers = mods };
    }

    // =======================================================================
    // W4 — WHAT A CLICK DOES (§3.1, re-cut at v1.2)
    // =======================================================================

    /// <summary>
    /// Dispatch by action id into a SMALL, EXPLICIT table.
    ///
    /// ⛔ EVERYTHING NOT IN IT IS REFUSED BY NAME. 64 of the 239 workspace
    /// actions have log-only effect lists, so a generic "run the action" path
    /// would report success and change nothing — the exact false success stop 1
    /// fired on. A menu item that looks live and does nothing is the defect
    /// `SB_SCENE_FINAL` was gated for.
    ///
    /// ⛔ AND THIS IS NOT AN EXPRESSION EVALUATOR. Dispatching a known id is not
    /// evaluating an `enabled_when`; the core decided what is enabled before
    /// this item was ever drawn.
    /// </summary>
    private void Invoke(string action, string itemId = "")
    {
        switch (action)
        {
            // Undo and Redo have no case here: they run in the engine by their id
            // like every other item, which is where they are the typing session's
            // while text is being typed (row 532). Sent as a bare document op,
            // they took the whole text at once and wrote no probe.
            case "open_file":
                OpenViaPicker();
                break;
            case "save":
            case "save_as":
                _canvas.RequestSave(askPlace: action == "save_as");
                break;
            case "revert" when SbWinUi.Canvas.ForPerson:
                AskThenRevert(itemId);
                break;
            case "quit":
                // jas §299: the engine's `quit` decides; an edited document
                // shows Save Changes and the window stays.
                _canvas.RequestQuit("menu");
                break;
            default:
                // Every other item runs IN THE ENGINE by its id (the owner's notes,
                // 2026-10-11: the menus drew live and ran five items). What the
                // engine cannot run is refused by class on its own row.
                if (itemId.Length == 0) { Report($"ACTION UNIMPLEMENTED {action} -- no menu item id"); break; }
                _canvas.MenuAction(new MenuActionCmd { ItemId = itemId, Action = action });
                break;
        }
    }

    /// <summary>File > Revert asks before it throws the changes away (APP.md, "Revert").</summary>
    private async void AskThenRevert(string itemId)
    {
        try
        {
            var box = new Windows.UI.Popups.MessageDialog(MenuWire.RevertQuestion(_personDocument), "Jas");
            var yes = new Windows.UI.Popups.UICommand("Revert");
            box.Commands.Add(yes);
            box.Commands.Add(new Windows.UI.Popups.UICommand("Cancel"));
            box.DefaultCommandIndex = 0;
            box.CancelCommandIndex = 1;
            WinRT.Interop.InitializeWithWindow.Initialize(box, WinRT.Interop.WindowNative.GetWindowHandle(this));
            if (ReferenceEquals(await box.ShowAsync(), yes)) { _canvas.MenuAction(new MenuActionCmd { ItemId = itemId, Action = "revert" }); }
        }
        catch (Exception ex) { Report($"RUSTFAIL REVERT asked nobody {ex.GetType().Name}: {ex.Message}"); }
    }

    /// <summary>
    /// File ▸ Open… ⛔ §7 STOP 2 IS LIVE HERE AND IS NAMED ON THE ROW.
    ///
    /// WinAppSDK pickers need a window handle and, unpackaged, an
    /// initialisation call — UNMEASURED on the box. If the picker throws, the
    /// row says `open=PICKER-FAILED` and the fallback is `SB_OPEN_PATH` through
    /// the SAME code path. ⛔ Never a synthetic receipt wearing `PICKER`.
    /// </summary>
    private async void OpenViaPicker()
    {
        try
        {
            var picker = new Windows.Storage.Pickers.FileOpenPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(
                picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            picker.FileTypeFilter.Add(".svg");
            var file = await picker.PickSingleFileAsync();
            if (file is null)
            {
                Report("OPEN CANCELLED open=PICKER");
                return;
            }
            Report($"OPEN REQUESTED open=PICKER path={file.Path}");
            _canvas.Open(file.Path);
        }
        catch (Exception ex)
        {
            Report($"RUSTFAIL OPEN open=PICKER-FAILED {ex.GetType().Name}: {ex.Message} "
                 + "— set SB_OPEN_PATH to drive the same path without the picker");
        }
    }

    /// <summary>Ask for a place, and save there; a cancelled one saves nothing and ends what waited for it.</summary>
    private async void ChooseSavePlace(string name, SaveThen then)
    {
        try
        {
            var picker = new Windows.Storage.Pickers.FileSavePicker();
            WinRT.Interop.InitializeWithWindow.Initialize(
                picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            picker.FileTypeChoices.Add("SVG", new List<string> { ".svg" });
            picker.SuggestedFileName = System.IO.Path.GetFileNameWithoutExtension(name) is { Length: > 0 } stem ? stem : "drawing";
            var file = await picker.PickSaveFileAsync();
            if (file is null)
            {
                Report($"SAVE CANCELLED save=PICKER then={then}");
                return;
            }
            _canvas.Save(file.Path, then);
        }
        catch (Exception ex)
        {
            Report($"RUSTFAIL SAVE save=PICKER-FAILED {ex.GetType().Name}: {ex.Message} "
                 + "— set SB_SAVE_PATH to drive the same path without the picker");
        }
    }

    /// <summary>
    /// jas §642 (#738): apply the engine's pane state to the side columns. A
    /// column shows only when this scene wants it (`_toolbarWanted`,
    /// `_paneWanted`) AND the engine shows it (<see cref="PaneRule.Shown"/>):
    /// the shell never shows a pane its scene keeps off, and decides nothing
    /// the engine did not say.
    /// </summary>
    private void OnPanesChanged(PaneState panes, string cause)
    {
        if (_freePanes) { return; }
        var (toolbar, dock) = PaneRule.Shown(panes);
        if (_toolbarWanted) { ToolbarHost.Visibility = toolbar ? Visibility.Visible : Visibility.Collapsed; }
        if (_paneWanted) { PaneHost.Visibility = dock ? Visibility.Visible : Visibility.Collapsed; }
        Report($"PANES APPLIED cause={cause} toolbar={(toolbar ? "shown" : "hidden")} dock={(dock ? "shown" : "hidden")} "
             + $"engine=toolbar:{panes.Toolbar},canvas:{panes.Canvas},dock:{panes.Dock},maximized:{panes.CanvasMaximized}");
    }

    /// <summary>
    /// jas §637 (#733): save the PDF a Print reply named. The name is the
    /// engine's SUGGESTION (<see cref="ActWire.PdfFileName"/> keeps it a file
    /// name only); the bytes are the engine's. `SB_EXPORT_PDF_DIR` writes into
    /// that folder without the picker, as `SB_SAVE_PATH` does for Save.
    /// </summary>
    private async void SaveExportedPdf(string suggested, byte[] bytes)
    {
        try
        {
            var name = ActWire.PdfFileName(suggested) ?? "document.pdf";
            var dir = Environment.GetEnvironmentVariable("SB_EXPORT_PDF_DIR");
            if (!string.IsNullOrWhiteSpace(dir))
            {
                var path = System.IO.Path.Combine(dir, name);
                System.IO.File.WriteAllBytes(path, bytes);
                Report($"PDF SAVED save=KNOB name={PanelWire.RowValue(name)} bytes={bytes.Length}");
                return;
            }
            var picker = new Windows.Storage.Pickers.FileSavePicker();
            WinRT.Interop.InitializeWithWindow.Initialize(
                picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            picker.FileTypeChoices.Add("PDF", new List<string> { ".pdf" });
            picker.SuggestedFileName = System.IO.Path.GetFileNameWithoutExtension(name);
            var file = await picker.PickSaveFileAsync();
            if (file is null)
            {
                Report("PDF SAVE CANCELLED save=PICKER");
                return;
            }
            await Windows.Storage.FileIO.WriteBytesAsync(file, bytes);
            Report($"PDF SAVED save=PICKER name={PanelWire.RowValue(file.Name)} bytes={bytes.Length}");
        }
        catch (Exception ex)
        {
            Report($"RUSTFAIL PDF SAVE {ex.GetType().Name}: {ex.Message} "
                 + "— set SB_EXPORT_PDF_DIR to drive the same save without the picker");
        }
    }

    /// <summary>
    /// The document's dirty mark, folded into the TITLE VERDICT rather than
    /// written to <c>Title</c>.
    ///
    /// ⛔ A DIRECT WRITE HERE WOULD BE ERASED BY THE NEXT ROW. `Report`
    /// recomposes the whole title from `_titleVerdict` under `LogLock` and is
    /// called constantly, so a mark set outside that fold appears, flickers and
    /// vanishes — which reads as "implemented". The mark is appended by
    /// `TitleVerdict.Compose` AFTER the verdict, so the session-1 oracle's
    /// required `"&lt;name&gt; | RUSTOK"` substring is untouched. Both facts have
    /// arms in `sb_winui_tests`.
    /// </summary>
    private void OnDocumentDirtyChanged(bool dirty)
    {
        lock (LogLock)
        {
            _titleVerdict = TitleVerdict.WithDirty(_titleVerdict, dirty);
            if (SbWinUi.Canvas.ForPerson) { _personDirty = dirty; TitleForPerson(); return; }
            var title = TitleVerdict.Compose(VerifyTitle, _titleVerdict);
            _ui.TryEnqueue(() => Title = title);
        }
    }

    // =======================================================================
    // W2-5 — THE ALIGN PANE, MATERIALIZED
    //
    // ⛔ NOT ONE PANEL CONTROL IS AUTHORED HERE, exactly as no menu item is.
    // Where each control goes, what it shows, whether it is enabled and what
    // its tooltip and icon are all come from `jas_panel_plan`; a click goes
    // back as a widget id. This class still calls no core function: it reads
    // the plan `Canvas` published and turns it into WinUI controls.
    //
    // ⛔ AND IT PLACES EACH CONTROL AT THE CORE'S RECT. No StackPanel, no Grid
    // sizing: auto-layout is the per-framework divergence the shared layout
    // pass exists to end (wave-2 block §1).
    // =======================================================================

    /// <summary>
    /// The panel the pane opens with when `SB_PANEL` is unset, by its CONTENT
    /// id. Q6's sitting (`SB_PANEL_SYNTH`) sets no `SB_PANEL`, so it stays
    /// Align: W2b-2's selector changes what a PERSON can open, and only a knob
    /// changes what a sitting reads (W2b-3).
    /// </summary>
    private const string PaneFirstPanelId = "align_panel_content";

    /// <summary>
    /// The panel the pane actually opens with: `SB_PANEL`, or
    /// <see cref="PaneFirstPanelId"/>. Resolved once, in `StartFirstLayout`.
    /// </summary>
    private string _paneFirstPanel = PaneFirstPanelId;


    /// <summary>The selector has been filled from the core's list (or refused).</summary>
    private bool _pickerRead;

    /// <summary>
    /// Set while THIS code moves the selector, so its handler does not read
    /// the move as a person's choice and reopen the panel already open.
    /// </summary>
    private bool _pickerSync;

    /// <summary>
    /// The width the plan is laid out at, in canonical panel units, which this
    /// shell draws 1:1 in DIPs. One number, used for the plan AND the pane.
    /// </summary>
    private const long PaneAvailW = 228;

    /// <summary>Space between the pane's edge and the plan's origin, in DIPs.</summary>
    private const double PanePad = DockWire.PanePad;

    /// <summary>The app asked for the pane (set once, in the constructor).</summary>
    private bool _paneWanted;


    /// <summary>A new plan was published. Draw it, on the UI thread.</summary>
    private void OnPanelChanged()
    {
        var snap = _canvas.Panel;
        if (snap is null) { return; }
        try
        {
            if (!_pickerRead) { FillPicker(); }
            _dock.DrawPane(snap);
            SyncPicker(snap.PanelId);
        }
        catch (Exception ex)
        {
            // A pane that failed to draw must SAY so: an empty pane over a
            // healthy status line is the ambiguous failure this shell refuses.
            Report($"RUSTFAIL PANEL DRAW threw {ex.GetType().Name}: {ex.Message}");
        }
    }


    /// <summary>
    /// Fill the selector from `jas_panel_list`, once. Every entry is the core's:
    /// its label is the panel's summary (or its id), its tag the content id.
    /// </summary>
    private void FillPicker()
    {
        var json = _canvas.PanelList;
        if (json is null) { return; }
        _pickerRead = true;
        if (json.Length == 0) { return; }   // the render thread named the refusal

        var list = PanelWire.ReadPanelList(json);
        if (list is null)
        {
            Report($"RUSTFAIL PANEL LIST UNREADABLE bytes={json.Length} -- the pane offers no other panel");
            return;
        }
        _pickerSync = true;
        try
        {
            foreach (var (id, label) in list.Rows)
            {
                var item = new ComboBoxItem { Content = label, Tag = id };
                // jas §383: the panel content id, so a UI Automation driver opens
                // a script's panel here by its id, as a person does by its label.
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(item, id);
                PanePicker.Items.Add(item);
            }
        }
        finally
        {
            _pickerSync = false;
        }
        PanePicker.SelectionChanged += OnPickerChanged;
        PanePicker.IsEnabled = list.Rows.Count > 0;
        Report($"PANEL LIST panels={list.Rows.Count} skipped={list.Skipped} bytes={json.Length} "
             + $"first={(list.Rows.Any(r => r.Id == _paneFirstPanel) ? _paneFirstPanel : "ABSENT")}");
    }

    /// <summary>Row 746: the engine's panels, their names and which bind keys, read once; null until the list has come.</summary>
    internal PanelChoices? PanelRows =>
        _panelRows ??= _canvas.PanelList is { Length: > 0 } json ? PanelWire.ReadPanelList(json) : null;
    private PanelChoices? _panelRows;

    /// <summary>Show the open panel in the selector, without reading that as a choice.</summary>
    private void SyncPicker(string panelId)
    {
        _pickerSync = true;
        try
        {
            PanePicker.SelectedItem = PanePicker.Items
                .OfType<ComboBoxItem>()
                .FirstOrDefault(i => i.Tag as string == panelId);
        }
        finally
        {
            _pickerSync = false;
        }
    }

    private void OnPickerChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_pickerSync) { return; }
        if (PanePicker.SelectedItem is not ComboBoxItem { Tag: string id }) { return; }
        if (id == _dock._paneDrawnPanel) { return; }
        Report($"PANEL SWITCH REQUESTED from={_dock._paneDrawnPanel} to={id} via=hand");
        _canvas.OpenPanel(id, PaneAvailW, "hand");
    }

    // =======================================================================
    // W2b-3 — THE VALUE REPLAY'S KNOBS
    //
    // `SB_PANEL_COMMIT=<widget>:<text>` and `SB_PANEL_PRESS=<widget>` together
    // queue `Canvas.ApplyPanelValueSynth` on the first panel, after the open
    // (and after Q6's replay when both are set). The render thread replays and
    // reports; the harness decides (`Get-SbValueVerdicts`).
    // =======================================================================

    /// <summary>
    /// Queue the value replay, or refuse its knobs BY NAME. Never half-run:
    /// one knob without the other, a commit knob that does not split
    /// (<see cref="PanelWire.SplitCommitKnob"/>), or either knob on a scene
    /// that opens no pane writes `RUSTFAIL PANEL VALUE SYNTH REFUSED` and
    /// queues nothing. Whitespace is unset, the predicate every pane knob uses.
    /// </summary>
    private void QueueValueSynth(string firstPanel, string scene)
    {
        var commitKnob = Environment.GetEnvironmentVariable("SB_PANEL_COMMIT");
        var pressKnob = Environment.GetEnvironmentVariable("SB_PANEL_PRESS");
        var commitAsked = !string.IsNullOrWhiteSpace(commitKnob);
        var pressAsked = !string.IsNullOrWhiteSpace(pressKnob);
        if (!commitAsked && !pressAsked) { return; }

        var split = commitAsked ? PanelWire.SplitCommitKnob(commitKnob!) : null;
        string? refusal = null;
        if (!_paneWanted)
        {
            refusal = "the value replay needs SB_SCENE=app, the one scene that opens the pane; "
                    + $"this run is '{scene}'";
        }
        else if (!commitAsked)
        {
            refusal = "SB_PANEL_PRESS is set and SB_PANEL_COMMIT is not; the replay needs both";
        }
        else if (!pressAsked)
        {
            refusal = "SB_PANEL_COMMIT is set and SB_PANEL_PRESS is not; the replay needs both";
        }
        else if (split is null)
        {
            refusal = "SB_PANEL_COMMIT is not <widget>:<text> (no ':', or no widget before it)";
        }

        if (refusal is not null || split is not { } s)
        {
            Report($"RUSTFAIL PANEL VALUE SYNTH REFUSED panel={firstPanel} "
                 + $"commit-knob={PanelWire.RowValue(commitKnob)} press-knob={PanelWire.RowValue(pressKnob)} "
                 + $"-- {refusal ?? "SB_PANEL_COMMIT did not split"}");
            return;
        }
        _canvas.PanelValueSynth(firstPanel, s.Widget, s.Text, pressKnob!);
    }

    private static bool IsKeyDown(Windows.System.VirtualKey key) =>
        (Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key)
         & Windows.UI.Core.CoreVirtualKeyStates.Down) == Windows.UI.Core.CoreVirtualKeyStates.Down;
}
