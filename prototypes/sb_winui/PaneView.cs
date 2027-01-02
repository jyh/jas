// One PaneView per pane, added 2026-10-10.
//
// Moved out of MainWindow.xaml.cs unchanged except for the instance it now
// belongs to: every control, receipt and icon load below was written for ONE
// pane, and is now a pane's own, so a toolbar pane and a dock pane can each
// hold their plan, their drawn controls and their pending icon loads without
// reading each other's. What the window owns (the report line, the canvas,
// the selector) is reached through `_w`.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;

namespace SbWinUi;

public sealed partial class MainWindow
{
    private sealed class PaneView
    {
        private readonly MainWindow _w;
        private readonly Border _host;
        private readonly ScrollViewer _scroll;
        private readonly long _availW;
        /// <summary>The width the current plan is drawn at: the snapshot's when it names one (Q-flask-2), else the view's own.</summary>
        private long _drawW;
        private readonly bool _topAligned;

        /// <summary>
        /// Finding 13 (flask § 497): each edit control's commit AS FOCUS LEAVES IT,
        /// so a press on the canvas, which cannot take focus and so never blurs a
        /// control, can run it first (<see cref="CommitFocusedEdit"/>). Weak, so a
        /// rebuilt pane's controls are not kept alive by it.
        /// </summary>
        private readonly System.Runtime.CompilerServices.ConditionalWeakTable<Control, Action> _blurCommits = new();

        internal PaneView(MainWindow w, Border host, ScrollViewer scroll, long availW, string firstPanel,
                          bool topAligned = false, double pad = PanePad, bool dialog = false, string? ownName = null)
        {
            _dialog = dialog;
            _ownName = ownName;
            _topAligned = topAligned;
            _pad = pad;
            _w = w;
            _host = host;
            _scroll = scroll;
            _availW = availW;
            _drawW = availW;
            _paneDrawnPanel = firstPanel;
            _rowHand = new RowHand(scroll, (hand, over, told) => _w._canvas.RowDrag(new RowDragCmd
            {
                Ask = RowWire.Ask(_paneDrawnPanel, hand, over), Over = hand == "over",
                // Once the button is up there is nothing more to tell the hand.
                Told = hand is "drop" or "cancel" ? null : told,
            }));
        }

        /// <summary>The hand that drags this pane's rows to another place.</summary>
        private readonly RowHand _rowHand;

        /// <summary>
        /// Scroll to a row of `panel` if it is the one drawn here, no further than
        /// it takes to see the whole row; after the layout, for the row may be new.
        /// </summary>
        internal void ShowRow(string panel, string row)
        {
            if (panel != _paneDrawnPanel) { return; }
            _scroll.DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
            {
                if (panel == _paneDrawnPanel && _paneSurfaces.TryGetValue(row, out var surface)) { surface.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false }); }
            });
        }

        /// <summary>Escape ends a drag of rows. True when there was one.</summary>
        internal bool CancelRowDrag() => _rowHand.Cancel();

        /// <summary>
        /// The panel whose plan the drawn controls were built from. A control
        /// addresses THIS panel, so a click is always sent to the panel whose
        /// control it is, even while a switch is still queued.
        /// </summary>
        internal string _paneDrawnPanel;

        /// <summary>
        /// S2: this view draws the OPEN DIALOG's plan. Its acts go to
        /// `jas_dialog_event` instead of a panel. It writes `SB_PLAN_OUT` only when
        /// `SB_PANEL` names the dialog (`DialogWritesPlanOut`), never over the dock's file.
        /// </summary>
        private readonly bool _dialog;

        /// <summary>Row 746: the name of a pane that is no panel (the toolbar); null for a panel, which has its own.</summary>
        private readonly string? _ownName;

        /// <summary>The margin round the plan's own coordinates: the panes' 4, the canvas strip's 0.</summary>
        private readonly double _pad;

        /// <summary>The `Seq` of the plan currently drawn (see `_menuDrawnSeq`).</summary>
        private long _paneDrawnSeq;

        /// <summary>
        /// What the drawn controls were BUILT from: every leaf's path, type, id,
        /// rect, static strings and icon. A new plan with the same signature only
        /// moves values, so the controls are kept and updated in place; a
        /// different one is rebuilt.
        /// </summary>
        private string? _paneSignature;

        /// <summary>The text fields the last draw of <see cref="_paneDrawnPanel"/>
        /// showed (<see cref="PanelWire.ShownInputs"/>); a newly shown one takes focus.</summary>
        private HashSet<string>? _paneShownInputs;

        /// <summary>§1.2: the newest plan's `items` per leaf path, read by a
        /// dropdown's flyout when it opens.</summary>
        private readonly Dictionary<string, PaneItems> _paneItems = new(StringComparer.Ordinal);

        /// <summary>The drawn controls, by plan path.</summary>
        private readonly Dictionary<string, FrameworkElement> _paneControls = new();
        /// <summary>#783: the drawn control at a plan path, or null; a flyout
        /// opened by it is placed beside it.</summary>
        internal FrameworkElement? ControlAt(string? path) =>
            path is not null && _paneControls.TryGetValue(path, out var el) ? el : null;
        /// <summary>jas §612/§630: the hit surfaces by plan path, so a panel
        /// selection's highlight is applied in place (a selection change
        /// re-plans without moving any rect, so it does not rebuild).</summary>
        private readonly Dictionary<string, HitSurface> _paneSurfaces = new();
        /// <summary>The boxes that take no press and have an edge or a ground, by path.</summary>
        private readonly Dictionary<string, Border> _paneFrames = new();
        /// <summary>flask §656: the pane's own keyboard focus; see <see cref="PressRow"/>.</summary>
        private FocusPlace? _paneFocus;

        /// <summary>Icon loads still outstanding for the build numbered `_paneBuild`.</summary>
        private int _paneIconsPending;
        private int _paneIconsSvg;
        private int _paneIconsText;
        private int _paneIconsFailed;
        /// <summary>`brush_preview` loads, tallied apart from icons: they share the
        /// loader and its pending count, so the PANEL ICONS row still waits for
        /// them, but a failed preview must not read as a failed icon face.</summary>
        private int _panePreviewsSvg;
        private int _panePreviewsFailed;
        private int _paneBuild;

        /// <summary>One plan leaf, as this shell reads it. Values and static strings are the core's.</summary>
        private sealed record PaneLeaf(
            string Path, string Type, string Id, double X, double Y, double W, double H,
            Dictionary<string, string> Values, Dictionary<string, string> Static,
            Dictionary<string, string> Display, PaneOptions? Options, PaneItems? Items,
            SliderTrack? Track = null, IReadOnlyList<string>? Events = null,
            PanelWire.LeafParts? Parts = null, bool? Selected = null, double WordSize = PanelWire.DefaultWordSize)
        {
            /// <summary>What a control is made from, but for where it lies and what it shows.</summary>
            internal string Make => $"{Type}|{Id}|{IconName}|{string.Join(",", Events ?? Array.Empty<string>())}|"
                + string.Join(";", Static.OrderBy(kv => kv.Key, StringComparer.Ordinal).Select(kv => $"{kv.Key}={kv.Value}"))
                + "|" + (Items is null ? "" : string.Join(";", Items.Rows.Select(r => $"{r.Kind}={r.Value}={r.Label}")));
            internal string? Value(string key) => Values.TryGetValue(key, out var v) ? v : null;
            internal string? Literal(string key) => Static.TryGetValue(key, out var v) ? v : null;

            /// <summary>
            /// W2b-9: the core's own formatted display string for a bind key, or
            /// null when it sent none. NULL AND EMPTY ARE DIFFERENT ANSWERS here:
            /// see `PanelWire.DisplayText`.
            /// </summary>
            internal string? Shown(string key) => Display.TryGetValue(key, out var v) ? v : null;

            /// <summary>
            /// The name this leaf's glyph is looked up under. The RULE lives in
            /// `PanelWire.IconName` so the desktop-less runner drives it; an
            /// `icon` node names its glyph under `name`, not `icon`.
            /// </summary>
            internal string? IconName => PanelWire.IconName(
                Value("bind.icon"), Literal("icon"), Literal("name"), Type);
        }

        // The window's paints, which follow the appearance (`Paints`).
        private Microsoft.UI.Xaml.Media.SolidColorBrush _paneInkBrush => _w._paints.Ink;
        private Microsoft.UI.Xaml.Media.SolidColorBrush _paneMutedBrush => _w._paints.Muted;
        private Microsoft.UI.Xaml.Media.SolidColorBrush _paneCheckedFill => _w._paints.Checked;
        private Microsoft.UI.Xaml.Media.SolidColorBrush _paneCheckedEdge => _w._paints.Accent;
        // An unselected option cell's fill: CLEAR, never null. A null
        // background is not hit-testable, so a press would fall through to
        // the pane beneath and send nothing (measured live on #434's grid).
        private readonly Microsoft.UI.Xaml.Media.SolidColorBrush _paneClearFill =
            new(Microsoft.UI.Colors.Transparent);

        internal void DrawPane(PanelSnapshot snap)
        {
            _drawW = snap.AvailW > 0 ? snap.AvailW : _availW;
            using var doc = System.Text.Json.JsonDocument.Parse(snap.PlanJson);
            var root = doc.RootElement;
            var leaves = new List<PaneLeaf>();
            foreach (var e in root.GetProperty("leaves").EnumerateArray())
            {
                var rect = e.GetProperty("rect");
                leaves.Add(new PaneLeaf(
                    e.GetProperty("path").GetRawText(),
                    e.GetProperty("type").GetString() ?? "",
                    e.GetProperty("id").GetString() ?? "",
                    rect.GetProperty("x").GetInt64(),
                    rect.GetProperty("y").GetInt64(),
                    rect.GetProperty("w").GetInt64(),
                    rect.GetProperty("h").GetInt64(),
                    Strings(e.GetProperty("values")),
                    Strings(e.GetProperty("static")),
                    Strings(e.GetProperty("display")),
                    // W-b: null when the core sent `null` (no declared list) or an
                    // older core sent no key at all. The two read the same here:
                    // either way there is no list to offer.
                    PanelWire.ReadOptions(e.TryGetProperty("options", out var opts) ? opts.GetRawText() : null),
                    // §1.2: a dropdown's items, read the same way: null is no list.
                    PanelWire.ReadItems(e.TryGetProperty("items", out var its) ? its.GetRawText() : null),
                    // Fork A: a slider's track from the `numbers` channel; null
                    // (no channel, an older core) leaves it a counted placeholder.
                    PanelWire.ReadSliderTrack(e.TryGetProperty("numbers", out var nums) ? nums.GetRawText() : null),
                    // jas §316 (#464): the events the node answers; null from an
                    // older core, which then routes no press on a text.
                    PanelWire.ReadEvents(e.TryGetProperty("events", out var evs) ? evs.GetRawText() : null),
                    // Row 56 (#796): a labelled icon_button's icon and label rects;
                    // null for every other leaf, and from an older core.
                    PanelWire.ReadParts(e.TryGetProperty("parts", out var pts) ? pts.GetRawText() : null,
                                        rect.GetProperty("x").GetInt64(), rect.GetProperty("y").GetInt64()),
                    // jas §927 item 1: a tile's `bind.selected_in` membership, as
                    // the engine resolved it; null on any other leaf.
                    PanelWire.ReadSelected(e),
                    // Row 656: the size that the spec gives the leaf's words.
                    PanelWire.ReadWordSize(e.TryGetProperty("numbers", out var sized) ? sized.GetRawText() : null)));
            }
            var icons = new Dictionary<string, (string Viewbox, string Svg)>();
            foreach (var ic in root.GetProperty("icons").EnumerateObject())
            {
                icons[ic.Name] = (ic.Value.GetProperty("viewbox").GetString() ?? "",
                                  ic.Value.GetProperty("svg").GetString() ?? "");
            }
            var height = root.GetProperty("height").GetInt64();
            // §255: chrome rows carrying `bind.active` (the canvas pane's document
            // tabs) are drawn as boxes behind the leaves. Which one is active is a
            // build input, so a moved active tab rebuilds the pane.
            var boxes = PanelWire.ActiveBoxes(snap.PlanJson) ?? new List<PanelWire.ActiveBox>();
            // jas §612: the layout containers that answer events (a row, a
            // select square) get a hit surface beneath their children.
            var hits = PanelWire.HitBoxes(snap.PlanJson) ?? new List<PanelWire.HitBox>();
            var frames = PanelWire.Frames(snap.PlanJson) ?? new List<PanelWire.HitBox>();

            // The panel id is part of the signature: two panels with the same
            // leaves would otherwise keep controls that address the wrong panel.
            // So is the appearance: an icon is drawn in its ink.
            var signature = snap.PanelId + "\n" + _w._paints.Name + "\n" + string.Join("\n", leaves.Select(l =>
                $"{l.Path}|{l.Type}|{l.Id}|{l.X},{l.Y},{l.W},{l.H}|{l.IconName}|"
                + string.Join(";", l.Static.OrderBy(kv => kv.Key, StringComparer.Ordinal)
                                           .Select(kv => $"{kv.Key}={kv.Value}"))
                // W-b: a list control's ITEMS are built once, so a changed list
                // must rebuild. The selection is not in it: it moves every tick
                // and is applied in place.
                + "|" + (l.Options?.Signature ?? "")
                + "|" + (l.Track?.ToString() ?? "")))
                + "\n" + string.Join("\n", boxes)
                + "\n" + string.Join("\n", frames.Select(f => $"{f.Path}|{f.X},{f.Y},{f.W},{f.H}|{f.Border}"))
                + "\n" + string.Join("\n", hits.Select(h => $"{h.Path}|{h.Id}|{h.X},{h.Y},{h.W},{h.H}|{string.Join(",", h.Events)}|{h.Section}|{h.Folded}"));
            var rebuilt = signature != _paneSignature;
            var samePanel = _paneDrawnPanel == snap.PanelId;
            _paneDrawnPanel = snap.PanelId;
            _paneHits = hits;
            if (rebuilt) { BuildPane(leaves, icons, height, boxes, frames, hits, samePanel); }
            _paneSignature = signature;
            NamePaneFocus();
            _rowHand.Drawn(hits, _paneCheckedEdge);

            // jas §630: each surface's paint is the plan's `bind.background`
            // NOW (a panel-selected row's highlight), applied every tick.
            foreach (var frame in frames)
            {
                if (_paneFrames.TryGetValue(frame.Path, out var ground)) { ground.Background = SurfaceBrush(frame.Background); }
            }
            foreach (var hit in hits)
            {
                if (_paneSurfaces.TryGetValue(hit.Path, out var face))
                {
                    face.Background = SurfaceBrush(hit.Background);
                    ApplySurfaceBorder(face, hit, report: false);
                }
            }

            // §1.2: a dropdown's flyout is built at every OPEN from the newest
            // plan's items, so a check the core moved is never shown stale and a
            // moved check need not rebuild the pane.
            _paneItems.Clear();
            foreach (var leaf in leaves)
            {
                if (leaf.Items is not null) { _paneItems[leaf.Path] = leaf.Items; }
            }
            TickOpenList();

            var (disabled, @checked, hidden, editing) = (0, 0, 0, 0);
            foreach (var leaf in leaves)
            {
                if (!_paneControls.TryGetValue(leaf.Path, out var el)) { continue; }
                var (d, c, h, ed) = ApplyLeafValues(el, leaf);
                disabled += d;
                @checked += c;
                hidden += h;
                editing += ed;
            }
            // O97 rung C: measured AFTER the values apply, never in BuildPane: the
            // z_index and visibility a tick sets are what the compositor stacks.
            ReportStacking(leaves, hits, snap.Seq);

            // jas §647/#757: a text field this draw shows and the last one did not
            // (F2's rename field) takes the keyboard, as the web's and the Mac's
            // rename inputs do. Without it the field appears and every key goes
            // elsewhere. A field built by this draw is not loaded yet, and Focus
            // refuses an unloaded control (measured: `took=false` one dispatcher
            // turn later), so it is focused on its Loaded.
            var shownInputs = PanelWire.ShownInputs(leaves.Select(l =>
                (l.Path, l.Type, (l.Value("bind.visible") ?? l.Value("visible")) != "false")));
            if (PanelWire.InputToFocus(samePanel ? _paneShownInputs : null, shownInputs) is { } focusPath
                && _paneControls.TryGetValue(focusPath, out var field) && field is Control focusable)
            {
                var panelId = snap.PanelId;
                // Its text is selected, as the web's rename input does
                // (`input.select()`), so typing replaces the old name.
                void Take(string when)
                {
                    var took = focusable.Focus(FocusState.Programmatic);
                    if (took && focusable is TextBox box) { box.SelectAll(); }
                    _w.Report($"PANEL FOCUS panel={panelId} path={focusPath} when={when} "
                            + $"took={(took ? "true" : "false")}");
                }
                if (focusable.IsLoaded) { focusable.DispatcherQueue.TryEnqueue(() => Take("drawn")); }
                else
                {
                    void OnLoaded(object _, RoutedEventArgs __) { focusable.Loaded -= OnLoaded; Take("loaded"); }
                    focusable.Loaded += OnLoaded;
                }
            }
            _paneShownInputs = new HashSet<string>(shownInputs, StringComparer.Ordinal);

            // ⚠️ THE MENU ROW's ARITHMETIC, AND ITS LIMIT: this handler also reads the
            // CURRENT snapshot, so a gap is a coalesce OR a loss. Nothing asserts on
            // it; see `_menuDelivered` for the form that can tell them apart.
            var missed = snap.Seq - _paneDrawnSeq - 1;
            _paneDrawnSeq = snap.Seq;
            _w.Report($"PANEL DRAWN panel={snap.PanelId} seq={snap.Seq} cause={snap.Cause} "
                 + $"missed={(missed > 0 ? missed : 0)} rebuilt={(rebuilt ? "true" : "false")} "
                 + $"controls={_paneControls.Count} disabled={disabled} checked={@checked} hidden={hidden} "
                 + $"editing={editing} "
                 + $"pane-dips={_host.ActualWidth:0}x{_host.ActualHeight:0} "
                 + $"canvas-dips={_w.Canvas.ActualWidth:0}x{_w.Canvas.ActualHeight:0}");

            // #323: the plan bytes this tree was DRAWN from, so a UIA read of the
            // same window is compared against the same selection (the harness's
            // `Compare-SbRenderedTree`). Overwritten at every draw: the newest wins.
            // O97: with SB_PANEL set only that panel's pane writes, so the canvas
            // and the toolbar, which draw after it, no longer overwrite its plan.
            if (PlanOutPath is { } planOut && (_dialog
                    ? PanelWire.DialogWritesPlanOut(snap.PanelId, PlanOutPanel)
                    : PanelWire.WritesPlanOut(snap.PanelId, PlanOutPanel)))
            {
                try
                {
                    System.IO.File.WriteAllText(planOut, snap.PlanJson);
                    _w.Report($"PLAN OUT panel={snap.PanelId} seq={snap.Seq} bytes={snap.PlanJson.Length}");
                }
                catch (Exception ex)
                {
                    _w.Report($"RUSTFAIL PLAN OUT panel={snap.PanelId} seq={snap.Seq} -- {ex.GetType().Name}: {ex.Message}");
                }
            }
        }

        /// <summary>`SB_PANEL`, the one pane whose plan `SB_PLAN_OUT` takes; null when unset.</summary>
        private static readonly string? PlanOutPanel = Environment.GetEnvironmentVariable("SB_PANEL");

        /// <summary>`SB_PLAN_OUT`, resolved beside the exe when relative; null when unset.</summary>
        private static readonly string? PlanOutPath =
            Environment.GetEnvironmentVariable("SB_PLAN_OUT") is { Length: > 0 } v
                ? System.IO.Path.Combine(AppContext.BaseDirectory, v)
                : null;

        private static Dictionary<string, string> Strings(System.Text.Json.JsonElement map)
        {
            var d = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var kv in map.EnumerateObject())
            {
                d[kv.Name] = kv.Value.ValueKind == System.Text.Json.JsonValueKind.String
                    ? kv.Value.GetString() ?? ""
                    : kv.Value.GetRawText();
            }
            return d;
        }

        /// <summary>What each drawn control was made from, by plan path (<see cref="PaneLeaf.Make"/>).</summary>
        private readonly Dictionary<string, string> _paneMakes = new();

        /// <summary>The `dropdown` whose list is open now, and the ticks in it.</summary>
        private (Button Button, string Path, List<(ToggleMenuFlyoutItem Item, string? Value)> Ticks)? _openList;

        /// <summary>
        /// The control on the drawn panel that a new drawing leaves in its place: the
        /// text field that has the keyboard, or the button whose list is open. Null
        /// when there is none, or when the new plan has another control there.
        /// </summary>
        private (FrameworkElement El, string Path)? KeptControl(List<PaneLeaf> leaves)
        {
            if (_rowHand.Ground.Host is not { XamlRoot: { } root } host) { return null; }
            FrameworkElement? el = _openList is { } open ? open.Button : FocusManager.GetFocusedElement(root) as TextBox;
            if (el is null || !ReferenceEquals(el.Parent, host)) { return null; }
            foreach (var (path, drawn) in _paneControls)
            {
                if (!ReferenceEquals(drawn, el)) { continue; }
                return leaves.Any(l => l.Path == path && _paneMakes.TryGetValue(path, out var make) && l.Make == make) ? (el, path) : null;
            }
            return null;
        }

        private PanelHost NewHost()
        {
            var host = new PanelHost();
            // jas §373: the panel content id, so a UI Automation driver finds
            // the panel first and a widget id inside it (a widget id is unique
            // within its panel, not across panels).
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(host, _paneDrawnPanel);
            host.PointerMoved += (_, e) =>
            {
                var at = e.GetCurrentPoint(host).Position;
                HoverRow(RowWire.RowAt(_paneHits, at.X, at.Y)?.Path);
            };
            host.PointerExited += (_, _) => HoverRow(null);
            return host;
        }

        // A button that is QUIET (`bind.quiet`: the open lock of an unlocked row)
        // is there all the time and takes its press, but is seen only while the
        // pointer is over its row or the keyboard is on it.
        private readonly Dictionary<string, Button> _quiet = new();
        private readonly HashSet<Button> _quietHeard = new();
        private IReadOnlyList<PanelWire.HitBox> _paneHits = new List<PanelWire.HitBox>();
        private string? _quietRow;

        private void Quieten(Button button, string path, bool quiet)
        {
            var row = FieldWire.RowOf(path);
            if (!quiet) { _quiet.Remove(row); button.Opacity = 1; return; }
            _quiet[row] = button;
            if (_quietHeard.Add(button))
            {
                button.GotFocus += (_, _) => button.Opacity = 1;
                button.LostFocus += (_, _) => button.Opacity = _quiet.ContainsKey(row) && row != _quietRow ? 0 : 1;
            }
            button.Opacity = row == _quietRow || button.FocusState != FocusState.Unfocused ? 1 : 0;
        }

        private void HoverRow(string? row)
        {
            if (row == _quietRow) { return; }
            var left = _quietRow;
            _quietRow = row;
            if (left is not null && _quiet.TryGetValue(left, out var old) && old.FocusState == FocusState.Unfocused) { old.Opacity = 0; }
            if (row is not null && _quiet.TryGetValue(row, out var now)) { now.Opacity = 1; }
        }

        /// <summary>
        /// Build every control, each at its canonical rect, and report what was
        /// built. A leaf type this shell has no control for is drawn as a muted
        /// `[type]` placeholder and COUNTED, never dropped.
        /// </summary>
        private void BuildPane(List<PaneLeaf> leaves, Dictionary<string, (string Viewbox, string Svg)> icons, long height,
                               List<PanelWire.ActiveBox> boxes, List<PanelWire.HitBox> frames, List<PanelWire.HitBox> hits, bool samePanel)
        {
            _paneBuild++;

            _paneIconsPending = 0;
            _paneIconsSvg = 0;
            _paneIconsText = 0;
            _paneIconsFailed = 0;
            _panePreviewsSvg = 0;
            _panePreviewsFailed = 0;

            // The field that a person is writing in, or the button whose list is
            // open, STAYS on the panel while all around it is drawn anew: taken
            // off it, the field would lose the keyboard at every letter that a
            // search narrows the rows with, and the list would close at a tick.
            var kept = samePanel ? KeptControl(leaves) : null;
            var host = kept is null ? NewHost() : _rowHand.Ground.Host!;
            (host.Width, host.Height, host.Margin) = (_drawW, height, new Thickness(_pad));
            for (var i = host.Children.Count - 1; i >= 0; i--)
            {
                if (!ReferenceEquals(host.Children[i], kept?.El)) { host.Children.RemoveAt(i); }
            }
            // It is the last child until its own turn, so each comes to lie where
            // it would on a new panel.
            var waits = kept is not null;
            void Put(UIElement child)
            {
                if (ReferenceEquals(child, kept?.El)) { waits = false; return; }
                if (waits) { host.Children.Insert(host.Children.Count - 1, child); } else { host.Children.Add(child); }
            }
            _paneControls.Clear();
            _paneMakes.Clear();
            _optionLists.Clear();
            _paneSurfaces.Clear();
            _quiet.Clear();
            _quietHeard.Clear();
            _quietRow = null;
            // §255: a row's box goes in first, so its leaves draw over it. The
            // active one takes the checked look a toggle has; another is outlined.
            foreach (var box in boxes)
            {
                var face = new Border
                {
                    Width = box.W,
                    Height = box.H,
                    Background = box.Active ? _paneCheckedFill : null,
                    BorderBrush = box.Active ? _paneCheckedEdge : _paneMutedBrush,
                    BorderThickness = box.Active ? new Thickness(1, 1, 1, 0) : new Thickness(0, 0, 1, 0),
                    IsHitTestVisible = false,
                };
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(face, box.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(face, box.Y);
                Put(face);
            }
            // Under the surfaces: a frame, or the ground of a row, that takes no press.
            _paneFrames.Clear();
            foreach (var frame in frames)
            {
                var face = new Border { Width = frame.W, Height = frame.H, Background = SurfaceBrush(frame.Background), IsHitTestVisible = false };
                if (PanelWire.SurfaceBorder(frame.Border) is { } edge)
                {
                    face.BorderThickness = new Thickness(edge.Width);
                    face.BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0xFF, edge.R, edge.G, edge.B));
                }
                _paneFrames[frame.Path] = face;
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(face, frame.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(face, frame.Y);
                Put(face);
            }
            // jas §612: a container that answers events gets a transparent hit
            // surface, added BEFORE the leaves so a child's own control wins the
            // press. It sends only what the plan says the node answers.
            foreach (var hit in hits)
            {
                var surface = new HitSurface
                {
                    Width = hit.W,
                    Height = hit.H,
                    Background = SurfaceBrush(hit.Background),
                };
                ApplySurfaceBorder(surface, hit, report: true);
                if (hit.Section is { } name)
                {
                    var header = hit;
                    surface.Children.Add(SectionHeader(name, hit.Folded));
                    (surface.Press, surface.Folded) = (() => PressRow(header), hit.Folded);
                }
                _paneSurfaces[hit.Path] = surface;
                if (hit.Id.Length > 0) { Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(surface, hit.Id); }
                // Row 309b: the Name a screen reader speaks is the plan summary (or
                // empty); the plan path, the harness's key, is the HelpText.
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(surface, PanelWire.SurfaceName(hit));
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetHelpText(surface, PanelWire.SurfaceHelpText(hit.Path));
                var (hitId, hitPath) = (hit.Id, hit.Path);
                if (PanelWire.RoutesEvent(hit.Events, hitId, hitPath, "click"))
                {
                    var row = hit;
                    surface.Tapped += (_, _) => PressRow(row);
                }
                if (PanelWire.RoutesEvent(hit.Events, hitId, hitPath, "double_click"))
                {
                    surface.DoubleTapped += (_, _) => SendPane(hitId, "double_click", null, hitPath);
                }
                // Row 257 D4: a right-tap sends the row's `secondary_press` (the
                // spec decides the selection), then READS the row's menu, which
                // the queue runs after the press; the flyout opens where the
                // pointer was, from the engine's entries alone.
                if (PanelWire.RoutesEvent(hit.Events, hitId, hitPath, "secondary_press") && hitPath is { Length: > 0 } rowPath)
                {
                    var anchor = surface;
                    surface.RightTapped += (_, e) =>
                    {
                        e.Handled = true;
                        _rowMenuAnchor = (rowPath, anchor, e.GetPosition(anchor));
                        SendPane(hitId, "secondary_press", null, rowPath);
                        _w._canvas.RowMenu(new RowMenuCmd { PanelId = _paneDrawnPanel, Path = rowPath, Via = "hand" });
                    };
                }
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(surface, hit.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(surface, hit.Y);
                Put(surface);
            }
            // flask §656: THE PANE'S FOCUS, as the canvas has `CanvasFocus`. A
            // surface is a Border and cannot take the keyboard, so a press on a
            // row left it wherever it was, and a redraw that replaced the focused
            // control (the dock's tab) handed it to the next tab stop, the Layers
            // search box: every arrow key, F2 and Ctrl+A went into its text. A
            // row press focuses this one-pixel, invisible, unhittable control
            // inside the panel's host, so a key bubbles to the panel's door
            // (`PanelKeyTarget`) as from any control of the panel.
            // Whether Tab stops here, and its name: `NamePaneFocus` (row 746).
            _paneFocus = new FocusPlace();
            // ...and a key a scrolling dock would take on its way up goes through
            // the window's own route here, before the scroller sees it
            // (`PanelKeys.BeforeScroller`). Handled, so it is not routed twice.
            _paneFocus.PreviewKeyDown += (s, e) =>
            {
                uint code = e.Key switch
                {
                    Windows.System.VirtualKey.Up => JasCore.KeyArrowUp,
                    Windows.System.VirtualKey.Down => JasCore.KeyArrowDown,
                    Windows.System.VirtualKey.Left => JasCore.KeyArrowLeft,
                    Windows.System.VirtualKey.Right => JasCore.KeyArrowRight,
                    Windows.System.VirtualKey.Home => JasCore.KeyHome,
                    Windows.System.VirtualKey.End => JasCore.KeyEnd,
                    _ => 0,
                };
                if (!PanelKeys.BeforeScroller(code)) { return; }
                _w.OnKeyDown(s, e);
                e.Handled = true;
            };
            Put(_paneFocus);
            // The toolbar's buttons sit at the TOP of its column, as every port
            // draws a toolbar. The dock keeps its placement (unchanged here).
            if (_topAligned) { host.VerticalAlignment = VerticalAlignment.Top; }
            // ⚠️ `toggles` COUNTS BOTH BOOLEAN KINDS since W2b-9, so its name now
            // understates its population -- ask what a count is a count OF before
            // quoting this row. It is NOT renamed: nothing parses these fields (only
            // a synthetic fixture string in `harness_selftest.ps1` carries them), the
            // vocabulary is read by eye on the Windows box, and `BOOLEAN_KINDS` is COMPLETE at
            // {toggle, checkbox} -- so the field can never drift further from its name.
            // `inputs` is in the same position: since W-b it counts the text inputs
            // {number_input, length_input} AND the list kinds {select, combo_box,
            // icon_select}, which are INPUT_KINDS in the same contract (a `commit`
            // carrying text). `optionsRefused` counts option rows this shell could
            // not read, so a list shown short is never shown silently.
            var (texts, buttons, inputs, toggles, glyphs, unmaterialized, unaddressable) = (0, 0, 0, 0, 0, 0, 0);
            var optionsRefused = 0;
            var (menus, itemsRefused) = (0, 0);
            var swatches = 0;
            var spacers = 0;
            var separators = 0;
            var (previews, previewEmpty) = (0, 0);
            var gradients = 0;
            var textClicks = 0;
            // jas §941: `placeholder` leaves drawn as the web draws them.
            var placeholders = 0;
            foreach (var leaf in leaves)
            {
                FrameworkElement el;
                if (kept is { } k && k.Path == leaf.Path)
                {
                    // Counted as its kind is below.
                    el = k.El;
                    if (el is TextBox) { inputs++; } else { menus++; }
                    goto placed;
                }
                switch (leaf.Type)
                {
                    // A `text` is a label unless the plan says it answers `click`
                    // (jas §316): an Artboards row's number and name select the
                    // row. The kind does not decide; `text-clicks` counts them.
                    case "text":
                        texts++;
                        var label = new TextBlock
                        {
                            FontSize = leaf.WordSize,
                            Foreground = _paneInkBrush,
                            TextTrimming = TextTrimming.CharacterEllipsis,
                            TextWrapping = TextWrapping.NoWrap,
                        };
                        // Row 656: the words stand in the middle of their place,
                        // beside the middle of their field. The label is given its
                        // place's whole height below, where an alignment has
                        // nothing left to centre in, so the room over a line goes
                        // above it in halves; the line is measured, on any words.
                        label.Text = "X";
                        label.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
                        if (PanelWire.HasLines(leaf.H, label.DesiredSize.Height)) { label.TextWrapping = TextWrapping.Wrap; }
                        else { label.Padding = new Thickness(0, PanelWire.WordsTop(leaf.H, label.DesiredSize.Height), 0, 0); }
                        label.Text = "";
                        if (PanelWire.RoutesPress(leaf.Events, leaf.Id, leaf.Path))
                        {
                            textClicks++;
                            var (textId, textPath) = (leaf.Id, leaf.Path);
                            label.Tapped += (_, _) => OnPaneClick(textId, textPath);
                        }
                        // flask §656: a text that does not answer `click` passes
                        // its press to the row around it (a Layers name: a click
                        // selects the row, a double-click below renames).
                        else if (PanelWire.PressTarget(hits, leaf.Path) is { } row)
                        {
                            label.Tapped += (_, _) => PressRow(row);
                        }
                        // jas §612: a text answering `double_click` (the Layers
                        // name starts a rename) routes it, by the same rule.
                        if (PanelWire.RoutesEvent(leaf.Events, leaf.Id, leaf.Path, "double_click"))
                        {
                            var (dblId, dblPath) = (leaf.Id, leaf.Path);
                            label.DoubleTapped += (_, _) => SendPane(dblId, "double_click", null, dblPath);
                        }
                        el = label;
                        break;

                    // A bare `icon` is decoration: no id, no bind, no click. It
                    // is NOT counted in `unaddressable` -- see BuildIcon.
                    case "icon":
                        glyphs++;
                        el = BuildIcon(leaf, icons);
                        break;

                    case "icon_button":
                        buttons++;
                        if (!PanelWire.Clickable(leaf.Type, leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildIconButton(leaf, icons);
                        break;

                    // S1 (the dialog door, design §3): a text `button`. Every
                    // dialog's OK/Cancel/Save/Discard is one, and two panels
                    // (opacity, concepts) use it. Its event is `click`; a
                    // dialog's buttons carry no id, so the plan path is the
                    // address (#420), and the count reads the same predicate.
                    case "button":
                        buttons++;
                        if (!PanelWire.Clickable(leaf.Type, leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildTextButton(leaf);
                        break;

                    // A swatch is a filled square whose colour the core sends as
                    // `bind.color` (STATUS-flask §110: 228 of Swatches' 234 leaves
                    // were placeholders). NOT a Button: ApplyLeafValues' Button arm
                    // clears Background on every draw, which would wipe the colour.
                    // A library tile has NO id (the template repeats per colour);
                    // its plan path addresses it, so the count reads the same
                    // predicate as the tap (STATUS-flask §114: 216 of 228 drew
                    // and sent nothing while this read the id alone).
                    case "color_swatch":
                        swatches++;
                        if (!PanelWire.Addressable(leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildSwatch(leaf);
                        break;

                    // A brush tile's preview: the drawing the core sends in
                    // `display` (preview.svg + preview.viewbox), loaded as an icon
                    // is. A brush type with no preview is an EMPTY tile, counted
                    // as `preview-empty`, which is what the web port shows too.
                    case "brush_preview":
                        previews++;
                        el = BuildBrushPreview(leaf, ref previewEmpty);
                        break;

                    // jas 887 item 16: an element's preview (the Layers row's
                    // `lp_preview`) is an EMPTY white square with a 1-DIP border,
                    // as the web (`renderer.rs` `render_element_preview`: #fff,
                    // 1px border) and the Mac (`YamlPanelBodyView.swift`
                    // `renderElementPreview`: white, gray 1pt stroke) draw it. Its
                    // size is the plan's rect. Row 52 (jas 910): inside it, the
                    // core's `thumbnail.svg`, fitted with its aspect kept; a row
                    // the core sent none for stays blank, counted preview-empty.
                    case "element_preview":
                        previews++;
                        el = BuildElementPreview(leaf, ref previewEmpty);
                        break;

                    // The gradient slider (the 10-20 sitting, item 6: it was a
                    // `[gradient_slider]` placeholder). ApplyLeafValues draws it
                    // from `bind.stops`; its gestures (council 10-21 ⑤, node 3b)
                    // are BuildGradientSlider's.
                    case "gradient_slider":
                        gradients++;
                        el = BuildGradientSlider(leaf);
                        break;

                    // jas 917: a preset-strip tile (gradient.yaml `grad_tiles_row`),
                    // one library gradient. A tile has NO id (the foreach repeats
                    // it), so its plan path addresses it, as a library swatch's
                    // does; ApplyLeafValues draws `bind.gradient` on every draw.
                    case "gradient_tile":
                        gradients++;
                        if (!PanelWire.Addressable(leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildGradientTile(leaf);
                        break;

                    // A `length_input` is this control too: the person types TEXT
                    // and the core parses it by the widget's kind. What differs is
                    // the DISPLAY, and the core now sends that ready-made.
                    // A `text_input` is the same box: the core's `parse_commit`
                    // keeps its text verbatim (Color's hex, Layers' search, the
                    // artboard rename), and it was a `[text_input]` placeholder
                    // until 2026-10-12 (measured live: `cp_hex` a TextBlock).
                    case "number_input":
                    case "length_input":
                    case "text_input":
                        inputs++;
                        // A field a `foreach` stamps out (Concepts' param rows) has
                        // NO id; its plan path addresses it, as a library swatch's
                        // does (STATUS-flask §563 finding I).
                        if (!PanelWire.Addressable(leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildNumberInput(leaf);
                        break;

                    // A `checkbox` is this control too. The spec's own table puts
                    // both in ONE contract -- `BOOLEAN_KINDS = {toggle, checkbox}`,
                    // reached by PRESS_EVENTS -- and the plan carries the same keys
                    // for each (`bind.checked`, `label`, `summary`), so the builder
                    // and the applier below are already right for it.
                    case "toggle":
                    case "checkbox":
                        toggles++;
                        if (!PanelWire.Addressable(leaf.Id, leaf.Path)) { unaddressable++; }
                        el = BuildToggle(leaf, icons);
                        break;

                    // §1.2: a `dropdown` is a MENU BUTTON (`items` + a `behavior`),
                    // not a selector: it binds no value. The core sends its items
                    // as kinds with each toggle's check; with no `items` channel it
                    // stays a counted placeholder.
                    case "dropdown":
                        if (leaf.Items is null)
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        menus++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        itemsRefused += leaf.Items.Refused;
                        el = BuildDropdown(leaf, icons);
                        break;

                    // W-b: the three list kinds, from the plan's `options` channel.
                    // ⛔ ONLY WHEN THE CORE SENT A LIST, or `combo_box`'s free entry
                    // (`grad_stop_location_combo` declares no options and is typed
                    // into). A `select` with no list is a counted placeholder: a
                    // ComboBox built from the resolved value alone draws, counts
                    // as built, and cannot select anything.
                    // ⛔ PLAIN LABELS, NOT `case "select" when …`: the kind-label
                    // gate reads a bare quoted case label, and a guarded one is invisible
                    // to it (measured: 8 labels read of 10).
                    case "select":
                    case "icon_select":
                    case "combo_box":
                        if (leaf.Options is null && leaf.Type != "combo_box")
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        optionsRefused += leaf.Options?.Refused ?? 0;
                        el = BuildChoice(leaf, icons);
                        break;

                    // FORK A (#384): a `slider` is an input kind. The track is the
                    // plan's `numbers`; with none it stays a counted placeholder,
                    // never a guessed 0..100. A RELEASE commits the dragged number
                    // as text; the engine parses, clamps and snaps it.
                    case "slider":
                        if (leaf.Track is null)
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        el = BuildSlider(leaf, leaf.Track);
                        break;

                    // FORK B2 (#394): the colour bar is an input kind. Held, it sends
                    // `change` with the POINT under the pointer; the release sends
                    // `commit` with the release point. The engine maps the point to a
                    // colour (`color_util::color_bar_rgb`) and clamps it; the shell
                    // does neither, so it draws no picture of its own.
                    // Finding 13, step 4: the Color Picker's strip and field are the
                    // same kind of surface: the engine's picture (`display.picture`,
                    // H mode only), the strip sending ONE number `v`, the field `u,v`
                    // (<see cref="PanelWire.PickerPoint"/>), through the dialog door.
                    case "color_bar":
                    case "color_hue_bar":
                    case "color_gradient":
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        el = BuildColorBar(leaf);
                        break;

                    // S3 (jas §282, #429): a `radio` is a check kind -- its own
                    // `bind.checked`, a `click` that runs its `on_check`. The
                    // exclusivity is the YAML's (each radio binds its own
                    // condition), so no two shell radios share a group.
                    case "radio":
                        toggles++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        el = BuildRadio(leaf);
                        break;

                    // A `radio_group` is an option kind: one radio per planned
                    // option row, checked by the row's `selected`, a press
                    // sending `toggle` with the option's id. With no rows it is
                    // a counted placeholder, as a `select` with no list is.
                    case "radio_group":
                        if (leaf.Options is not { Items.Count: > 0 })
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        optionsRefused += leaf.Options.Refused;
                        el = BuildRadioGroup(leaf, leaf.Options);
                        break;

                    // #431: an `icon_button_group` is an input kind: one icon
                    // button per option row, the `selected` one filled, a press
                    // sending `commit` with the option's value. With no rows it
                    // is a counted placeholder, as a `select` with no list is.
                    case "icon_button_group":
                        if (leaf.Options is not { Items.Count: > 0 })
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        optionsRefused += leaf.Options.Refused;
                        el = BuildIconGroup(leaf, leaf.Options, icons);
                        break;

                    // #434: a `reference_point_widget` is an input kind whose
                    // rows are its kind's anchors; a square grid of cells, the
                    // `selected` one filled, a press sending `commit` with the
                    // anchor. A row count that is not a square is a placeholder.
                    case "reference_point_widget":
                        if (leaf.Options is not { Items.Count: > 0 } || PanelWire.GridColumns(leaf.Options.Items.Count) is not { } columns)
                        {
                            unmaterialized++;
                            el = Placeholder(leaf.Type);
                            break;
                        }
                        inputs++;
                        if (leaf.Id.Length == 0) { unaddressable++; }
                        optionsRefused += leaf.Options.Refused;
                        el = BuildAnchorGrid(leaf, leaf.Options, columns);
                        break;

                    // S3 (jas §279): a `separator` is a 1-DIP rule across the
                    // middle of its rect, in the direction the rect runs. No
                    // event, no value; an empty rect is counted and drawn empty.
                    case "separator":
                        separators++;
                        el = BuildSeparator(leaf);
                        break;

                    // jas §941 (row 169 slice 3): a `placeholder` is drawn as the
                    // web's `render_placeholder` draws it, `[summary]`, with its
                    // `bind.checked` highlight, `bind.disabled` dim and declared
                    // click (ApplyLeafValues). Generic: no widget id is read.
                    case "placeholder":
                        placeholders++;
                        el = BuildPlaceholder(leaf);
                        break;

                    case "page_preview":
                        el = new PagePreview(leaf.Id, leaf.Literal("summary") ?? "", _paneInkBrush, _paneMutedBrush, sheet => SendPane(leaf.Id, "commit", sheet, leaf.Path));
                        break;

                    // A `spacer` is layout-only flex: the plan already gave it
                    // its room, and it draws nothing in any port. Counted, never
                    // drawn as a `[spacer]` placeholder.
                    case "spacer":
                        spacers++;
                        el = new Border();
                        break;

                    default:
                        unmaterialized++;
                        el = Placeholder(leaf.Type);
                        break;
                }
            placed:
                // The RENDERED tree's identity (docs/TESTING.md section 5 item 2): the
                // widget id, exactly the string the Mac app gives the same widget
                // (`.accessibilityIdentifier(element["id"])`); none when it has none.
                if (leaf.Id.Length > 0)
                {
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(el, leaf.Id);
                }
                // Row 317a: a leaf with no visible label of its own is named for a
                // screen reader by its plan summary (PanelWire.LeafNameKinds).
                if (PanelWire.LeafName(leaf.Type, leaf.Literal("summary"), leaf.Literal("label")) is { } leafName)
                {
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(el, leafName);
                }
                // Rows 331/332 (jas STATUS-flask 1131, 1134): a decoration kind
                // (icon, separator, spacer: PanelWire.DecorationKinds, pinned to
                // leaf_name_kinds.yaml's `decoration` column) is drawn but reaches
                // no screen reader. One rule for every kind; BuildIcon marks only
                // its children, which Raw on this host does not hide.
                if (PanelWire.IsDecoration(leaf.Type)) { HideFromReaders(el); }
                el.Width = leaf.W;
                el.Height = leaf.H;
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(el, leaf.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(el, leaf.Y);
                if (el is TextBox && leaf.Options is { Items.Count: > 0 } common) { el.Width = FieldWire.Without(leaf.W, OptionListWidth); }
                else { common = null; }
                Put(el);
                if (common is not null) { Put(BuildOptionList(leaf, common)); }
                if (leaf.Shown("corner") == "true") { Put(Corner(leaf)); }
                _paneControls[leaf.Path] = el;
                _paneMakes[leaf.Path] = leaf.Make;
            }
            // Row 119: a rebuild REPLACES the host, so the control holding the
            // keyboard (the Layers eye a click just cycled) leaves the tree and
            // WinUI hands the keyboard to the next tab stop, the toolbar's: a
            // Ctrl+Z after an eye click then missed the panel's door. A keyboard
            // that was in this pane stays in it, on the new host's focus control,
            // unless the draw has already put it somewhere in the new host (the
            // rename field F2 shows).
            var keptKeyboard = !_dialog && KeyboardWithin(_scroll.Content as DependencyObject);
            _rowHand.Ground.Host = host;
            _scroll.Content = _rowHand.Ground;
            if (keptKeyboard && _paneFocus is { } carried)
            {
                void Carry(object _, RoutedEventArgs __)
                {
                    carried.Loaded -= Carry;
                    if (!KeyboardWithin(host)) { carried.Take(FocusState.Programmatic); }
                }
                carried.Loaded += Carry;
            }

            // O97 rung B: a control whose content passes its plan rect is CLIPPED
            // (sitting findings 14 and 15: a radio and a slider below their
            // templates' heights). Each descendant's rendered rect is transformed
            // into the leaf's own coordinates, so a Viewbox's scale counts (#770).
            // ⛔ ONLY A DESCENDANT THAT DRAWS COUNTS (flask STATUS 734, measured):
            // over EVERY descendant the arm flagged ~45 healthy leaves on all 16
            // panels (a ComboBox's empty template margin, a CheckBox's invisible
            // part) and read finding 15's regression BYTE-IDENTICAL to its fix,
            // because the spilling part was an invisible body. A part draws when
            // it paints a visible brush (a fill, a stroke with width, a border
            // with thickness), is text, or is an image; a subtree at opacity 0 or
            // not visible is skipped. `clip-walked=` counts the descendants
            // examined: a walk run before the templates applied sees none, and the
            // harness refuses that as NOT RUN rather than read it as "nothing
            // clipped". `clip-drawn=` counts the parts whose bounds were judged.
            // A leaf is CLIPPED when one drawing part is LOST: under half its area
            // inside the plan rect (PanelWire.ClipLost, from flask STATUS 735's
            // part measurements). Spill alone is not a loss: a fixed slider's
            // thumb halo spills 2 DIP and draws whole.
            host.UpdateLayout();
            var clipRows = new List<string>();
            var clipWalked = 0;
            var clipDrawn = 0;
            static bool Shows(Microsoft.UI.Xaml.Media.Brush? b) =>
                b is not null && b.Opacity > 0
                && (b is not Microsoft.UI.Xaml.Media.SolidColorBrush sc || sc.Color.A > 0);
            static bool AnySide(Thickness t) => t.Left > 0 || t.Top > 0 || t.Right > 0 || t.Bottom > 0;
            static bool Draws(FrameworkElement fe) => fe switch
            {
                Microsoft.UI.Xaml.Shapes.Shape sh => Shows(sh.Fill) || (Shows(sh.Stroke) && sh.StrokeThickness > 0),
                Border bd => Shows(bd.Background) || (Shows(bd.BorderBrush) && AnySide(bd.BorderThickness)),
                Panel pn => Shows(pn.Background),
                ContentPresenter cp => Shows(cp.Background) || (Shows(cp.BorderBrush) && AnySide(cp.BorderThickness)),
                TextBlock tb => !string.IsNullOrEmpty(tb.Text),
                Image => true,
                _ => false,
            };
            foreach (var leaf in leaves)
            {
                if (!_paneControls.TryGetValue(leaf.Path, out var cel)) { continue; }
                var bounds = new List<(double X, double Y, double W, double H)>();
                var pending = new Stack<DependencyObject>();
                pending.Push(cel);
                while (pending.Count > 0)
                {
                    var node = pending.Pop();
                    var n = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(node);
                    for (var i = 0; i < n; i++)
                    {
                        var child = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(node, i);
                        if (child is FrameworkElement fe)
                        {
                            if (fe.Visibility != Visibility.Visible || fe.Opacity <= 0) { continue; }
                            clipWalked++;
                            if (Draws(fe))
                            {
                                clipDrawn++;
                                var r = fe.TransformToVisual(cel).TransformBounds(
                                    new Windows.Foundation.Rect(0, 0, fe.ActualWidth, fe.ActualHeight));
                                bounds.Add((r.X, r.Y, r.Width, r.Height));
                            }
                        }
                        pending.Push(child);
                    }
                }
                if (PanelWire.ClipLost(leaf.W, leaf.H, bounds) is { } over)
                {
                    var who = leaf.Id.Length > 0 ? leaf.Id : leaf.Path;
                    clipRows.Add($"PANEL CLIPPED panel={_paneDrawnPanel} build={_paneBuild} id={who} "
                        + $"plan={PanelWire.ClipSizeText(leaf.W, leaf.H)} over={PanelWire.ClipOverText(over)}");
                }
            }

            // `glyphs=` is a NEW field, and adding one is safe MEASURED rather than
            // assumed: `harness_common.ps1` reads this row BY NAME (`Get-SbField`)
            // and asserts only `leaves` and `controls`; nothing sums the category
            // counters, and the self-test's row is an INPUT to that parser.
            _w.Report($"PANEL BUILT panel={_paneDrawnPanel} build={_paneBuild} leaves={leaves.Count} texts={texts} text-clicks={textClicks} "
                 + $"buttons={buttons} inputs={inputs} toggles={toggles} glyphs={glyphs} swatches={swatches} spacers={spacers} separators={separators} previews={previews} preview-empty={previewEmpty} gradients={gradients} "
                 + $"unmaterialized={unmaterialized} boxes={boxes.Count} boxes-active={boxes.Count(b => b.Active)} "
                 + $"unaddressable={unaddressable} icon-loads={_paneIconsPending} icon-text={_paneIconsText} "
                 + $"options-refused={optionsRefused} menus={menus} items-refused={itemsRefused} surfaces={hits.Count} "
                 + $"clipped={clipRows.Count} clip-walked={clipWalked} clip-drawn={clipDrawn} placeholders={placeholders}");
            foreach (var row in clipRows) { _w.Report(row); }
            if (_paneIconsPending == 0) { ReportPaneIcons(); }
        }

        /// <summary>
        /// S3: a `radio`. A press puts the face back to the core's last answer
        /// and sends `click` (<see cref="PanelWire.RadioEvent"/>); the next plan
        /// shows what the core decided. ⛔ ITS OWN GroupName: WinUI groups
        /// radios that share a parent and unchecks the others itself, which
        /// would be the shell deciding the YAML's exclusivity.
        /// </summary>
        private RadioButton BuildRadio(PaneLeaf leaf)
        {
            var radio = new RadioButton
            {
                Content = leaf.Literal("label") ?? "",
                FontSize = 12,
                MinWidth = 0,
                MinHeight = 0,
                GroupName = "radio:" + leaf.Path,
                Padding = new Thickness(8, 0, 0, 0),
                VerticalContentAlignment = VerticalAlignment.Center,
            };
            // The template stands the circle in a row of 32 DIP, as a number and not
            // as a resource: in the plan's lower row its lower half was cut off.
            radio.Loaded += (_, _) =>
            {
                if (PanelWire.RadioScale(leaf.H) is not null && TemplatePart<FrameworkElement>(radio, "OuterEllipse") is { } circle
                    && Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(circle) is Grid row) { row.Height = leaf.H; }
            };
            var (id, path) = (leaf.Id, leaf.Path);
            radio.Click += (_, _) =>
            {
                radio.IsChecked = radio.Tag is true;
                var (ev, value) = PanelWire.RadioEvent("radio", "");
                SendPane(id, ev, value, path);
            };
            return radio;
        }

        /// <summary>S3: a `radio_group`'s option radios, side by side, each in
        /// its own GroupName for the reason <see cref="BuildRadio"/> gives.</summary>
        private RadioGroupRow BuildRadioGroup(PaneLeaf leaf, PaneOptions options)
        {
            var row = new RadioGroupRow { Orientation = Orientation.Horizontal, Spacing = 6 };
            var (id, path) = (leaf.Id, leaf.Path);
            foreach (var option in options.Items)
            {
                var radio = new RadioButton
                {
                    Content = PanelWire.RadioFace(option),
                    FontSize = 12,
                    MinWidth = 0,
                    MinHeight = 0,
                    GroupName = "radio:" + path + ":" + option.Value,
                    Tag = option.Selected,
                };
                if (PanelWire.OptionName(option.Label, leaf.Literal("summary")) is { } radioName)
                {
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(radio, radioName);
                }
                var value = option.Value;
                radio.Click += (_, _) =>
                {
                    radio.IsChecked = radio.Tag is true;
                    var (ev, v) = PanelWire.RadioEvent("radio_group", value);
                    SendPane(id, ev, v, path);
                };
                // Finding 14: in a row shorter than the template's fixed 32 DIP
                // the circle was cut; a Viewbox the plan's height scales it whole.
                if (PanelWire.RadioScale(leaf.H) is { } scale)
                {
                    row.Children.Add(new Viewbox
                    {
                        Height = PanelWire.RadioNaturalHeight * scale,
                        Stretch = Microsoft.UI.Xaml.Media.Stretch.Uniform,
                        Child = radio,
                    });
                }
                else { row.Children.Add(radio); }
            }
            return row;
        }

        /// <summary>
        /// #431: an `icon_button_group`'s buttons, side by side and square
        /// (<see cref="PanelWire.GroupCellSide"/>). Each face is its row's icon
        /// from the plan's `icons` map, or the row's label when it names none
        /// the map holds (counted as `icon-text`). A press sends `commit` with
        /// the row's value; the next plan's `selected` fills the chosen button.
        /// </summary>
        private IconGroupRow BuildIconGroup(PaneLeaf leaf, PaneOptions options,
                                            Dictionary<string, (string Viewbox, string Svg)> icons)
        {
            var side = PanelWire.GroupCellSide(leaf.W, leaf.H, options.Items.Count);
            // 4 DIP apart and as wide as the plan has room for, if that is no narrower.
            var wide = (leaf.W - 4.0 * (options.Items.Count - 1)) / options.Items.Count;
            var row = new IconGroupRow { Orientation = Orientation.Horizontal, Spacing = wide >= side ? 4 : 0 };
            var (id, path) = (leaf.Id, leaf.Path);
            foreach (var option in options.Items)
            {
                var btn = new Button
                {
                    Width = wide >= side ? wide : side,
                    Height = side,
                    MinWidth = 0,
                    MinHeight = 0,
                    Padding = new Thickness(0),
                    BorderThickness = new Thickness(1),
                    BorderBrush = _w._paints.Edge,
                    CornerRadius = new CornerRadius(2),
                    Background = option.Selected ? _paneCheckedFill : _paneClearFill,
                    HorizontalContentAlignment = HorizontalAlignment.Center,
                    VerticalContentAlignment = VerticalAlignment.Center,
                    Content = new TextBlock { Text = option.Label, FontSize = 8, TextTrimming = TextTrimming.CharacterEllipsis },
                };
                if (PanelWire.OptionName(option.Label, leaf.Literal("summary")) is { } optionName)
                {
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(btn, optionName);
                }
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(btn, option.Selected ? "selected" : "");
                ToolTipService.SetToolTip(btn, option.Label);
                var value = option.Value;
                btn.Click += (_, _) => SendPane(id, "commit", value, path);
                if (option.Icon is { } name && icons.TryGetValue(name, out var def))
                {
                    _paneIconsPending++;
                    LoadIcon(btn, def.Viewbox, def.Svg, side, _paneBuild);
                }
                else
                {
                    _paneIconsText++;
                }
                row.Children.Add(btn);
            }
            return row;
        }

        /// <summary>
        /// #434: a `reference_point_widget`'s cells, one per anchor row, placed
        /// row by row (<see cref="PanelWire.GridCell"/>). Each cell is named by
        /// its row's label; a press sends `commit` with the row's value, and the
        /// next plan's `selected` fills the cell the core chose and gives it the
        /// automation status `selected`, so a screen reader hears the choice.
        /// </summary>
        private AnchorGrid BuildAnchorGrid(PaneLeaf leaf, PaneOptions options, int columns)
        {
            var grid = new AnchorGrid();
            for (var i = 0; i < columns; i++)
            {
                grid.RowDefinitions.Add(new RowDefinition());
                grid.ColumnDefinitions.Add(new ColumnDefinition());
            }
            var (id, path) = (leaf.Id, leaf.Path);
            for (var i = 0; i < options.Items.Count; i++)
            {
                var option = options.Items[i];
                var cell = new Button
                {
                    MinWidth = 0,
                    MinHeight = 0,
                    Padding = new Thickness(0),
                    Margin = new Thickness(1),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    BorderThickness = new Thickness(1),
                    BorderBrush = _w._paints.Edge,
                    CornerRadius = new CornerRadius(1),
                    Background = option.Selected ? _paneCheckedEdge : _paneClearFill,
                };
                if (PanelWire.OptionName(option.Label, leaf.Literal("summary")) is { } cellName)
                {
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(cell, cellName);
                }
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(cell, option.Selected ? "selected" : "");
                var (row, column) = PanelWire.GridCell(i, columns);
                Grid.SetRow(cell, row);
                Grid.SetColumn(cell, column);
                var value = option.Value;
                cell.Click += (_, _) => SendPane(id, "commit", value, path);
                grid.Children.Add(cell);
            }
            return grid;
        }

        /// <summary>S3: a `separator`'s rule, centred in its rect (<see cref="PanelWire.SeparatorRule"/>).</summary>
        private Grid BuildSeparator(PaneLeaf leaf)
        {
            var host = new SeparatorRuleHost { IsHitTestVisible = false };
            var rule = PanelWire.SeparatorRule(leaf.Literal("orientation"), leaf.W, leaf.H);
            if (rule is null) { return host; }
            host.Children.Add(new Border
            {
                Background = _paneMutedBrush,
                Width = rule == "horizontal" ? double.NaN : 1,
                Height = rule == "horizontal" ? 1 : double.NaN,
                HorizontalAlignment = rule == "horizontal" ? HorizontalAlignment.Stretch : HorizontalAlignment.Center,
                VerticalAlignment = rule == "horizontal" ? VerticalAlignment.Center : VerticalAlignment.Stretch,
            });
            return host;
        }

        /// <summary>
        /// jas §941 (row 169 slice 3): a `placeholder` leaf, as the web's
        /// `render_placeholder` draws it: its `[summary]` (else `[type]`) in the
        /// muted colour, centred. ApplyLeafValues draws `bind.checked` (a 2px
        /// inset outline) and `bind.disabled` (0.5 opacity) on every draw. A
        /// press is sent as `click`, with the pointer's modifiers
        /// (<see cref="SendPane"/>), only when the plan says the node answers it
        /// and it is not disabled at the press (<see cref="PanelWire.PlaceholderSendsClick"/>).
        /// Row 664: a placeholder that declares a `preview` shows the picture the
        /// core sends for it, on the picture's own ground, and no words.
        /// </summary>
        private PlaceholderTile BuildPlaceholder(PaneLeaf leaf)
        {
            var tile = new PlaceholderTile
            {
                Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
                BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            };
            if (leaf.Literal("summary") is { Length: > 0 } tip) { ToolTipService.SetToolTip(tile, tip); }
            if (PanelWire.ShowsPicture(leaf.Literal("preview")))
            {
                tile.Host = PictureHost();
                tile.Ground = new Border
                {
                    BorderBrush = _paneMutedBrush,
                    BorderThickness = new Thickness(1),
                    IsHitTestVisible = false,
                    Child = tile.Host,
                };
                tile.Children.Add(tile.Ground);
            }
            else
            {
                tile.Children.Add(new TextBlock
                {
                    Text = PanelWire.PlaceholderText(leaf.Literal("summary"), leaf.Type),
                    FontSize = 12,
                    Foreground = _paneMutedBrush,
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                });
            }
            var (id, path, events) = (leaf.Id, leaf.Path, leaf.Events);
            if (PanelWire.RoutesEvent(events, id, path, "click"))
            {
                tile.Tapped += (_, _) =>
                {
                    if (PanelWire.PlaceholderSendsClick(events, id, path, tile.Disabled)) { OnPaneClick(id, path); }
                };
            }
            return tile;
        }

        /// <summary>A kind this shell does not draw: a muted `[type]`, COUNTED by the caller, never dropped.</summary>
        private TextBlock Placeholder(string type) => new()
        {
            Text = $"[{type}]",
            FontSize = 10,
            Foreground = _paneMutedBrush,
        };

        /// <summary>
        /// A `brush_preview`: no id, no bind, no click (the tile around it carries
        /// the click). Its face is the core's drawing, through the icon loader; a
        /// leaf the core sent no drawing for stays empty and is counted.
        /// </summary>
        private ContentControl BuildBrushPreview(PaneLeaf leaf, ref int empty)
        {
            var host = new ContentControl
            {
                IsTabStop = false,   // WinUI's own is true: a picture stopped Tab (row 746)
                HorizontalContentAlignment = HorizontalAlignment.Center,
                VerticalContentAlignment = VerticalAlignment.Center,
                IsHitTestVisible = false,
            };
            if (PanelWire.Preview(leaf.Shown("preview.viewbox"), leaf.Shown("preview.svg")) is { } p)
            {
                _paneIconsPending++;
                LoadIcon(host, p.Viewbox, p.Svg, leaf.W, _paneBuild, preview: true, height: leaf.H);
            }
            else
            {
                empty++;
            }
            return host;
        }

        /// <summary>
        /// An `element_preview` (the Layers row's `lp_preview`): a white square with
        /// a 1-DIP border, as the web and the Mac draw it, holding the core's
        /// `thumbnail.svg` (<see cref="PanelWire.Thumbnail"/>) fitted inside, its
        /// aspect kept. No thumbnail is the blank square, counted in `empty`.
        /// A <see cref="PreviewTile"/>, so the square reaches the UIA tree (a
        /// `Border` has no automation peer: O97 read it ABSENT, jas 11-18).
        /// </summary>
        private PreviewTile BuildElementPreview(PaneLeaf leaf, ref int empty)
        {
            var host = PictureHost();
            if (PanelWire.Thumbnail(leaf.Shown("thumbnail.svg")) is null) { empty++; }
            // Row 338 (jas STATUS-flask 1140; flask 1139): `element_preview` is a
            // decoration kind, so the leaf loop's rule hides the tile returned
            // below. Raw hides an element, not its children, so the content host
            // and the Image LoadIcon swaps into it are marked here, as BuildIcon
            // marks its own. Marked after LoadIcon: an Image it set before its
            // first await is caught now, and one set later by the callback.
            if (PanelWire.IsDecoration(leaf.Type))
            {
                HideFromReaders(host);
                HideFromReaders(host.Content as UIElement);
                host.RegisterPropertyChangedCallback(ContentControl.ContentProperty,
                    (s, _) => HideFromReaders(((ContentControl)s).Content as UIElement));
            }
            var tile = new PreviewTile
            {
                Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.White),
                BorderBrush = _paneMutedBrush,
                BorderThickness = new Thickness(1),
            };
            tile.Children.Add(host);
            tile.Host = host;
            return tile;
        }

        /// <summary>What holds a tile's picture: centred, and no press is its own.</summary>
        private static ContentControl PictureHost() => new()
        {
            IsTabStop = false,   // WinUI's own is true: a picture stopped Tab (row 746)
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
            IsHitTestVisible = false,
        };

        /// <summary>
        /// Give a tile the picture the core sends now. A picture moves with the
        /// drawing and with the selection, and no rebuild follows either, so this
        /// runs on every draw and loads only a picture that is another. A load that
        /// ends after a newer one has begun is dropped.
        /// </summary>
        private void ShowPicture(IPictureTile tile, PaneLeaf leaf)
        {
            if (tile.Host is not { } host) { return; }
            if (tile.Ground is { } ground)
            {
                ground.Background = SurfaceBrush(leaf.Shown("thumbnail.ground"));
            }
            var doc = PanelWire.Thumbnail(leaf.Shown("thumbnail.svg"));
            if (tile.Picture == doc) { return; }
            tile.Picture = doc;
            if (doc is null) { host.Content = null; return; }
            _paneIconsPending++;
            LoadIcon(host, "", "", leaf.W < leaf.H ? leaf.W : leaf.H, _paneBuild, preview: true, document: doc,
                     current: () => tile.Picture == doc);
        }

        /// <summary>
        /// jas 917: a `gradient_tile`, a bordered tile filled on every draw from
        /// `bind.gradient` (<see cref="GradientTileBrush"/>). A tap sends the
        /// leaf's `click` by its plan path; the engine runs the tile's `set`s. A
        /// tile with neither an id nor a path is counted unaddressable and sends
        /// nothing.
        /// </summary>
        private SwatchTile BuildGradientTile(PaneLeaf leaf)
        {
            var tile = new SwatchTile { BorderBrush = _paneMutedBrush, BorderThickness = new Thickness(1) };
            var id = leaf.Id;
            var path = leaf.Path;
            if (PanelWire.Addressable(id, path)) { tile.Tapped += (_, _) => OnPaneClick(id, path); }
            return tile;
        }

        /// <summary>
        /// jas 917: a tile's ramp. Linear at the gradient's angle
        /// (<see cref="GradientTileWire.Ends"/>) or radial, each stop at its
        /// location with its opacity as alpha, as the web's CSS background draws
        /// it. A gradient the tile cannot read is the muted fill, never a guess.
        /// </summary>
        private Microsoft.UI.Xaml.Media.Brush GradientTileBrush(string? json, double w, double h)
        {
            if (GradientTileWire.Read(json) is not { } g) { return _paneMutedBrush; }
            var stops = new Microsoft.UI.Xaml.Media.GradientStopCollection();
            foreach (var st in g.Stops)
            {
                var c = PanelWire.SwatchColor(st.Color);
                stops.Add(new Microsoft.UI.Xaml.Media.GradientStop
                {
                    Color = c is { } k
                        ? Microsoft.UI.ColorHelper.FromArgb((byte)Math.Round(255 * st.Opacity / 100), k.R, k.G, k.B)
                        : Microsoft.UI.Colors.Gray,
                    Offset = st.Location / 100,
                });
            }
            if (g.Type == "radial")
            {
                var radial = new Microsoft.UI.Xaml.Media.RadialGradientBrush();
                foreach (var st in stops) { radial.GradientStops.Add(st); }
                return radial;
            }
            var (sx, sy, ex, ey) = GradientTileWire.Ends(g.Angle, w, h);
            return new Microsoft.UI.Xaml.Media.LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(sx, sy),
                EndPoint = new Windows.Foundation.Point(ex, ey),
                GradientStops = stops,
            };
        }

        /// <summary>
        /// A `color_swatch`: a bordered square, filled on every draw by
        /// ApplyLeafValues from `bind.color`. A tap sends the leaf's `click` by its
        /// plan path, like every other control; a leaf with neither an id nor a
        /// plan path is counted unaddressable and sends nothing
        /// (<see cref="PanelWire.Addressable"/>). Double-click is not routed here.
        /// </summary>
        private SwatchTile BuildSwatch(PaneLeaf leaf)
        {
            var swatch = new SwatchTile { BorderBrush = _paneMutedBrush, BorderThickness = new Thickness(1) };
            var summary = leaf.Literal("summary");
            if (!string.IsNullOrEmpty(summary)) { ToolTipService.SetToolTip(swatch, summary); }
            var id = leaf.Id;
            var path = leaf.Path;
            // Row 752: one with a click of its own is a button: a Tab stop that
            // Space and Enter press, and a Button to UI Automation. One in a list
            // (`bind.selected_in`) is pressed by the mouse alone, as before.
            if (PanelWire.SwatchIsButton(leaf.Events, id, path, leaf.Value("bind.selected_in")))
            {
                swatch.Press = () => OnPaneClick(id, path);
                swatch.UseSystemFocusVisuals = true;
                swatch.Tapped += (_, _) => swatch.PressIfAlive();
                swatch.KeyDown += (_, e) =>
                {
                    if (e.Key is not (Windows.System.VirtualKey.Space or Windows.System.VirtualKey.Enter)) { return; }
                    e.Handled = true;
                    swatch.PressIfAlive();
                };
            }
            else if (PanelWire.Addressable(id, path)) { swatch.Tapped += (_, _) => OnPaneClick(id, path); }
            // The 10-30 sitting: a swatch tile's double-click (Swatch Options) and
            // the toolbar fill/stroke swatch's (the Color Picker) sent only a click.
            // Routed as hit-surfaces and labels already route it.
            if (PanelWire.RoutesEvent(leaf.Events, id, path, "double_click"))
            {
                swatch.DoubleTapped += (_, _) => { if (!swatch.Dead) { SendPane(id, "double_click", null, path); } };
            }
            return swatch;
        }

        /// <summary>
        /// The gradient slider (WIDGET_EVENTS.md §The stops kind). A press on a
        /// stop's circle is `press {index}` and on a pair's diamond `press_midpoint
        /// {pair}` (each with the pointer's `location`, for the grab), and the
        /// POINTER IS CAPTURED on the surface, since a drag off
        /// the 24 DIP rect is how a stop is removed; each move is then `drag
        /// {location, dy}` (or `drag_midpoint {location}`) and the lift `release`
        /// (`release_midpoint`). A press on the bar itself is `add {location}`.
        /// Each crosses as a `PanelClickCmd` with <see cref="PanelClickCmd.Gesture"/>
        /// set, so it writes the panel-click row every pane act writes.
        ///
        /// ⛔ IT COMPUTES NO STEP OF THE LAW: the parameters are the pointer's DIPs
        /// through <see cref="GradientSliderWire.Point"/>, and every stop it draws
        /// is the plan's. Which marker was pressed is which shape took the press.
        ///
        /// A key the table names (<see cref="GradientSliderWire.KeyName"/>) on the
        /// focused slider is a `key` gesture, and is HANDLED, so the window's key
        /// handler (`OnKeyDown`, which sends arrows and Delete to the engine)
        /// never also sees it; any other key bubbles on. A press on a
        /// marker or the bar focuses the slider.
        ///
        /// ⚠️ NOT WIRED: a capture LOST
        /// without a lift (the window deactivated mid-drag) sends nothing: the
        /// press snapshot stays in the engine's store until the next press
        /// replaces it, as in the web port. A slider with no id is drawn only.
        /// </summary>
        private GradientSliderSurface BuildGradientSlider(PaneLeaf leaf)
        {
            var slider = new GradientSliderSurface { Widget = leaf.Id, PlanPath = leaf.Path };
            if (leaf.Literal("summary") is { Length: > 0 } tip) { ToolTipService.SetToolTip(slider, tip); }
            if (!PanelWire.Addressable(leaf.Id, leaf.Path))
            {
                slider.IsHitTestVisible = false;
                return slider;
            }
            void Track(Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e, bool lift)
            {
                if (slider.Held is not { } held || slider.Geometry is not { } g) { return; }
                var at = e.GetCurrentPoint(slider).Position;
                var (location, dy) = GradientSliderWire.Point(g, at.X, at.Y);
                var stop = held == "stop";
                var gesture = (stop, lift) switch
                {
                    (true, false) => "drag",
                    (true, true) => "release",
                    (false, false) => "drag_midpoint",
                    (false, true) => "release_midpoint",
                };
                var p = new Dictionary<string, object> { ["location"] = location };
                if (stop) { p["dy"] = dy; }
                if (lift)
                {
                    slider.Held = null;
                    slider.ReleasePointerCapture(e.Pointer);
                }
                e.Handled = true;
                SendGesture(slider, gesture, p);
                // jas STATUS-flask 974: a double marked on this press is sent
                // AFTER its release, as the contract orders.
                if (lift && slider.Double.TakeOnRelease(true)
                    && GradientSliderWire.DoublePress(slider.LastHeld, slider.HeldIndex) is { } dp)
                {
                    SendGesture(slider, "double_press", dp);
                }
            }
            slider.PointerMoved += (_, e) => Track(e, false);
            slider.PointerReleased += (_, e) => Track(e, true);
            slider.PointerCaptureLost += (_, _) => slider.Held = null;
            slider.IsTabStop = true;
            slider.KeyDown += (_, e) =>
            {
                if (GradientSliderWire.KeyName(e.Key.ToString()) is not { } key) { return; }
                e.Handled = true;
                SendGesture(slider, "key", new Dictionary<string, object>
                {
                    ["key"] = key,
                    ["shift"] = IsKeyDown(Windows.System.VirtualKey.Shift),
                });
            };
            return slider;
        }

        /// <summary>A press on the bar: the slider's `add` at the pointer's location.</summary>
        private void AddAt(GradientSliderSurface slider, GradientSliderWire.Layout g, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
        {
            e.Handled = true;
            slider.LastPress = null;
            slider.Focus(FocusState.Pointer);
            var at = e.GetCurrentPoint(slider).Position;
            SendGesture(slider, "add", new Dictionary<string, object> { ["location"] = GradientSliderWire.Point(g, at.X, at.Y).Location });
        }

        /// <summary>
        /// A press on one of the slider's markers: select it, hold it, capture
        /// the pointer. It carries the pointer's `location` too, so the engine
        /// moves the marker by how far the pointer moves, never to the pointer
        /// (a click off its centre moves nothing; flask §519).
        /// </summary>
        private void PressMarker(GradientSliderSurface slider, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e,
                                 string held, string gesture, string key, int at)
        {
            if (slider.Geometry is not { } g) { return; }
            e.Handled = true;
            slider.Held = held;
            slider.LastHeld = held;
            slider.HeldIndex = at;
            slider.Focus(FocusState.Pointer);
            slider.CapturePointer(e.Pointer);
            var point = e.GetCurrentPoint(slider);
            var down = point.Position;
            // jas STATUS-flask 974: the second press on the same stop inside the
            // system's double-click time and rectangle marks a double, sent after
            // this press's release. A third press starts a new pair.
            if (held == "stop")
            {
                var now = new GradientSliderWire.Press(at, point.Timestamp, down.X, down.Y);
                var scale = slider.XamlRoot?.RasterizationScale ?? 1.0;
                var (sx, sy) = DoubleClickMetrics.HalfRectPx();
                if (GradientSliderWire.IsDouble(slider.LastPress, now, DoubleClickMetrics.TimeMs(), sx / scale, sy / scale))
                {
                    slider.Double.OnDoubleTapped(true);
                    slider.LastPress = null;
                }
                else { slider.LastPress = now; }
            }
            else { slider.LastPress = null; }
            SendGesture(slider, gesture, new Dictionary<string, object>
            {
                [key] = at,
                ["location"] = GradientSliderWire.Point(g, down.X, down.Y).Location,
            });
        }

        /// <summary>
        /// The gradient slider's picture, the web's layout scaled into the plan's
        /// rect (`render_gradient_slider` draws it 44 px tall; the plan gives 24):
        /// a diamond per pair across the top, the bar previewing the stops, and
        /// a circle per stop along the bottom, each at its `location`. The
        /// selected stop or midpoint is edged in the checked colour. Stops that do
        /// not parse, or fewer than two, draw a grey bar and no markers.
        /// </summary>
        private void DrawGradientSlider(GradientSliderSurface slider, PaneLeaf leaf)
        {
            slider.Surface.Children.Clear();
            double h = leaf.H;
            // A rect too small to hold a bar draws nothing and takes no gesture.
            slider.Geometry = GradientSliderWire.LayoutOf(leaf.W, h);
            if (slider.Geometry is not { } g) { return; }
            var (r, d, barTop, barW, barH) = (g.R, g.D, g.BarTop, g.BarW, g.BarH);
            double At(double loc) => GradientSliderWire.At(g, loc);
            var live = slider.IsHitTestVisible;
            Microsoft.UI.Xaml.Media.SolidColorBrush Brush(string hex, double opacity) =>
                PanelWire.SwatchColor(hex) is { } c
                    ? new(Microsoft.UI.ColorHelper.FromArgb((byte)Math.Round(255 * opacity / 100), c.R, c.G, c.B))
                    : _paneMutedBrush;
            var stops = GradientSliderWire.Stops(leaf.Value("bind.stops"));
            var bar = new Microsoft.UI.Xaml.Shapes.Rectangle { Width = barW, Height = barH, Stroke = _paneMutedBrush, StrokeThickness = 1 };
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(bar, r);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(bar, barTop);
            slider.Surface.Children.Add(bar);
            if (stops is null || stops.Count < 2) { bar.Fill = _paneMutedBrush; return; }
            if (live)
            {
                bar.PointerPressed += (_, e) => AddAt(slider, g, e);
            }
            var preview = new Microsoft.UI.Xaml.Media.LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(0, 0.5),
                EndPoint = new Windows.Foundation.Point(1, 0.5),
            };
            foreach (var st in stops)
            {
                preview.GradientStops.Add(new Microsoft.UI.Xaml.Media.GradientStop
                {
                    Color = Brush(st.Color, st.Opacity).Color,
                    Offset = st.Location / 100,
                });
            }
            bar.Fill = preview;
            var stopAt = GradientSliderWire.Index(leaf.Value("bind.selected_stop_index"));
            var midAt = GradientSliderWire.Index(leaf.Value("bind.selected_midpoint_index"));
            for (var i = 0; i + 1 < stops.Count; i++)
            {
                var diamond = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Width = d, Height = d,
                    Fill = i == midAt ? _paneCheckedEdge : _paneMutedBrush,
                    RenderTransformOrigin = new Windows.Foundation.Point(0.5, 0.5),
                    RenderTransform = new Microsoft.UI.Xaml.Media.RotateTransform { Angle = 45 },
                };
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(diamond, At(GradientSliderWire.MidpointLocation(stops[i], stops[i + 1])) - d / 2);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(diamond, 0);
                diamond.IsHitTestVisible = false;
                slider.Surface.Children.Add(diamond);
            }
            if (live)
            {
                // The diamonds' one target (desk AED): the band above the bar,
                // from the drawn corner's top (it overhangs the rect, flask
                // §533: WinUI delivers a press there) down to the bar, each
                // diamond a thumb wide, the nearer one on an overlap. Layout
                // rounding can lay the band's bottom pixel row over the bar's
                // top one, so a press there that no diamond takes is the
                // bar's `add`, as if the band were not there (§533).
                var overhang = GradientSliderWire.DiamondOverhang(g);
                var band = new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Width = leaf.W, Height = barTop + overhang,
                    Fill = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0x00, 0x00, 0x00, 0x00)),
                };
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(band, 0);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(band, -overhang);
                slider.Surface.Children.Add(band);
                band.PointerPressed += (_, e) =>
                {
                    var at = e.GetCurrentPoint(slider).Position;
                    if (GradientSliderWire.MidpointAt(g, stops, at.X, at.Y) is { } pair) { PressMarker(slider, e, "midpoint", "press_midpoint", "pair", pair); }
                    else if (at.Y >= barTop) { AddAt(slider, g, e); }
                };
            }
            for (var i = 0; i < stops.Count; i++)
            {
                var dot = new Microsoft.UI.Xaml.Shapes.Ellipse
                {
                    Width = 2 * r, Height = 2 * r,
                    Fill = Brush(stops[i].Color, stops[i].Opacity),
                    Stroke = i == stopAt ? _paneCheckedEdge : _paneMutedBrush,
                    StrokeThickness = i == stopAt ? 2 : 1,
                };
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(dot, At(stops[i].Location) - r);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(dot, h - 2 * r);
                slider.Surface.Children.Add(dot);
                var index = i;
                if (live) { dot.PointerPressed += (_, e) => PressMarker(slider, e, "stop", "press", "index", index); }
            }
        }

        /// <summary>
        /// A swatch as <see cref="FieldWire.FaceOf"/> has it: a colour, white with the
        /// red diagonal for none, a dashed edge for a slot with nothing in it, and the
        /// stroke's as a ring around nothing. Selected, it has the accent's outline, and
        /// a ring stays the ring that it is, as on the web.
        /// </summary>
        private void PaintSwatch(SwatchTile swatch, PaneLeaf leaf)
        {
            var face = FieldWire.FaceOf(leaf.Shown("face") ?? leaf.Value("bind.color"), leaf.Shown("hollow") == "true");
            var paint = SwatchBrush(face.Colour);
            swatch.Background = face.Ring > 0 ? _paneClearFill : paint;
            ApplyTileOutline(swatch, leaf.Selected);
            if (face.Ring > 0) { (swatch.BorderThickness, swatch.BorderBrush) = (new Thickness(face.Ring), paint); }
            swatch.Children.Clear();
            if (face.Crossed)
            {
                var inside = FieldWire.Without(leaf.W, 2 * swatch.BorderThickness.Left);
                swatch.Children.Add(new Microsoft.UI.Xaml.Shapes.Line
                {
                    X1 = 0, Y1 = inside, X2 = inside, Y2 = 0, StrokeThickness = inside * 0.08, IsHitTestVisible = false,
                    Stroke = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Red),
                });
            }
            if (face.Dashed && leaf.Selected != true)
            {
                swatch.BorderThickness = new Thickness(0);
                swatch.Children.Add(new Microsoft.UI.Xaml.Shapes.Rectangle
                {
                    Stroke = _paneMutedBrush, StrokeThickness = 1, StrokeDashArray = new() { 3, 3 }, IsHitTestVisible = false,
                });
            }
        }

        /// <summary>The fill for a swatch: its colour, or TRANSPARENT when the core
        /// sent none (an empty slot), never black -- see PanelWire.SwatchColor.</summary>
        private static Microsoft.UI.Xaml.Media.SolidColorBrush SwatchBrush(string? hex) =>
            PanelWire.SwatchColor(hex) is { } c
                ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0xFF, c.R, c.G, c.B))
                : new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0x00, 0x00, 0x00, 0x00));

        /// <summary>
        /// S1: a text `button`. Its face is <see cref="PanelWire.ButtonLabel"/>,
        /// re-read at every draw (a label can be a template the core resolves),
        /// and a press sends `click` by id or plan path. What the press DOES is
        /// the node's action or behaviors, run by the core.
        /// </summary>
        private Button BuildTextButton(PaneLeaf leaf)
        {
            var btn = new Button
            {
                Padding = new Thickness(6, 0, 6, 0),
                MinWidth = 0,
                MinHeight = 0,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                VerticalContentAlignment = VerticalAlignment.Center,
                Content = new TextBlock
                {
                    FontSize = 12,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                },
            };
            var summary = leaf.Literal("summary");
            if (!string.IsNullOrEmpty(summary)) { ToolTipService.SetToolTip(btn, summary); }
            var (id, path) = (leaf.Id, leaf.Path);
            if (PanelWire.Clickable(leaf.Type, id, path)) { btn.Click += (_, _) => OnPaneClick(id, path); }
            return btn;
        }

        /// <summary>Row 56: the text a labelled face draws beside its icon, or null.</summary>
        private static string? LabelledFaceText(PaneLeaf leaf) =>
            (leaf.Value("bind.label") ?? leaf.Literal("label")) is { Length: > 0 } t ? t : null;

        /// <summary>Row 56: the leaf is drawn as a labelled face (an icon and a
        /// label in the engine's parts), not an icon-only button. The build and the
        /// refresh read the same predicate.</summary>
        private static bool HasLabelledFace(PaneLeaf leaf) => leaf.Parts is not null && LabelledFaceText(leaf) is not null;

        /// <summary>
        /// An `icon_button`: its tooltip is the core's `summary`, its click is the
        /// widget id, and its face is the named icon -- or, stop 4's fallback, the
        /// button's own label or summary text, COUNTED as `icon-text`. Never blank:
        /// the text face is shown first and replaced only by an icon that loaded.
        /// </summary>
        private Button BuildIconButton(PaneLeaf leaf, Dictionary<string, (string Viewbox, string Svg)> icons,
                                       bool sendsClick = true)
        {
            var label = leaf.Literal("label") ?? leaf.Literal("summary") ?? "";
            var btn = new Button
            {
                Padding = new Thickness(0),
                MinWidth = 0,
                MinHeight = 0,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                VerticalContentAlignment = VerticalAlignment.Center,
                Content = new TextBlock
                {
                    Text = label,
                    FontSize = 8,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                },
            };
            var summary = leaf.Literal("summary");
            if (!string.IsNullOrEmpty(summary))
            {
                ToolTipService.SetToolTip(btn, summary);
                // Its face is a picture, so without this an assistive reader
                // (and the harness's UIA hand) finds a button with no name.
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(btn, summary);
            }

            var id = leaf.Id;
            var path = leaf.Path;
            // Finding 1 (#771): a button that answers `mouse_down` is press-and-hold
            // (a toolbar slot's alternates); its click goes through the gate.
            if (PanelWire.RoutesEvent(leaf.Events, id, path, "mouse_down")) { WirePressAndHold(btn, id, path, sendsClick); }
            else if (sendsClick) { btn.Click += (_, _) => OnPaneClick(id, path); }
            // jas 864 item 2: a toolbar tool slot's double-click opens the active
            // tool's options. The plan names the event and the engine runs it
            // (its reply names the dialog), so the shell holds no tool table.
            if (PanelWire.RoutesEvent(leaf.Events, id, path, "double_click"))
            {
                btn.DoubleTapped += (_, _) => SendPane(id, "double_click", null, path);
            }

            // Row 56 (#796): a labelled row (a tool-alternates flyout's) draws the
            // icon, then the label, each in the rect the engine planned for it; the
            // shell lays nothing out. With no parts it stays an icon-only face.
            ContentControl iconHost = btn;
            var iconBox = leaf.W < leaf.H ? leaf.W : leaf.H;
            if (HasLabelledFace(leaf) && leaf.Parts is { } parts && LabelledFaceText(leaf) is { } text)
            {
                var face = new Microsoft.UI.Xaml.Controls.Canvas { Width = leaf.W, Height = leaf.H };
                var icon = new ContentControl
                {
                    Width = parts.Icon.W,
                    Height = parts.Icon.H,
                    IsTabStop = false,
                    HorizontalContentAlignment = HorizontalAlignment.Center,
                    VerticalContentAlignment = VerticalAlignment.Center,
                };
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(icon, parts.Icon.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(icon, parts.Icon.Y);
                face.Children.Add(icon);
                if (parts.Label is { } l)
                {
                    var cell = new Grid { Width = l.W, Height = l.H };
                    cell.Children.Add(new TextBlock
                    {
                        Text = text,
                        FontSize = 12,
                        VerticalAlignment = VerticalAlignment.Center,
                        TextTrimming = TextTrimming.CharacterEllipsis,
                    });
                    Microsoft.UI.Xaml.Controls.Canvas.SetLeft(cell, l.X);
                    Microsoft.UI.Xaml.Controls.Canvas.SetTop(cell, l.Y);
                    face.Children.Add(cell);
                }
                btn.HorizontalContentAlignment = HorizontalAlignment.Left;
                btn.VerticalContentAlignment = VerticalAlignment.Top;
                btn.Content = face;
                iconHost = icon;
                iconBox = parts.Icon.W < parts.Icon.H ? parts.Icon.W : parts.Icon.H;
            }

            var name = leaf.IconName;
            if (name is not null && icons.TryGetValue(name, out var def))
            {
                _paneIconsPending++;
                LoadIcon(iconHost, def.Viewbox, def.Svg, iconBox, _paneBuild);
            }
            else
            {
                // No icon named, or one the workspace does not define
                // (`icons_missing`): the text face stays, by design.
                _paneIconsText++;
            }
            return btn;
        }

        /// <summary>The list of common values at the right end of a number or length field.</summary>
        private const double OptionListWidth = 14;
        private readonly Dictionary<string, Button> _optionLists = new();

        /// <summary>
        /// The field's `options`, beside it: a pick is the value committed as if it
        /// had been typed (WIDGET_EVENTS.md, "Options").
        /// </summary>
        private Button BuildOptionList(PaneLeaf leaf, PaneOptions options)
        {
            var list = new Button
            {
                Width = OptionListWidth, Height = leaf.H, MinWidth = 0, MinHeight = 0, Padding = new Thickness(0),
                BorderThickness = new Thickness(0), Background = _paneClearFill,
                Content = new TextBlock { Text = "\u25BE", FontSize = 9, Foreground = _paneInkBrush },
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(list, leaf.Literal("summary") ?? leaf.Literal("label") ?? "Values");
            if (leaf.Id.Length > 0) { Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(list, leaf.Id + "_list"); }
            var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedRight };
            foreach (var row in options.Rows)
            {
                if (row.Separator) { menu.Items.Add(new MenuFlyoutSeparator()); continue; }
                var item = new MenuFlyoutItem { Text = row.Label, IsEnabled = !row.Off };
                item.Click += (_, _) => SendPane(leaf.Id, "commit", row.Value, leaf.Path);
                menu.Items.Add(item);
            }
            list.Click += (_, _) => menu.ShowAt(list);
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(list, leaf.X + FieldWire.Without(leaf.W, OptionListWidth));
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(list, leaf.Y);
            _optionLists[leaf.Path] = list;
            return list;
        }

        /// <summary>The small triangle of a button that stands for several tools (TOOLS.md).</summary>
        private Microsoft.UI.Xaml.Shapes.Polygon Corner(PaneLeaf leaf)
        {
            const double Side = 5;
            var corner = new Microsoft.UI.Xaml.Shapes.Polygon { Points = { new(Side, 0), new(Side, Side), new(0, Side) }, Fill = _paneInkBrush, IsHitTestVisible = false };
            HideFromReaders(corner);
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(corner, leaf.X + leaf.W - Side);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(corner, leaf.Y + leaf.H - Side);
            return corner;
        }

        /// <summary>The open list's ticks are the newest plan's, not WinUI's guess at a click.</summary>
        private void TickOpenList()
        {
            if (_openList is not { } open || !_paneItems.TryGetValue(open.Path, out var items)) { return; }
            foreach (var (item, value) in open.Ticks)
            {
                item.IsChecked = items.Rows.Any(r => r.Value == value && r.Checked == true);
            }
        }

        /// <summary>
        /// §1.2: a `dropdown`, drawn as its icon button with a menu flyout. The
        /// button sends NOTHING itself (a `click` on an item kind is refused
        /// `WrongEvent`); each menu row sends a pick of its own `value`, `toggle`
        /// or with Alt held `alt_toggle` (WIDGET_EVENTS.md, "Picking a dropdown
        /// item"). The rows are rebuilt at every open from the newest plan
        /// (`_paneItems`): a toggle row shows the core's check, and an unknown
        /// check (null) shows unchecked. An action row whose check the core knows
        /// (the Layers filter's "All", in force when nothing is checked) is drawn
        /// with a tick column too; one it does not know is a plain item. A row's own tick after a click is the
        /// control's guess and is discarded at the next open.
        /// </summary>
        private Button BuildDropdown(PaneLeaf leaf, Dictionary<string, (string Viewbox, string Svg)> icons)
        {
            var btn = BuildIconButton(leaf, icons, sendsClick: false);
            var (id, path) = (leaf.Id, leaf.Path);
            var menu = new MenuFlyout();
            // A pick leaves the list open (WIDGET_EVENTS.md, `dropdown`), with the
            // ticks that the engine's answer gives it; a press beside it closes it.
            var picked = false;
            menu.Closing += (_, e) =>
            {
                e.Cancel = picked;
                picked = false;
            };
            menu.Closed += (_, _) => { if (ReferenceEquals(_openList?.Button, btn)) { _openList = null; } };
            menu.Opening += (_, _) =>
            {
                menu.Items.Clear();
                picked = false;
                var ticks = new List<(ToggleMenuFlyoutItem, string?)>();
                _openList = (btn, path, ticks);
                if (!_paneItems.TryGetValue(path, out var items)) { return; }
                foreach (var row in items.Rows)
                {
                    if (row.Separator)
                    {
                        menu.Items.Add(new MenuFlyoutSeparator());
                        continue;
                    }
                    MenuFlyoutItem item = row.Kind == "toggle" || row.Checked is not null
                        ? new ToggleMenuFlyoutItem { Text = row.Label, IsChecked = row.Checked == true }
                        : new MenuFlyoutItem { Text = row.Label };
                    var value = row.Value;
                    item.Click += (_, _) =>
                    {
                        picked = true;
                        SendPane(id, PanelWire.PickEvent(IsKeyDown(Windows.System.VirtualKey.Menu)), value, path);
                    };
                    if (item is ToggleMenuFlyoutItem tick) { ticks.Add((tick, value)); }
                    menu.Items.Add(item);
                }
            };
            btn.Flyout = menu;
            return btn;
        }

        /// <summary>
        /// A bare `icon`: decoration. The workspace's 15 `icon` nodes carry
        /// EXACTLY `{type, name, style}` -- no id, no bind, and NO TEXT KEY --
        /// measured, against `icon_button`'s 87 nodes carrying `summary` on 86.
        ///
        /// ⛔ SO ITS FAILURE FALLBACK IS A DECISION, NOT A PORT, AND IT IS RULED
        /// (jas, 2026-09-19, r.6e): fall back to the icon's own `name` as TEXT,
        /// counted as `icon-text`, exactly as `icon_button` already does.
        ///   (a) draw nothing        REFUSED -- this shell's README calls an empty
        ///                           pane over a healthy status line "the ambiguous
        ///                           failure this shell refuses"
        ///   (c) a "missing" glyph   REFUSED -- a new vocabulary for a case the
        ///                           shell already answers
        /// It is DELIBERATELY UGLY: a failed icon shows `char_size`. That is the
        /// point -- readable as a defect by anyone looking at the pane, where a
        /// blank space is not, and countable from the row without a screenshot.
        ///
        /// ⛔ NOT `unaddressable`: that counter is for widgets a CLICK could not
        /// name. An `icon` has no click and is never addressable BY DESIGN, so
        /// counting it there would be a standing false alarm.
        /// </summary>
        private ContentControl BuildIcon(PaneLeaf leaf, Dictionary<string, (string Viewbox, string Svg)> icons)
        {
            var name = leaf.IconName;
            var host = new ContentControl
            {
                IsTabStop = false,   // WinUI's own is true: a picture stopped Tab (row 746)
                HorizontalContentAlignment = HorizontalAlignment.Center,
                VerticalContentAlignment = VerticalAlignment.Center,
                Content = new TextBlock
                {
                    Text = name ?? string.Empty,
                    FontSize = 8,
                    Foreground = _paneMutedBrush,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                },
            };
            if (name is not null && icons.TryGetValue(name, out var def))
            {
                _paneIconsPending++;
                LoadIcon(host, def.Viewbox, def.Svg, leaf.W < leaf.H ? leaf.W : leaf.H, _paneBuild);
            }
            else
            {
                // Named nothing, or named an icon the workspace does not define
                // (`icons_missing`): the name stays on screen, by the ruling above.
                _paneIconsText++;
            }
            // Row 331 (jas STATUS-flask 1131): a plain icon is decoration
            // (PanelWire.IsDecoration), so it leaves UIA's control and content
            // views. Raw hides an element but not its children: the leaf loop
            // marks this host with every decoration kind (row 332), and here its
            // text face and the Image LoadIcon swaps in later are marked.
            if (PanelWire.IsDecoration(leaf.Type))
            {
                HideFromReaders(host.Content as UIElement);
                host.RegisterPropertyChangedCallback(ContentControl.ContentProperty,
                    (s, _) => HideFromReaders(((ContentControl)s).Content as UIElement));
            }
            return host;
        }

        /// <summary>
        /// Row 331: takes one element out of UI Automation's control and content
        /// views (Raw), so a screen reader does not stop on it. A null is ignored.
        /// </summary>
        private static void HideFromReaders(UIElement? element)
        {
            if (element is null) { return; }
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAccessibilityView(
                element, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        }

        /// <summary>
        /// Draw a workspace icon through the platform's SVG reader.
        ///
        /// The document is the workspace's own `viewbox` and `svg`, wrapped, with
        /// `currentColor` given the pane's ink both ways -- as the root's `color`
        /// and by substitution, the Swift port's approach -- because whether this
        /// reader honours `currentColor` is read, not measured. A load that does
        /// not SUCCEED leaves the text face and is counted as failed.
        /// </summary>
        // ⛔ `ContentControl`, not `Button`: a bare `icon` widget needs this same
        // loader and is not a button. A Button IS a ContentControl, so the
        // icon_button call site is unchanged and this widens the type rather than
        // duplicating the loader -- the alternative was a second copy of the SVG
        // wrapping, the currentColor substitution and the staleness guard.
        // `document`, when given, is a WHOLE SVG drawn as sent (row 52's element
        // thumbnail): no wrapping, no ink, and `viewbox`/`svg` are unused.
        // `height`, when given, is that of a picture that fills its leaf, whose
        // width is then `box` (a brush's stroke); without one `box` is a square.
        private async void LoadIcon(ContentControl host, string viewbox, string svg, double box, int build, bool preview = false, string? document = null, double? height = null, Func<bool>? current = null)
        {
            var ok = false;
            try
            {
                var markup = document
                           ?? "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"" + viewbox
                           + "\" color=\"" + _w._paints.InkHex + "\">" + svg.Replace("currentColor", _w._paints.InkHex)
                           + "</svg>";
                var bytes = System.Text.Encoding.UTF8.GetBytes(markup);
                using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
                using (var writer = new Windows.Storage.Streams.DataWriter(stream))
                {
                    writer.WriteBytes(bytes);
                    await writer.StoreAsync();
                    writer.DetachStream();
                }
                stream.Seek(0);
                var (wide, high) = PanelWire.PictureSize(box, height ?? box, whole: height is not null);
                // Drawn for the screen's own pixels: without a size this reader
                // draws the picture at its box's units and stretches the result,
                // so a stroke 46 wide was 94 wide in steps.
                var scale = _w.Content?.XamlRoot?.RasterizationScale ?? 1.0;
                var source = new Microsoft.UI.Xaml.Media.Imaging.SvgImageSource
                {
                    RasterizePixelWidth = wide * scale,
                    RasterizePixelHeight = high * scale,
                };
                var status = await source.SetSourceAsync(stream);
                ok = status == Microsoft.UI.Xaml.Media.Imaging.SvgImageSourceLoadStatus.Success;
                if (ok && build == _paneBuild && (current?.Invoke() ?? true))
                {
                    host.Content = new Image
                    {
                        Source = source,
                        Width = wide,
                        Height = high,
                        Stretch = Microsoft.UI.Xaml.Media.Stretch.Uniform,
                    };
                }
                else if (!ok)
                {
                    _w.Report($"PANEL ICON FAILED status={status} -- the text face stays");
                }
            }
            catch (Exception ex)
            {
                _w.Report($"PANEL ICON FAILED {ex.GetType().Name}: {ex.Message} -- the text face stays");
            }
            finally
            {
                // A load finishing for a build that has since been replaced says
                // nothing about the pane on screen, so it is not counted.
                if (build == _paneBuild)
                {
                    if (preview) { if (ok) { _panePreviewsSvg++; } else { _panePreviewsFailed++; } }
                    else if (ok) { _paneIconsSvg++; } else { _paneIconsFailed++; }
                    _paneIconsPending--;
                    if (_paneIconsPending == 0) { ReportPaneIcons(); }
                }
            }
        }

        /// <summary>
        /// O97 rung C (design 2026-10-31 §3, re-priced on flask STATUS 737: no pixel
        /// threshold exists between two renderers, so C reads STRUCTURE). Two arms,
        /// run every draw after the values apply, so a `fill_on_top` toggle that
        /// moves no leaf is read in its new state too.
        ///
        /// DRAW ORDER (finding 12): for each pair of shown leaves that overlap where
        /// one carries `bind.z_index`, <see cref="PanelWire.OverlapProbes"/> names the
        /// leaf the PLAN puts on top; the shell then asks the compositor which of the
        /// two is met first at the overlap's centre
        /// (`VisualTreeHelper.FindElementsInHostCoordinates`, topmost first). That is
        /// what is stacked, not the property this file set. A probe where neither is
        /// met is `z-unresolved`, which the harness refuses as NOT RUN rather than
        /// read as "nothing wrong". `z-planned=` counts the leaves whose plan carries
        /// the key and `z-read=` those whose value the shell could read, so a reader
        /// that read none is not a silent pass.
        ///
        /// BORDER (finding 6): each surface whose plan carries a `bind.border` must
        /// draw one of that width and colour (<see cref="PanelWire.BorderMiss"/>).
        ///
        /// One `PANEL STACKED` row per draw; one `PANEL MISDRAWN` row per miss,
        /// carrying the same `seq=`, so the harness reads the last draw's rows only.
        /// </summary>
        private void ReportStacking(List<PaneLeaf> leaves, List<PanelWire.HitBox> hits, long seq)
        {
            if (_scroll.Content is null || _rowHand.Ground.Host is not { } host) { return; }
            host.UpdateLayout();
            var rows = new List<string>();
            var zPlanned = 0;
            var zRead = 0;
            var shown = new List<(string Who, double X, double Y, double W, double H, int? Z)>();
            var byWho = new Dictionary<string, FrameworkElement>(StringComparer.Ordinal);
            foreach (var leaf in leaves)
            {
                var raw = leaf.Value("bind.z_index");
                int? z = null;
                if (raw is not null)
                {
                    zPlanned++;
                    z = PanelWire.ZIndex(raw);
                    if (z is not null) { zRead++; }
                }
                if (!_paneControls.TryGetValue(leaf.Path, out var el) || el.Visibility != Visibility.Visible) { continue; }
                var who = leaf.Id.Length > 0 ? leaf.Id : leaf.Path;
                // A repeated id (a repeater's rows) keys by path, so two rows never share a control.
                if (byWho.ContainsKey(who)) { who = leaf.Path; }
                byWho[who] = el;
                shown.Add((who, leaf.X, leaf.Y, leaf.W, leaf.H, z));
            }
            var probes = PanelWire.OverlapProbes(shown);
            var unresolved = 0;
            var origin = host.TransformToVisual(null);
            foreach (var p in probes)
            {
                var upper = byWho[p.Upper];
                var lower = byWho[p.Lower];
                string? drawn = null;
                var at = origin.TransformPoint(new Windows.Foundation.Point(p.X, p.Y));
                foreach (var hitEl in Microsoft.UI.Xaml.Media.VisualTreeHelper.FindElementsInHostCoordinates(at, host))
                {
                    DependencyObject? up = hitEl;
                    while (up is not null && up != host && up != upper && up != lower)
                    {
                        up = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(up);
                    }
                    if (up == upper) { drawn = p.Upper; break; }
                    if (up == lower) { drawn = p.Lower; break; }
                }
                var point = PanelWire.ClipSizeText(p.X, p.Y);
                if (drawn is null) { unresolved++; continue; }
                if (drawn != p.Upper)
                {
                    rows.Add($"PANEL MISDRAWN panel={_paneDrawnPanel} seq={seq} kind=zorder id={p.Upper} "
                        + $"under={p.Lower} drawn={drawn} at={point}");
                }
            }
            var bordersJudged = 0;
            foreach (var hit in hits)
            {
                if (string.IsNullOrWhiteSpace(hit.Border)) { continue; }
                bordersJudged++;
                _paneSurfaces.TryGetValue(hit.Path, out var face);
                var t = face?.BorderThickness ?? new Thickness(0);
                (byte R, byte G, byte B)? colour =
                    face?.BorderBrush is Microsoft.UI.Xaml.Media.SolidColorBrush sc && sc.Opacity > 0 && sc.Color.A > 0
                    && face.Visibility == Visibility.Visible
                        ? (sc.Color.R, sc.Color.G, sc.Color.B) : null;
                if (PanelWire.BorderMiss(hit.Border, (t.Left, t.Top, t.Right, t.Bottom), colour) is { } why)
                {
                    var who = hit.Id.Length > 0 ? hit.Id : hit.Path;
                    rows.Add($"PANEL MISDRAWN panel={_paneDrawnPanel} seq={seq} kind=border id={who} path={hit.Path} why={why}");
                }
            }
            _w.Report($"PANEL STACKED panel={_paneDrawnPanel} seq={seq} build={_paneBuild} z-planned={zPlanned} z-read={zRead} "
                 + $"z-probes={probes.Count} z-unresolved={unresolved} borders-judged={bordersJudged} misdrawn={rows.Count}");
            foreach (var row in rows) { _w.Report(row); }
        }

        /// <summary>Stop 4's receipt: how each icon_button's face was drawn, once every load settled.</summary>
        private void ReportPaneIcons() =>
            _w.Report($"PANEL ICONS panel={_paneDrawnPanel} build={_paneBuild} svg={_paneIconsSvg} "
                 + $"text={_paneIconsText} failed={_paneIconsFailed} "
                 + $"icon={(_paneIconsSvg > 0 && _paneIconsText + _paneIconsFailed == 0 ? "SVG" : "TEXT")} "
                 + $"preview-svg={_panePreviewsSvg} preview-failed={_panePreviewsFailed}");

        /// <summary>
        /// Show what the core says about one control. Returns `(disabled, checked,
        /// hidden, editing)` as 0/1 for the row. `editing` is a focused number box
        /// whose text a person has changed and not committed: its text is left
        /// alone, and the core's value is still recorded as the one it shows.
        ///
        /// ⛔ THESE ARE READINGS, NOT EVALUATIONS. Each value is the canonical
        /// string the core resolved; `"true"` is the only true. An unaddressable
        /// button is never enabled, since a click could not name it: no id, or
        /// for a `button` neither id nor plan path (<see cref="PanelWire.Clickable"/>).
        /// </summary>
        private (int Disabled, int Checked, int Hidden, int Editing) ApplyLeafValues(FrameworkElement el, PaneLeaf leaf)
        {
            var shown = (leaf.Value("bind.visible") ?? leaf.Value("visible")) != "false";
            el.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
            // The 10-30 sitting, finding 12: the toolbar swatches bind their draw
            // order to `fill_on_top`; without this the stroke swatch was always on top.
            if (PanelWire.ZIndex(leaf.Value("bind.z_index")) is { } z)
            {
                Microsoft.UI.Xaml.Controls.Canvas.SetZIndex(el, z);
            }
            // A leaf whose bind.z_index goes absent (or unreadable) returns to
            // plan order rather than keeping its last z (jas's #768 review).
            else { el.ClearValue(Microsoft.UI.Xaml.Controls.Canvas.ZIndexProperty); }
            if (el is IPictureTile pictured) { ShowPicture(pictured, leaf); }
            if (el is PagePreview page) { page.Show(PageWire.Read(leaf.Shown), leaf.Shown("picture"), _w.Report); }
            // Finding 13, step 4: a picker surface whose picture moved (the field
            // at a new hue, or none off H mode) is redrawn in place, with no rebuild.
            if (el is ColorBarSurface surface && surface.Tag is ColorBarState grip && grip.Picture != leaf.Shown("picture"))
            {
                grip.Picture = leaf.Shown("picture");
                if (PanelWire.PictureBytes(grip.Picture) is { } picture) { LoadColorBarPicture(surface, picture, leaf, _paneBuild); }
                else
                {
                    foreach (var old in surface.Children.OfType<Image>().ToList()) { surface.Children.Remove(old); }
                    surface.BorderThickness = new Thickness(1);
                    _w.Report($"PANEL PICTURE NONE {leaf.Id} -- the surface is an outline");
                }
            }
            if (el is ColorBarSurface marked) { marked.ShowMark(FieldWire.MarkAt(leaf.Shown("mark"), leaf.W, leaf.H), leaf.Type == "color_gradient", leaf.W); }
            var off = leaf.Value("bind.disabled") == "true";
            var on = leaf.Value("bind.checked") == "true";
            var typing = false;
            var pale = FieldWire.Pale(leaf.Type, off);

            switch (el)
            {
                case SwatchTile swatch when leaf.Type == "color_swatch":
                    PaintSwatch(swatch, leaf);
                    swatch.SetDead(PanelWire.SwatchIsDead(leaf.Value("bind.disabled")));
                    break;

                case GradientSliderSurface slider when leaf.Type == "gradient_slider":
                    DrawGradientSlider(slider, leaf);
                    // No shape has this gradient yet (WIDGET_EVENTS.md).
                    slider.Surface.Opacity = leaf.Value("bind.pale") == "true" ? 0.5 : 1;
                    break;

                case SwatchTile tile when leaf.Type == "gradient_tile":
                    tile.Background = GradientTileBrush(leaf.Value("bind.gradient"), leaf.W, leaf.H);
                    break;

                case PlaceholderTile ph when leaf.Type == "placeholder":
                    ph.Disabled = leaf.Value("bind.disabled");
                    ph.Opacity = PanelWire.PlaceholderOpacity(ph.Disabled);
                    if (PanelWire.PlaceholderOutline(leaf.Value("bind.checked")) is { } o)
                    {
                        ph.BorderThickness = new Thickness(o.Width);
                        ph.BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(
                            Microsoft.UI.ColorHelper.FromArgb(0xFF, o.R, o.G, o.B));
                    }
                    else { ph.BorderThickness = new Thickness(0); }
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(
                        ph, PanelWire.PlaceholderStatus(leaf.Value("bind.checked"), ph.Disabled));
                    break;

                case TextBlock tb when leaf.Type == "text":
                    tb.Text = leaf.Value("content") ?? leaf.Literal("content") ?? "";
                    // The colour that the spec gives the words, else the pane's ink.
                    tb.Foreground = PanelWire.SwatchColor(leaf.Shown("color")) is { } ink
                        ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0xFF, ink.R, ink.G, ink.B))
                        : _paneInkBrush;
                    tb.Opacity = FieldWire.Opacity(leaf.Value("bind.opacity"));
                    break;

                case Button btn:
                    off = off || !PanelWire.Clickable(leaf.Type, leaf.Id, leaf.Path);
                    if (leaf.Type == "button" && btn.Content is TextBlock face)
                    {
                        face.Text = PanelWire.ButtonLabel(
                            leaf.Value("bind.label"), leaf.Value("label"), leaf.Literal("label"),
                            leaf.Literal("summary"), leaf.Id);
                        // In its own ink: what is off is pale by its opacity, once.
                        face.Foreground = _paneInkBrush;
                    }
                    btn.IsEnabled = !off;
                    if (leaf.Value("bind.quiet") is { } quiet) { Quieten(btn, leaf.Path, quiet == "true"); }
                    if (leaf.Value("bind.quiet") != "true") { btn.Opacity = pale; }
                    if (on)
                    {
                        btn.Background = _paneCheckedFill;
                        btn.BorderBrush = _paneCheckedEdge;
                    }
                    else
                    {
                        btn.ClearValue(Control.BackgroundProperty);
                        btn.ClearValue(Control.BorderBrushProperty);
                    }
                    // #803's LOW: a labelled face wears no border, so its parts
                    // sit where the plan put them, checked or not.
                    if (PanelWire.ButtonEdge(on, HasLabelledFace(leaf)) is { } edge) { btn.BorderThickness = new Thickness(edge); }
                    else { btn.ClearValue(Control.BorderThicknessProperty); }
                    break;

                case TextBox box:
                    // ⛔ THE COMMENT HERE USED TO READ "the value ALONE, as both
                    // active ports show it ... and the core refuses `5 pt` for a
                    // number". BOTH CLAUSES ARE FALSE FOR `length_input` and both
                    // are quoted rather than deleted, because they were TRUE of
                    // `number_input` -- the only kind this arm had when they were
                    // written -- and a reader who meets only the new rule will
                    // restore the tidier one.
                    //   the ports show   `length::format(..)` = "12 pt", not "12"
                    //   the core ACCEPTS a unit suffix on this kind, by the
                    //                    widget's own description
                    // So the shown string is the core's `display` when it sent one
                    // and the resolved value otherwise. NULL AND EMPTY DIFFER:
                    // `PanelWire.DisplayText` holds that rule and is driven on the
                    // desktop-less runner.
                    var value = PanelWire.DisplayText(leaf.Shown("bind.value"), leaf.Value("bind.value"));
                    typing = box.FocusState != FocusState.Unfocused
                             && !string.Equals(box.Text, box.Tag as string ?? "", StringComparison.Ordinal);
                    // The Tag is the SHOWN text, not the raw value: `CommitOnBlur`
                    // compares against it, so a Tag holding "12" under a box
                    // showing "12 pt" would commit on every focus loss.
                    box.Tag = value;
                    if (!typing) { ShowInBox(box, value); }
                    off = off || !PanelWire.Addressable(leaf.Id, leaf.Path);
                    box.IsEnabled = !off;
                    if (_optionLists.TryGetValue(leaf.Path, out var common)) { (common.IsEnabled, common.Visibility) = (!off, el.Visibility); }
                    break;

                // W-b: the CORE says which item is the bound value (`selected`);
                // nothing here compares values to find it. The state records what
                // the core showed, so the selection event this raises is
                // recognised by `PanelWire.ChoiceCommit` and sends nothing.
                case ComboBox combo:
                {
                    var index = leaf.Options?.SelectedIndex ?? -1;
                    var items = leaf.Options?.Items;
                    var shownValue = index >= 0 && items is not null
                        ? items[index].Value
                        : PanelWire.DisplayText(leaf.Shown("bind.value"), leaf.Value("bind.value"));
                    var shownText = index >= 0 && items is not null ? PanelWire.ChoiceText(items[index]) : shownValue;
                    // An editable combo a person is TYPING into keeps its text: focused
                    // AND holding text other than what the core last showed. Focus
                    // alone is not typing -- a pick leaves the combo focused, and a
                    // focus-only rule would then never show the core's re-read.
                    var before = combo.Tag as ChoiceState;
                    typing = combo.IsEditable && combo.FocusState != FocusState.Unfocused
                             && !string.Equals(combo.Text, before?.Text ?? "", StringComparison.Ordinal);
                    combo.Tag = new ChoiceState(shownValue, index, shownText);
                    if (!typing)
                    {
                        combo.SelectedIndex = index;
                        // A value no item carries (a free entry) is shown as text.
                        if (combo.IsEditable && index < 0)
                        {
                            combo.Text = shownText;
                            // § 503 row 15: setting `combo.Text` COMPLETES it (`13`
                            // showed `135`), so the editor is given the shown text too.
                            if (EditableTextBox(combo) is { } box && box.Text != shownText) { box.Text = shownText; }
                        }
                    }
                    off = off || leaf.Id.Length == 0;
                    combo.IsEnabled = !off;
                    combo.Opacity = pale;
                    break;
                }

                // Fork A: the thumb sits where the CORE's value is, except while a
                // person holds it -- a held thumb is theirs until the release
                // commits, and the re-read after that commit places it.
                case Slider slider when slider.Tag is SliderState st:
                    st.Shown = leaf.Value("bind.value");
                    typing = st.Held;
                    if (!st.Held && PanelWire.SliderPosition(st.Shown) is { } at) { slider.Value = at; }
                    off = off || leaf.Id.Length == 0;
                    slider.IsEnabled = !off;
                    break;

                // Fork B2: a disabled bar (the active colour is none) takes no
                // pointer; a held one is the person's until the release.
                case ColorBarSurface bar when bar.Tag is ColorBarState cb:
                    typing = cb.Held;
                    off = off || leaf.Id.Length == 0;
                    bar.IsHitTestVisible = !off;
                    bar.Opacity = off ? 0.4 : 1.0;
                    break;

                case RadioButton radio when leaf.Type == "radio":
                    off = off || leaf.Id.Length == 0;
                    radio.Tag = on;
                    radio.IsChecked = on;
                    radio.IsEnabled = !off;
                    radio.Opacity = pale;
                    break;

                case IconGroupRow iconGroup:
                {
                    off = off || leaf.Id.Length == 0;
                    var items = leaf.Options?.Items;
                    for (var i = 0; i < iconGroup.Children.Count; i++)
                    {
                        if (iconGroup.Children[i] is not Button btn) { continue; }
                        var sel = items is not null && i < items.Count && items[i].Selected;
                        btn.Background = sel ? _paneCheckedFill : _paneClearFill;
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(btn, sel ? "selected" : "");
                        btn.IsEnabled = !off;
                        on |= sel;
                    }
                    break;
                }

                case AnchorGrid anchors:
                {
                    off = off || leaf.Id.Length == 0;
                    var items = leaf.Options?.Items;
                    for (var i = 0; i < anchors.Children.Count; i++)
                    {
                        if (anchors.Children[i] is not Button cell) { continue; }
                        var sel = items is not null && i < items.Count && items[i].Selected;
                        cell.Background = sel ? _paneCheckedEdge : _paneClearFill;
                        Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(cell, sel ? "selected" : "");
                        cell.IsEnabled = !off;
                        on |= sel;
                    }
                    break;
                }

                case RadioGroupRow group:
                {
                    off = off || leaf.Id.Length == 0;
                    var items = leaf.Options?.Items;
                    for (var i = 0; i < group.Children.Count; i++)
                    {
                        if (group.RadioAt(i) is not { } r) { continue; }
                        var sel = items is not null && i < items.Count && items[i].Selected;
                        r.Tag = sel;
                        r.IsChecked = sel;
                        r.IsEnabled = !off;
                        on |= sel;
                    }
                    break;
                }

                // A `CheckBox` IS a `ToggleButton`, so one case holds both faces
                // `BuildToggle` makes.
                case ToggleButton toggle:
                    off = off || !PanelWire.Addressable(leaf.Id, leaf.Path);
                    // Neither on nor off, with a dash: what it tells of differs.
                    toggle.Tag = leaf.Shown("differs") == "true" ? null : on;
                    toggle.IsChecked = toggle.Tag as bool?;
                    toggle.IsEnabled = !off;
                    toggle.Opacity = pale;
                    break;
            }
            return (off ? 1 : 0, on ? 1 : 0, shown ? 0 : 1, typing ? 1 : 0);
        }

        /// <summary>
        /// A pane control was clicked: send its widget id and the modifier keys.
        /// What the click does is the core's (`jas_panel_behavior`); the row it
        /// writes is the receipt.
        /// </summary>
        private void OnPaneClick(string widget, string? path = null) => SendPane(widget, "click", null, path);

        /// <summary>
        /// Finding 1 (#771): `mouse_down` on press, `mouse_up` on release; the
        /// engine answers with the timers to run. The pointer is CAPTURED, and a
        /// lost capture ends the press too, so a press dragged off the slot
        /// cannot leave a timer to open the flyout under nobody's finger. The
        /// slot's click goes through its <see cref="LongPressGate"/>: none
        /// after the flyout has opened, as on the web.
        /// </summary>
        private void WirePressAndHold(Button btn, string id, string? path, bool sendsClick)
        {
            var down = false;
            void Up()
            {
                if (!down) { return; }
                down = false;
                SendPane(id, "mouse_up", null, path);
            }
            btn.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) =>
            {
                if (down) { return; }
                down = true;
                _w.LongPress(_paneDrawnPanel, id).Pressed();
                btn.CapturePointer(e.Pointer);
                SendPane(id, "mouse_down", null, path);
            }), true);
            btn.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => Up()), true);
            btn.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler((_, _) => Up()), true);
            if (!sendsClick) { return; }
            btn.Click += (_, _) =>
            {
                var fate = _w.LongPress(_paneDrawnPanel, id).Click(() => OnPaneClick(id, path));
                if (fate != LongPressGate.Fate.Sent)
                {
                    _w.Report($"LONG PRESS CLICK {fate.ToString().ToUpperInvariant()} panel={_paneDrawnPanel} widget={id}");
                }
            };
        }

        /// <summary>
        /// flask §656: a press on a row's surface, or on a leaf that passes its
        /// press to the row (<see cref="PanelWire.PressTarget"/>). The pane's
        /// focus moves onto the row first, so the scroller has nothing to bring
        /// into view and a value typed elsewhere commits before the click; then
        /// the row's `click` is sent. A dialog's keys are the dialog's, so a
        /// dialog pane keeps its focus.
        /// </summary>
        private void PressRow(PanelWire.HitBox row)
        {
            if (!_dialog && _paneFocus is { } focus)
            {
                Microsoft.UI.Xaml.Controls.Canvas.SetLeft(focus, row.X);
                Microsoft.UI.Xaml.Controls.Canvas.SetTop(focus, row.Y);
                focus.Take(FocusState.Pointer);
            }
            OnPaneClick(row.Id, row.Path);
        }

        /// <summary>
        /// Row 662: a section's header, the triangle and the name, as the web and
        /// the Mac draw them: right when folded, down when open. It takes no
        /// press itself; the surface under it does.
        /// </summary>
        private StackPanel SectionHeader(string name, bool folded)
        {
            var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, IsHitTestVisible = false };
            bar.Children.Add(new FontIcon
            {
                Glyph = folded ? "\uE76C" : "\uE70D",
                FontSize = 9,
                Width = 12,
                Foreground = _paneInkBrush,
                VerticalAlignment = VerticalAlignment.Center,
            });
            bar.Children.Add(new TextBlock
            {
                Text = name,
                FontSize = 12,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                Foreground = _paneInkBrush,
                VerticalAlignment = VerticalAlignment.Center,
            });
            return bar;
        }

        /// <summary>
        /// jas §630: a surface's brush from its `bind.background`. A colour the
        /// core sent paints; anything else is TRANSPARENT, never null: a null
        /// background would also stop the surface taking the press.
        /// </summary>
        private static Microsoft.UI.Xaml.Media.SolidColorBrush SurfaceBrush(string? background) =>
            PanelWire.SurfaceFill(background) is { } c
                ? new(Microsoft.UI.ColorHelper.FromArgb(0xFF, c.R, c.G, c.B))
                : new(Microsoft.UI.Colors.Transparent);

        /// <summary>
        /// jas §927 item 1: a swatch tile's selection, from the plan row's
        /// `selected`: the web's 2px accent outline (`PanelWire.TileOutline`)
        /// when selected, else the tile's own 1px muted edge, and UIA
        /// `ItemStatus` `selected` exactly when selected.
        /// </summary>
        private void ApplyTileOutline(SwatchTile tile, bool? selected)
        {
            if (PanelWire.TileOutline(selected) is { } o)
            {
                tile.BorderThickness = new Thickness(o.Width);
                tile.BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(
                    Microsoft.UI.ColorHelper.FromArgb(0xFF, o.R, o.G, o.B));
            }
            else
            {
                tile.BorderThickness = new Thickness(1);
                tile.BorderBrush = _paneMutedBrush;
            }
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(tile, PanelWire.TileStatus(selected));
        }

        /// <summary>
        /// Finding 6: a surface's `bind.border` (the Layers select square's), drawn
        /// as the Border's own stroke. A spelling <see cref="PanelWire.SurfaceBorder"/>
        /// refuses draws no border and, at build, is named in a row.
        /// </summary>
        private void ApplySurfaceBorder(HitSurface surface, PanelWire.HitBox hit, bool report)
        {
            // jas §927 item 1: a brush tile is a surface (UIA reads it as a Group),
            // so it carries its own ItemStatus, as a swatch tile does.
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(surface, PanelWire.TileStatus(hit.Selected));
            if (PanelWire.TileOutline(hit.Selected) is { } sel)
            {
                surface.BorderThickness = new Thickness(sel.Width);
                surface.BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(
                    Microsoft.UI.ColorHelper.FromArgb(0xFF, sel.R, sel.G, sel.B));
                return;
            }
            if (PanelWire.SurfaceBorder(hit.Border) is { } b)
            {
                surface.BorderThickness = new Thickness(b.Width);
                surface.BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(
                    Microsoft.UI.ColorHelper.FromArgb(0xFF, b.R, b.G, b.B));
                return;
            }
            surface.BorderThickness = new Thickness(0);
            if (report && hit.Border is { } refused)
            {
                _w.Report($"SURFACE BORDER REFUSED '{refused}' widget={hit.Id} path={hit.Path}");
            }
        }

        /// <summary>Row 257 D4: the row a right-tap opened a menu for, the surface
        /// and the point to open it at; the READ's reply must name the same row.</summary>
        private (string Path, FrameworkElement Surface, Windows.Foundation.Point At)? _rowMenuAnchor;

        /// <summary>Whether a right-tap on row <paramref name="path"/> is waiting
        /// for its menu here: the window routes a READ to this view (flask §1001).</summary>
        internal bool AwaitsRowMenu(string path) =>
            _rowMenuAnchor is { } a && string.Equals(a.Path, path, StringComparison.Ordinal);

        /// <summary>
        /// Row 257 D4: draw a row's context menu from the engine's entries
        /// (`jas_panel_row_menu`, read after the row's `secondary_press`). A
        /// separator, or an item enabled as the engine said; a click sends the
        /// item's DECLARED index back as a pick (<see cref="PanelClickCmd.MenuIndex"/>),
        /// so it runs exactly the item drawn. A reply for a row this pane did not
        /// right-tap, or whose surface is gone, is dropped and said so.
        /// </summary>
        internal void ShowRowMenu(string path, string json)
        {
            if (_rowMenuAnchor is not { } a || !string.Equals(a.Path, path, StringComparison.Ordinal))
            {
                _w.Report($"ROW MENU DROPPED panel={_paneDrawnPanel} path={path} -- no right-tap on this row is waiting for it");
                return;
            }
            _rowMenuAnchor = null;
            if (a.Surface.XamlRoot is null)
            {
                _w.Report($"ROW MENU DROPPED panel={_paneDrawnPanel} path={path} -- the row was redrawn before its menu arrived");
                return;
            }
            var flyout = new MenuFlyout();
            var drawn = 0;
            foreach (var entry in RowMenuWire.Parse(json))
            {
                if (entry.Separator) { flyout.Items.Add(new MenuFlyoutSeparator()); continue; }
                var (text, _) = MenuWire.Label(entry.Label);
                var item = new MenuFlyoutItem { Text = text, IsEnabled = entry.Enabled };
                var index = entry.Index;
                item.Click += (_, _) => SendRowMenuPick(path, index);
                flyout.Items.Add(item);
                drawn++;
            }
            _w.Report($"ROW MENU DRAWN panel={_paneDrawnPanel} path={path} items={drawn}");
            flyout.ShowAt(a.Surface, new FlyoutShowOptions { Position = a.At });
        }

        private void SendRowMenuPick(string path, int index)
        {
            var act = new PanelClickCmd
            {
                PanelId = _paneDrawnPanel,
                Widget = "context_menu",
                Path = path,
                Via = "hand",
                Event = "context_menu",
                MenuIndex = index,
            };
            _w._canvas.PanelClick(act);
        }

        /// <summary>
        /// Send one act on a pane control to the core, addressed to the panel the
        /// control was built from. A press is `click` with no value; a commit is
        /// `commit` with the control's text (<see cref="PanelWire.EventJson"/>).
        /// </summary>
        private void SendPane(string widget, string eventName, string? value, string? path = null,
                              Dictionary<string, object>? gesture = null, string? key = null)
        {
            var act = new PanelClickCmd
            {
                PanelId = _paneDrawnPanel,
                Widget = widget,
                Path = path,
                Via = "hand",
                Event = eventName,
                Value = value,
                Gesture = gesture,
                Key = key,
                Alt = IsKeyDown(Windows.System.VirtualKey.Menu),
                Shift = IsKeyDown(Windows.System.VirtualKey.Shift),
                Ctrl = IsKeyDown(Windows.System.VirtualKey.Control),
                Meta = IsKeyDown(Windows.System.VirtualKey.LeftWindows)
                       || IsKeyDown(Windows.System.VirtualKey.RightWindows),
            };
            if (_dialog) { _w._canvas.DialogEvent(act); }
            else { _w._canvas.PanelClick(act); }
        }

        /// <summary>One slider gesture, sent as a pane act whose value is its raw parameters.</summary>
        private void SendGesture(GradientSliderSurface slider, string gesture, Dictionary<string, object> parameters) =>
            SendPane(slider.Widget, gesture, null, slider.PlanPath, parameters);

        // =======================================================================
        // W2b-2 — THE SELECTOR, AND THE CONTROLS A PERSON CAN CHANGE
        //
        // ⛔ STILL NOT ONE VALUE IS DECIDED HERE. A number box sends the TEXT it
        // holds and a toggle sends a press; the core parses, writes and runs the
        // behaviors (`WIDGET_EVENTS.md`), and the plan it publishes afterwards is
        // what the controls show. So each control is put back to the core's last
        // value AS IT SENDS: a refused commit then leaves the core's value on
        // screen, and an accepted one is shown by the re-read, never by the
        // control's own guess.
        // =======================================================================

        /// <summary>
        /// A `number_input`. Enter commits; losing focus commits only a changed
        /// text (<see cref="PanelWire.CommitOnBlur"/>). A declared unit is the
        /// tooltip, since the box holds exactly what a commit sends. A box with
        /// neither an id nor a plan path cannot be addressed, so it is read-only;
        /// a template's box (no id) commits by its path.
        /// </summary>
        private TextBox BuildNumberInput(PaneLeaf leaf)
        {
            var box = new TextBox
            {
                FontSize = leaf.WordSize,
                MinWidth = 0,
                MinHeight = 0,
                Padding = new Thickness(4, 0, 4, 0),
                IsSpellCheckEnabled = false,
                IsReadOnly = !PanelWire.Addressable(leaf.Id, leaf.Path),
            };
            var unit = leaf.Literal("unit");
            if (!string.IsNullOrEmpty(unit)) { ToolTipService.SetToolTip(box, unit); }
            // The spec's literal hint for an empty box (`cp_hex`'s "000000",
            // Layers' "Search All"); the plan sends it in `static`.
            if (leaf.Literal("placeholder") is { Length: > 0 } hint) { box.PlaceholderText = hint; }
            if (!PanelWire.Addressable(leaf.Id, leaf.Path)) { return box; }

            var id = leaf.Id;
            // jas item 40: a field whose node answers `keydown` / `blur` (the
            // rename fields) sends those events and the template decides; every
            // other field commits, as before. The plan's `events` says which.
            var takesKeys = PanelWire.Answers(leaf.Events, "keydown");
            var takesBlur = PanelWire.Answers(leaf.Events, "blur");
            // Heard on its way down: the box uses the arrows itself on their way up.
            box.PreviewKeyDown += (_, e) =>
            {
                if (FieldWire.StepKey(leaf.Type, takesKeys
                    || IsKeyDown(Windows.System.VirtualKey.Shift) || IsKeyDown(Windows.System.VirtualKey.Control) || IsKeyDown(Windows.System.VirtualKey.Menu), e.Key.ToString()) is not { } arrow) { return; }
                e.Handled = true;
                CommitBox(box, id, leaf.Path, arrow);
            };
            box.KeyDown += (_, e) =>
            {
                if (takesKeys)
                {
                    if (PanelWire.KeyName(e.Key.ToString()) is not { } name) { return; }
                    e.Handled = true;
                    // The text BEFORE the key acts: KeyDown runs before the box
                    // applies it, and neither Enter nor Escape edits the text.
                    SendPane(id, "keydown", box.Text, leaf.Path, key: name);
                    return;
                }
                if (e.Key != Windows.System.VirtualKey.Enter) { return; }
                // In a dialog the key goes on: it is the default button's too, after the word.
                e.Handled = !_dialog;
                CommitBox(box, id, leaf.Path);
                if (!_dialog) { _w.KeysToTheDrawing(); }
            };
            // A field that the engine wants to hear of at every letter (Layers'
            // search, a dialog's fields): each text is sent once, and the commit,
            // which the behaviors wait for, is owed until the field is left.
            FieldWire.Typed? typed = null;
            if (PanelWire.Answers(leaf.Events, "input"))
            {
                typed = new FieldWire.Typed { Last = box.Text };
                _typed.Add(box, typed);
                box.TextChanged += (_, _) =>
                {
                    if (typed.Sends(box.Text)) { SendPane(id, "input", box.Text, leaf.Path); }
                };
            }
            void Blur()
            {
                if (takesBlur) { SendPane(id, "blur", box.Text, leaf.Path); return; }
                if (typed?.Owed == true || PanelWire.CommitOnBlur(box.Text, box.Tag as string ?? "")) { CommitBox(box, id, leaf.Path); }
            }
            box.LostFocus += (_, _) => Blur();
            // Tab into a box selects its text, as in a browser and on the Mac, so
            // that typing replaces it; a press puts the caret where it lands.
            box.GotFocus += (_, _) => { if (box.FocusState == FocusState.Keyboard) { box.SelectAll(); } };
            _blurCommits.AddOrUpdate(box, Blur);
            return box;
        }

        /// <summary>What a field that writes while it is typed in has told the engine.</summary>
        private readonly System.Runtime.CompilerServices.ConditionalWeakTable<TextBox, FieldWire.Typed> _typed = new();

        /// <summary>Put the engine's text in a box. It is not typed, so it is not sent back.</summary>
        private void ShowInBox(TextBox box, string text)
        {
            if (_typed.TryGetValue(box, out var typed)) { typed.Last = text; }
            box.Text = text;
        }

        private void CommitBox(TextBox box, string widget, string? path = null, string? key = null)
        {
            var text = box.Text;
            ShowInBox(box, box.Tag as string ?? "");
            if (_typed.TryGetValue(box, out var typed)) { typed.Owed = false; }
            SendPane(widget, "commit", text, path, key: key);
        }

        /// <summary>
        /// A `toggle` or `checkbox`. With no icon it is a check box labelled with
        /// the plan's `label`. With an `icon` the workspace defines (Paragraph's
        /// alignment buttons, Character's six styles) it is a toggle BUTTON whose
        /// face is that icon, as `BuildIconButton` draws one; a check box has no
        /// room for a picture at the plan's 24 x 24, and until 2026-10-20 the icon
        /// was never read here, so those buttons drew blank (the 10-20 sitting,
        /// finding 5). A press is a `click`; what it writes is the core's, which
        /// is why the control is put back to the core's value before the press
        /// is sent.
        /// </summary>
        private ToggleButton BuildToggle(PaneLeaf leaf, Dictionary<string, (string Viewbox, string Svg)> icons)
        {
            ToggleButton box;
            var name = leaf.IconName;
            if (name is not null && icons.TryGetValue(name, out var def))
            {
                box = new ToggleButton
                {
                    Padding = new Thickness(0),
                    MinWidth = 0,
                    MinHeight = 0,
                    HorizontalContentAlignment = HorizontalAlignment.Center,
                    VerticalContentAlignment = VerticalAlignment.Center,
                    IsThreeState = false,
                };
                var summary = leaf.Literal("summary") ?? leaf.Literal("label");
                if (summary is { Length: > 0 })
                {
                    ToolTipService.SetToolTip(box, summary);
                    // Its face is a picture, so without this an assistive reader
                    // (and the harness's UIA hand) finds a button with no name.
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, summary);
                }
                _paneIconsPending++;
                LoadIcon(box, def.Viewbox, def.Svg, leaf.W < leaf.H ? leaf.W : leaf.H, _paneBuild);
            }
            else
            {
                // Row 69: WinUI's own top padding (5) put the label's line below the
                // toggle's 20-DIP bottom, cutting every descender; see the padding's doc.
                var (padLeft, padTop, padRight, padBottom) = PanelWire.ToggleLabelPadding;
                box = new CheckBox
                {
                    Content = leaf.Literal("label") ?? "",
                    FontSize = 12,
                    MinWidth = 0,
                    MinHeight = 0,
                    IsThreeState = false,
                    Padding = new Thickness(padLeft, padTop, padRight, padBottom),
                };
                // An icon named but not defined (`icons_missing`) keeps the text
                // face, and is counted as one, as `BuildIconButton` counts it.
                if (name is not null) { _paneIconsText++; }
            }
            // In a panel it never takes the keyboard (APP.md, "Who gets a key"): a
            // text goes on being typed. In a dialog the space bar turns it.
            if (!_dialog) { (box.IsTabStop, box.AllowFocusOnInteraction) = (false, false); }
            var id = leaf.Id;
            box.Click += (_, _) =>
            {
                box.IsChecked = box.Tag as bool?;
                SendPane(id, "click", null, leaf.Path);
            };
            return box;
        }

        /// <summary>
        /// Fork A: what a slider last showed (the core's value text) and whether a
        /// person is holding it.
        /// </summary>
        private sealed class SliderState
        {
            internal string? Shown;
            internal bool Held;
        }

        /// <summary>
        /// FORK A (#384): a `slider`, drawn over the plan's track. A pointer
        /// RELEASE (or a key that moved it) commits the dragged number as text
        /// through the behaviour door, as the hex box does; nothing is sent while
        /// it is held. ⛔ THE SHELL DOES NOT SNAP: `StepFrequency` is a
        /// ten-thousandth of the range, so the number sent is the one dragged and
        /// the engine's `parse_commit` alone clamps and snaps it. The declared step
        /// is the KEYBOARD increment only.
        /// </summary>
        private Slider BuildSlider(PaneLeaf leaf, SliderTrack track)
        {
            var range = track.Max - track.Min;
            var grip = new SliderState();
            var slider = new Slider
            {
                Minimum = track.Min,
                Maximum = track.Max,
                StepFrequency = range / 10000.0,
                SmallChange = track.Step ?? range / 100.0,
                LargeChange = (track.Step ?? range / 100.0) * 10,
                MinHeight = 0,
                Padding = new Thickness(0),
                IsThumbToolTipEnabled = false,
                Tag = grip,
            };
            // Finding 15: a plan shorter than WinUI's 46-DIP template clipped the
            // track. Its sizes are theme resources, so this control gets its own.
            if (PanelWire.SliderFit(leaf.H) is { } fit)
            {
                slider.Resources["SliderPreContentMargin"] = fit.Margin;
                slider.Resources["SliderPostContentMargin"] = fit.Margin;
                slider.Resources["SliderHorizontalThumbWidth"] = fit.Thumb;
                slider.Resources["SliderHorizontalThumbHeight"] = fit.Thumb;
                slider.Resources["SliderInnerThumbWidth"] = fit.Inner;
                slider.Resources["SliderInnerThumbHeight"] = fit.Inner;
            }
            if (leaf.Id.Length == 0) { slider.IsEnabled = false; return slider; }

            var id = leaf.Id;
            // One that the engine follows (a colour's, a dialog's) tells each
            // move of a hand, and its release commits what the last one painted.
            var moved = false;
            if (PanelWire.Answers(leaf.Events, "input"))
            {
                slider.ValueChanged += (_, _) =>
                {
                    if (!grip.Held) { return; }
                    moved = true;
                    SendPane(id, "input", PanelWire.ContractNumber(slider.Value), leaf.Path);
                };
            }
            void Release()
            {
                if (!grip.Held) { return; }
                grip.Held = false;
                if ((moved ? PanelWire.ContractNumber(slider.Value) : PanelWire.SliderCommit(slider.Value, grip.Shown)) is { } text)
                {
                    SendPane(id, "commit", text, leaf.Path);
                }
                moved = false;
            }
            // handledEventsToo: the Thumb handles its own pointer events.
            slider.AddHandler(UIElement.PointerPressedEvent,
                new PointerEventHandler((_, _) => grip.Held = true), true);
            slider.AddHandler(UIElement.PointerReleasedEvent,
                new PointerEventHandler((_, _) => Release()), true);
            slider.AddHandler(UIElement.PointerCaptureLostEvent,
                new PointerEventHandler((_, _) => Release()), true);
            // A key that MOVES the thumb commits on its release; Tab and the rest
            // never do.
            slider.KeyUp += (_, e) =>
            {
                if (e.Key is not (Windows.System.VirtualKey.Left or Windows.System.VirtualKey.Right
                    or Windows.System.VirtualKey.Up or Windows.System.VirtualKey.Down
                    or Windows.System.VirtualKey.Home or Windows.System.VirtualKey.End
                    or Windows.System.VirtualKey.PageUp or Windows.System.VirtualKey.PageDown)) { return; }
                if (PanelWire.SliderCommit(slider.Value, grip.Shown) is { } text) { SendPane(id, "commit", text, leaf.Path); }
            };
            return slider;
        }

        /// <summary>
        /// Fork B2: whether a person holds the colour bar, the last point a
        /// `change` sent, and the last point the pointer named.
        /// </summary>
        private sealed class ColorBarState
        {
            internal bool Held;
            internal string? LastSent;
            internal string? LastPoint;
            /// <summary>The `display.picture` drawn (or loading), so a new one
            /// (the field's at a new hue) replaces it and a stale load is dropped.</summary>
            internal string? Picture;
        }

        /// <summary>
        /// FORK B2 (#394): a `color_bar`. A press captures the pointer; each held
        /// move to a new point sends `change` with `u,v`
        /// (<see cref="PanelWire.ColorBarPoint"/>), and the release sends `commit`
        /// with the release point. A lost capture commits the last point named.
        /// ⛔ NO COLOUR IS COMPUTED HERE: the engine maps and clamps the point,
        /// and the engine's picture of the bar (`display.picture`, §252) is
        /// decoded and stretched to the bar's rect, so the colour under a point
        /// is the colour that point picks. With no picture, an outline.
        /// </summary>
        private ColorBarSurface BuildColorBar(PaneLeaf leaf)
        {
            var grip = new ColorBarState();
            var bar = new ColorBarSurface
            {
                BorderThickness = new Thickness(1),
                BorderBrush = _paneMutedBrush,
                // A transparent fill, not none, so the whole bar takes the pointer.
                Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0x00, 0x00, 0x00, 0x00)),
                Tag = grip,
            };
            if (leaf.Literal("summary") is { Length: > 0 } tip) { ToolTipService.SetToolTip(bar, tip); }
            grip.Picture = leaf.Shown("picture");
            if (PanelWire.PictureBytes(grip.Picture) is { } picture) { LoadColorBarPicture(bar, picture, leaf, _paneBuild); }
            else { _w.Report($"PANEL PICTURE NONE {leaf.Id} -- the bar stays an outline"); }
            if (leaf.Id.Length == 0) { bar.IsHitTestVisible = false; return bar; }

            var id = leaf.Id;
            string? Point(PointerRoutedEventArgs e)
            {
                var at = e.GetCurrentPoint(bar).Position;
                return PanelWire.PickerPoint(leaf.Type, at.X, at.Y, bar.ActualWidth, bar.ActualHeight);
            }
            void Move(string? point)
            {
                grip.LastPoint = point ?? grip.LastPoint;
                if (PanelWire.ColorBarChange(point, grip.LastSent) is { } text)
                {
                    grip.LastSent = text;
                    SendPane(id, "change", text, leaf.Path);
                }
            }
            void Release(string? point)
            {
                if (!grip.Held) { return; }
                grip.Held = false;
                if ((point ?? grip.LastPoint) is { } text) { SendPane(id, "commit", text, leaf.Path); }
            }
            bar.PointerPressed += (_, e) =>
            {
                grip.Held = true;
                grip.LastSent = null;
                grip.LastPoint = null;
                bar.CapturePointer(e.Pointer);
                Move(Point(e));
                e.Handled = true;
            };
            bar.PointerMoved += (_, e) =>
            {
                if (grip.Held) { Move(Point(e)); }
            };
            bar.PointerReleased += (_, e) =>
            {
                var point = Point(e);
                Release(point);
                bar.ReleasePointerCapture(e.Pointer);
                e.Handled = true;
            };
            bar.PointerCaptureLost += (_, _) => Release(null);
            return bar;
        }

        /// <summary>
        /// §252: draw the engine's BMP of the colour bar under the bar's pointer
        /// surface, stretched over the whole bar (the core's 120×32 to the leaf's
        /// rect), with no outline.
        /// The image takes no pointer, so every press still reaches the bar. A
        /// load for a replaced build is dropped; a failed load leaves the outline.
        /// </summary>
        private async void LoadColorBarPicture(ColorBarSurface bar, byte[] picture, PaneLeaf leaf, int build)
        {
            try
            {
                var source = await PagePreview.Decoded(picture);
                if (build != _paneBuild) { return; }
                // A newer picture (the field at a new hue) replaced this one while
                // it loaded: drop it, so the last plan's picture is the one drawn.
                if (bar.Tag is ColorBarState { } held && held.Picture != leaf.Shown("picture")) { return; }
                foreach (var old in bar.Children.OfType<Image>().ToList()) { bar.Children.Remove(old); }
                // The outline goes: a Grid's border insets its children, and the
                // pointer's u,v are measured over the whole bar, so an inset
                // picture would put a different colour under the point it picks.
                bar.BorderThickness = new Thickness(0);
                bar.Children.Insert(0, new Image
                {
                    Source = source,
                    Stretch = Microsoft.UI.Xaml.Media.Stretch.Fill,
                    IsHitTestVisible = false,
                });
                _w.Report($"PANEL PICTURE drawn {leaf.Id} {source.PixelWidth}x{source.PixelHeight} into {leaf.W}x{leaf.H}");
            }
            catch (Exception ex)
            {
                _w.Report($"PANEL PICTURE FAILED {ex.GetType().Name}: {ex.Message} -- the bar stays an outline");
            }
        }

        /// <summary>
        /// What a list control last showed: the core's value, its item index (-1:
        /// none), and the text on the control's face for it.
        /// </summary>
        private sealed record ChoiceState(string Shown, int Index, string Text);

        /// <summary>
        /// W-b: a `select`, `combo_box` or `icon_select`, as one ComboBox over the
        /// plan's `options` VALUES (dividers are never items: see
        /// `PaneOptions.Items`). A `combo_box` is editable, since its contract
        /// accepts free text; an `icon_select` item shows its glyph beside its
        /// label (`PanelWire.ChoiceText`).
        ///
        /// ⛔ A PICK SENDS THE ROW'S `value`, NEVER ITS LABEL, as a `commit` -- the
        /// INPUT_KINDS contract a number box already uses, and the text the core's
        /// commit parse matches. Then the control is put back to the core's value
        /// AS IT SENDS, exactly as a number box is, so a refused pick leaves the
        /// core's value on screen and an accepted one is shown by the re-read.
        /// </summary>
        private ComboBox BuildChoice(PaneLeaf leaf, Dictionary<string, (string Viewbox, string Svg)> icons)
        {
            var items = leaf.Options?.Items ?? new List<PaneOption>();
            var combo = new ComboBox
            {
                FontSize = 12,
                MinWidth = 0,
                MinHeight = 0,
                Padding = new Thickness(4, 0, 4, 0),
                IsEditable = leaf.Type == "combo_box",
                // flask § 459, measured: with text search on, an editable combo
                // COMPLETES a typed "13" to the option "135" and the blur commit
                // sends the completion. A typed value is the value.
                IsTextSearchEnabled = leaf.Type != "combo_box",
            };
            // flask STATUS 1079: the template's own minimums, overridden per control
            // (lightweight styling), so a narrow cell is honoured; MinWidth = 0
            // above does not reach the template's Background border.
            foreach (var (key, value) in PanelWire.ChoiceThemeOverrides) { combo.Resources[key] = value; }
            // Row 656: the template's arrow column, which no resource reaches.
            combo.Loaded += (_, _) =>
            {
                if (TemplatePart<FrameworkElement>(combo, "DropDownGlyph") is not { } arrow) { return; }
                if (Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(arrow) is not Grid { ColumnDefinitions.Count: 2 } grid) { return; }
                grid.ColumnDefinitions[1].Width = new GridLength(PanelWire.ChoiceArrow.Column);
                arrow.Margin = new Thickness(0, 0, PanelWire.ChoiceArrow.Right, 0);
            };
            // One with a picture shows it in place of the chosen entry (Paragraph's
            // two lists): what is chosen is marked in the open list.
            if (leaf.Type == "icon_select" && leaf.IconName is { } picture && icons.TryGetValue(picture, out var def))
            {
                var face = new ContentControl { IsTabStop = false, IsHitTestVisible = false, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
                _paneIconsPending++;
                LoadIcon(face, def.Viewbox, def.Svg, 14, _paneBuild);
                combo.Loaded += (_, _) =>
                {
                    if (face.Parent is not null || TemplatePart<ContentPresenter>(combo, "ContentPresenter") is not { } words) { return; }
                    if (Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(words) is not Grid grid) { return; }
                    words.Opacity = 0;
                    Grid.SetRow(face, Grid.GetRow(words));
                    Grid.SetColumn(face, Grid.GetColumn(words));
                    grid.Children.Add(face);
                };
            }
            foreach (var row in items)
            {
                if (combo.IsEditable) { combo.Items.Add(PanelWire.ChoiceText(row)); continue; }
                // jas §381: each item carries its option's VALUE as its
                // AutomationId, so a UI Automation driver chooses by the value a
                // script names, never by the label a person reads. An editable
                // combo keeps text items: its box shows the item's text.
                var item = new ComboBoxItem { Content = PanelWire.ChoiceText(row), IsEnabled = !row.Off };
                // A divider is the edge of the entry under it: an item of its own
                // would be one that a person can pick.
                if (row.Divided) { (item.BorderThickness, item.BorderBrush, item.CornerRadius) = (new Thickness(0, 1, 0, 0), _paneMutedBrush, new CornerRadius(0)); }
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(item, row.Value);
                combo.Items.Add(item);
            }
            var summary = leaf.Literal("summary");
            if (!string.IsNullOrEmpty(summary)) { ToolTipService.SetToolTip(combo, summary); }
            if (leaf.Id.Length == 0) { return combo; }

            var id = leaf.Id;
            // § 500: a pick in the list may raise SelectionChanged after the list
            // has closed, so "just closed" lasts one dispatcher turn past it.
            var listJustClosed = false;
            // § 501: the text a person last TYPED (read at each key), so undoing a
            // completion can give it back. Cleared at every commit, so it is never
            // older than the core's own value.
            string? typed = null;
            var undoing = false;
            // Whether the mouse was the last to touch the shut combo: a list opened by
            // a key keeps the keys when it closes.
            var byMouse = false;
            combo.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => byMouse = true), true);
            combo.AddHandler(UIElement.PreviewKeyDownEvent, new KeyEventHandler((_, _) =>
            {
                if (!combo.IsDropDownOpen) { byMouse = false; }
            }), true);
            combo.DropDownOpened += (_, _) => listJustClosed = false;
            combo.DropDownClosed += (_, _) =>
            {
                listJustClosed = true;
                combo.DispatcherQueue.TryEnqueue(() =>
                {
                    listJustClosed = false;
                    // The list has been used: the letters are the drawing's again. Kept
                    // here, the next tool's letter chose another entry as well. What was
                    // clicked meanwhile keeps the focus it took.
                    if (!_dialog && byMouse && FocusStaysIn(combo)) { _w.KeysToTheDrawing("list"); }
                });
            };
            combo.SelectionChanged += (_, _) =>
            {
                var state = combo.Tag as ChoiceState;
                // flask § 499: in an editable combo the platform completes typed
                // text to an option and moves the selection there; that is not a
                // pick, and the typed text goes by Enter or blur instead.
                if (combo.IsEditable && !PanelWire.EditablePickIsReal(combo.IsDropDownOpen, listJustClosed))
                {
                    // § 501: refusing to SEND the completion was not enough. Its
                    // selection stayed on the option, so Enter took the selection
                    // path and the box showed a value the core never got. UNDO it:
                    // the core's own index, and the typed text (else the core's).
                    // The put-back raises SelectionChanged again, at the core's
                    // index, which lands here and changes nothing.
                    // § 503: the put-back raises SelectionChanged again; `undoing`
                    // keeps that nested event from undoing the undo. Typed text
                    // goes back through the EDITOR, never `combo.Text`: setting
                    // `combo.Text` is itself what completes (§ 503 row 15), and a
                    // core value that IS an item (index 3, `0`) must not win over
                    // what the person typed (§ 503 measurement 4).
                    if (!undoing && combo.SelectedIndex != (typed is null ? state?.Index ?? -1 : -1))
                    {
                        undoing = true;
                        combo.SelectedIndex = typed is null ? state?.Index ?? -1 : -1;
                        var back = typed ?? ((state?.Index ?? -1) < 0 ? state?.Text : null);
                        if (back is not null && EditableTextBox(combo) is { } box)
                        {
                            box.Text = back;
                            // § 504: the platform blanks the editor AFTER this, when
                            // the index it was given settles, so write it again then.
                            combo.DispatcherQueue.TryEnqueue(() =>
                            {
                                if (string.IsNullOrEmpty(box.Text)) { box.Text = back; }
                            });
                        }
                        undoing = false;
                    }
                    return;
                }
                var send = PanelWire.ChoiceCommit(combo.SelectedIndex, items, state?.Shown);
                if (send is null) { return; }
                // Put back first: this raises SelectionChanged again, at the core's
                // own index, and `ChoiceCommit` sends nothing for that.
                combo.SelectedIndex = state?.Index ?? -1;
                if (combo.IsEditable && (state?.Index ?? -1) < 0) { combo.Text = state?.Text ?? ""; }
                typed = null;
                SendPane(id, "commit", send, leaf.Path);
            };
            if (combo.IsEditable)
            {
                // Item 7 (flask § 497): the template's own `EditableText` box keeps
                // the platform's 32 DIP minimum height and its padding inside a
                // 28 DIP combo, so its glyphs are clipped out of view (a committed
                // `150` showed only its selection bar). Give it the metrics a
                // number box already uses at the same height.
                combo.Loaded += (_, _) =>
                {
                    var text = EditableTextBox(combo);
                    if (text is null) { return; }
                    text.MinHeight = 0;
                    text.Padding = new Thickness(4, 0, 4, 0);
                    text.VerticalContentAlignment = VerticalAlignment.Center;
                    // Arrows and Enter are not typing: they never change what `typed` holds.
                    text.KeyUp += (_, e) =>
                    {
                        if (e.Key is Windows.System.VirtualKey.Up or Windows.System.VirtualKey.Down
                                  or Windows.System.VirtualKey.Enter) { return; }
                        typed = text.Text;
                    };
                    // § 503: Enter is the SHELL's. The platform's own Enter resolved
                    // its stale `Text` (a completed `135`) over the editor's `31`
                    // and raised no TextSubmitted. Handled here, it never runs.
                    text.PreviewKeyDown += (_, e) =>
                    {
                        if (e.Key != Windows.System.VirtualKey.Enter) { return; }
                        e.Handled = true;
                        var state = combo.Tag as ChoiceState;
                        var send = PanelWire.EnterCommit(text.Text, state?.Shown ?? "", state?.Text ?? "", items);
                        typed = null;
                        if (send is not null) { SendPane(id, "commit", send, leaf.Path); }
                        // In a dialog the Enter is the default button's too, after the word.
                        if (_dialog && !combo.IsDropDownOpen) { _w.DialogEnter(e.KeyStatus.WasKeyDown); }
                        if (!_dialog) { combo.IsDropDownOpen = false; _w.KeysToTheDrawing(); }
                    };
                };
                // Typed text crosses as TEXT; the core parses it by the kind. Text
                // that names an item is left to SelectionChanged above.
                combo.TextSubmitted += (_, e) =>
                {
                    var state = combo.Tag as ChoiceState;
                    if (items.Any(r => string.Equals(PanelWire.ChoiceText(r), e.Text, StringComparison.Ordinal))) { return; }
                    e.Handled = true;
                    if (PanelWire.CommitOnBlur(e.Text, state?.Shown ?? "")) { SendPane(id, "commit", e.Text, leaf.Path); }
                    typed = null;
                    combo.Text = state?.Text ?? "";
                };
                // Leaving the combo commits what was typed, as a text box's blur
                // does (flask § 451 / § 457: Enter was the only commit, so a value
                // typed and clicked away from was lost). The text is read from the
                // template's `EditableText` box: `combo.Text` is still empty when
                // focus leaves. Focus moving into the combo's own dropdown is not
                // leaving it.
                void Blur(bool focusStays)
                {
                    var state = combo.Tag as ChoiceState;
                    var send = PanelWire.ComboBlurCommit(PanelWire.BlurText(EditableText(combo), typed),
                        state?.Shown ?? "", state?.Text ?? "",
                        items.Select(PanelWire.ChoiceText), focusStays);
                    if (send is null) { return; }
                    typed = null;
                    SendPane(id, "commit", send, leaf.Path);
                    combo.Text = state?.Text ?? "";
                }
                combo.LostFocus += (_, _) => Blur(combo.IsDropDownOpen || FocusStaysIn(combo));
                // § 505 / § 506: with the list shut, Up/Down are the shell's. The
                // ComboBox's own class handler takes them FIRST, at this level, and
                // marks them handled, so an editor `+=` handler never saw them (§ 506:
                // no row). Registered here with handledEventsToo, this runs after the
                // platform has moved the box, and commits the step from the CORE's
                // item. The re-read then shows the committed value.
                combo.AddHandler(UIElement.PreviewKeyDownEvent, new KeyEventHandler((_, e) =>
                {
                    if (combo.IsDropDownOpen) { return; }
                    if (e.Key is not (Windows.System.VirtualKey.Down or Windows.System.VirtualKey.Up)) { return; }
                    e.Handled = true;
                    var at = combo.Tag as ChoiceState;
                    var next = PanelWire.ArrowPick(at?.Index ?? -1, items.Count, e.Key == Windows.System.VirtualKey.Down);
                    var pick = PanelWire.ChoiceCommit(next, items, at?.Shown);
                    _w.Report($"COMBO ARROW id={id} key={e.Key} core={at?.Index ?? -1} next={next} sent={pick ?? "-"}");
                    typed = null;
                    if (pick is not null) { SendPane(id, "commit", pick, leaf.Path); }
                }), true);
                // § 504 row 15: on RE-ENTRY the platform completes a free value
                // (`13` showed `135`) after the put-back has written it, and an
                // Enter on that untouched box would commit `135`. One turn after
                // focus arrives, an untyped free value is shown as the core's.
                combo.GotFocus += (_, _) =>
                {
                    combo.DispatcherQueue.TryEnqueue(() =>
                    {
                        if (typed is not null || combo.Tag is not ChoiceState st || st.Index >= 0) { return; }
                        if (EditableTextBox(combo) is { } box && box.Text != st.Text) { box.Text = st.Text; }
                    });
                };
                // From the canvas press, focus IS leaving, though it has not left yet.
                _blurCommits.AddOrUpdate(combo, () => Blur(false));
            }
            return combo;
        }

        /// <summary>
        /// The text in an editable combo's own text box (the template part
        /// `EditableText`), or null when the template has none.
        /// </summary>
        private static string? EditableText(ComboBox combo) => EditableTextBox(combo)?.Text;

        /// <summary>
        /// Row 746: the pane's focus place has its panel's name, and Tab stops
        /// there only in a panel with keys of its own. At every tick: the engine's
        /// list of panels may come after the pane's first draw.
        /// </summary>
        private void NamePaneFocus()
        {
            if (_paneFocus is null) { return; }
            var (name, stop) = PanelWire.FocusPlaceOf(_w.PanelRows, _paneDrawnPanel, _ownName, _dialog);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_paneFocus, name);
            _paneFocus.Stop = stop;
        }

        /// <summary>
        /// Row 119: whether the control holding the keyboard sits in
        /// <paramref name="root"/> (false for a null root, or no focus).
        /// </summary>
        private bool KeyboardWithin(DependencyObject? root)
        {
            if (root is null || _host.XamlRoot is null) { return false; }
            for (var node = FocusManager.GetFocusedElement(_host.XamlRoot) as DependencyObject;
                 node is not null; node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            {
                if (ReferenceEquals(node, root)) { return true; }
            }
            return false;
        }

        /// <summary>
        /// Finding 13: run the blur commit of the edit control holding keyboard
        /// focus in this pane, if any, NOW, before a canvas press reaches the
        /// engine. A press on empty canvas deselects, and the control's own
        /// `LostFocus` is a queued event that would commit after it, onto nothing.
        /// Its later `LostFocus` sends nothing: the box was put back to the core's
        /// value, which `CommitOnBlur` does not send.
        /// </summary>
        internal void CommitFocusedEdit()
        {
            if (_host.XamlRoot is null) { return; }
            for (var node = FocusManager.GetFocusedElement(_host.XamlRoot) as DependencyObject;
                 node is not null; node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            {
                if (node is Control c && _blurCommits.TryGetValue(c, out var commit)) { commit(); return; }
            }
        }

        /// <summary>
        /// An editable combo's own text box (the template part `EditableText`),
        /// or null when the template has none (or is not yet applied).
        /// </summary>
        private static TextBox? EditableTextBox(ComboBox combo) => TemplatePart<TextBox>(combo, "EditableText");

        /// <summary>
        /// The part of a control's template with this name, or null when the
        /// template has none (or is not yet applied).
        /// </summary>
        private static T? TemplatePart<T>(Control control, string name) where T : FrameworkElement
        {
            var pending = new Stack<DependencyObject>();
            pending.Push(control);
            while (pending.Count > 0)
            {
                var node = pending.Pop();
                if (node is T part && part.Name == name) { return part; }
                var n = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(node);
                for (var i = 0; i < n; i++) { pending.Push(Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(node, i)); }
            }
            return null;
        }

        /// <summary>
        /// Whether the element now holding focus is inside <paramref name="combo"/>:
        /// one of its own items (they live in a popup, outside its visual tree)
        /// or an element under it.
        /// </summary>
        private static bool FocusStaysIn(ComboBox combo)
        {
            if (combo.XamlRoot is null) { return false; }
            var focused = FocusManager.GetFocusedElement(combo.XamlRoot) as DependencyObject;
            if (focused is ComboBoxItem item && ItemsControl.ItemsControlFromItemContainer(item) == combo) { return true; }
            for (var node = focused; node is not null; node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            {
                if (node == combo) { return true; }
            }
            return false;
        }
    }
}

/// <summary>
/// A `color_swatch` tile: a bordered, filled square that UI Automation can SEE.
/// A `Border` has no automation peer, so its AutomationId reached no reader:
/// measured on the Windows box (#323), 14 of color_panel_content's and 12 of
/// swatches_panel_content's ids were absent from the rendered tree while the
/// Mac gives the same widget its identifier. A `Grid` draws the same fill and
/// edge and takes the same tap; the peer is the only addition.
/// </summary>
internal sealed partial class SwatchTile : Grid
{
    /// <summary>Row 752: what a press does, where the swatch is a button; null where it is a picture.</summary>
    internal Action? Press { get; set; }

    /// <summary>The plan's newest `bind.disabled`: no Tab stop, and a press does nothing.</summary>
    internal bool Dead { get; private set; }

    internal void SetDead(bool dead)
    {
        Dead = dead;
        IsTabStop = Press is not null && !dead;
    }

    internal void PressIfAlive()
    {
        if (!Dead) { Press?.Invoke(); }
    }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        Press is null ? new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this) : new SwatchButtonPeer(this);
}

/// <summary>Row 752: a swatch that is a button, for a screen reader and a driver.</summary>
internal sealed partial class SwatchButtonPeer : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer,
    Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider
{
    private readonly SwatchTile _swatch;

    internal SwatchButtonPeer(SwatchTile owner) : base(owner) { _swatch = owner; }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
        Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Button;

    protected override bool IsEnabledCore() => !_swatch.Dead;

    protected override object GetPatternCore(Microsoft.UI.Xaml.Automation.Peers.PatternInterface pattern) =>
        pattern is Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke ? this : base.GetPatternCore(pattern);

    // Off the caller's stack: the press redraws the pane, and this swatch with it.
    public void Invoke() => _swatch.DispatcherQueue.TryEnqueue(_swatch.PressIfAlive);
}

/// <summary>
/// jas §941: a `placeholder` leaf's tile, which UI Automation can SEE, as
/// <see cref="SwatchTile"/> is. A Grid's border is drawn inside its rect,
/// which is the web's inset outline. <see cref="Disabled"/> is the plan's
/// newest `bind.disabled`, read at a press.
/// </summary>
internal sealed partial class PlaceholderTile : Grid, IPictureTile
{
    internal string? Disabled { get; set; }

    public string? Picture { get; set; }

    public ContentControl? Host { get; set; }

    public Border? Ground { get; set; }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new PlaceholderTilePeer(this);
}

/// <summary>
/// jas STATUS-flask 967: the plain element peer, whose <c>IsEnabled</c> is the
/// plan's (<see cref="PanelWire.PlaceholderEnabled"/>), read when UI Automation
/// asks, since `bind.disabled` moves without a rebuild.
/// </summary>
internal sealed partial class PlaceholderTilePeer : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer
{
    private readonly PlaceholderTile _tile;

    internal PlaceholderTilePeer(PlaceholderTile tile) : base(tile) { _tile = tile; }

    protected override bool IsEnabledCore() => PanelWire.PlaceholderEnabled(_tile.Disabled);
}

/// <summary>
/// A tile that shows a picture the core sends: the one it shows now, what holds
/// it, and the ground behind it where the core says one (row 664).
/// </summary>
internal interface IPictureTile
{
    string? Picture { get; set; }

    ContentControl? Host { get; }

    Border? Ground { get; }
}

/// <summary>
/// An `element_preview`'s square (the Layers row's `lp_preview`): a white,
/// bordered tile that UI Automation can SEE, as <see cref="SwatchTile"/> is.
/// It draws as the `Border` it replaced; the peer is the only addition.
/// </summary>
internal sealed partial class PreviewTile : Grid, IPictureTile
{
    public string? Picture { get; set; }

    public ContentControl? Host { get; set; }

    public Border? Ground { get; set; }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}

/// <summary>
/// Fork B2: the colour bar's surface. A panel has no automation peer, so this
/// one is given the plain element peer, as <see cref="SwatchTile"/> is, and the
/// bar's AutomationId reaches the rendered tree.
/// </summary>
internal sealed partial class ColorBarSurface : Grid
{
    private FrameworkElement? _mark;

    /// <summary>
    /// The mark over the picture, where the engine says that the colour is: a
    /// white ring in the square, a white line with a black edge across the strip.
    /// </summary>
    internal void ShowMark((double X, double Y)? at, bool square, double width)
    {
        if (at is not { } place)
        {
            if (_mark is not null) { _mark.Visibility = Visibility.Collapsed; }
            return;
        }
        if (_mark is null)
        {
            var white = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.White);
            _mark = square
                ? new Grid
                {
                    Width = 12,
                    Height = 12,
                    Children =
                    {
                        // A thin dark ring around the white one, for a place that is white itself.
                        new Microsoft.UI.Xaml.Shapes.Ellipse { Width = 12, Height = 12, Stroke = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0x80, 0, 0, 0)), StrokeThickness = 1 },
                        new Microsoft.UI.Xaml.Shapes.Ellipse { Width = 10, Height = 10, Stroke = white, StrokeThickness = 2 },
                    },
                }
                : new Border { Width = width, Height = 4, Background = white, BorderThickness = new Thickness(1), BorderBrush = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Black) };
            (_mark.HorizontalAlignment, _mark.VerticalAlignment, _mark.IsHitTestVisible) = (HorizontalAlignment.Left, VerticalAlignment.Top, false);
            _mark.RenderTransform = new Microsoft.UI.Xaml.Media.TranslateTransform();
            Children.Add(_mark);
        }
        _mark.Visibility = Visibility.Visible;
        if (_mark.RenderTransform is Microsoft.UI.Xaml.Media.TranslateTransform move)
        {
            (move.X, move.Y) = square ? (place.X - 6, place.Y - 6) : (0, place.Y - 2);
        }
    }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}

/// <summary>
/// O97 (flask STATUS 728): a `separator`'s host. A `Grid` has no automation peer,
/// so the separator's AutomationId reached no reader, and the rendered tree read
/// color_panel_content's `cp_swatch_rule` as ABSENT while the plan draws it. Its
/// peer reports the Separator control type, the one UI Automation has for a rule.
/// </summary>
internal sealed partial class SeparatorRuleHost : Grid
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new SeparatorRulePeer(this);
}

/// <summary>The plain element peer, reporting <see cref="Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Separator"/>.</summary>
internal sealed partial class SeparatorRulePeer : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer
{
    internal SeparatorRulePeer(FrameworkElement owner) : base(owner) { }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
        Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Separator;
}

/// <summary>
/// The plain element peer, reporting <see cref="Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Group"/>:
/// a row of option controls (<see cref="RadioGroupRow"/>, <see cref="IconGroupRow"/>).
/// A StackPanel has no automation peer, so the leaf's id on the row reached no
/// reader and the rendered tree read the leaf ABSENT while its options drew
/// (flask STATUS 798, measured on color_picker and artboard_options through the
/// engine opener). A group of choices is a Group in UI Automation.
/// </summary>
internal sealed partial class GroupRowPeer : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer
{
    internal GroupRowPeer(FrameworkElement owner) : base(owner) { }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
        Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Group;
}

/// <summary>
/// The gradient slider's surface (<c>DrawGradientSlider</c>): a `UserControl`,
/// so it can take focus and its keys (a `Canvas` is a panel and cannot), hosting
/// the `Canvas` the picture is drawn in. It is given the plain element peer, as
/// <see cref="ColorBarSurface"/> is, and `grad_slider` reaches the rendered tree.
/// </summary>
internal sealed partial class GradientSliderSurface : Microsoft.UI.Xaml.Controls.UserControl
{
    /// <summary>The canvas the picture is drawn in, at the surface's origin.</summary>
    internal readonly Microsoft.UI.Xaml.Controls.Canvas Surface = new();

    internal GradientSliderSurface()
    {
        Content = Surface;
    }

    /// <summary>The widget id and plan path its gestures are addressed to.</summary>
    internal string Widget = "";
    internal string? PlanPath;

    /// <summary>The layout it was last drawn with; null when the rect holds no bar.</summary>
    internal GradientSliderWire.Layout? Geometry;

    /// <summary>`stop` or `midpoint` between a press and its lift, else null.
    /// It lives on the surface, which a redraw keeps, never on a marker, which
    /// every redraw replaces.</summary>
    internal string? Held;

    /// <summary>The index of the marker the last press took (a stop's or a
    /// midpoint's), kept past the lift so a double read after it names it.</summary>
    internal int HeldIndex = -1;

    /// <summary>The kind the last press took (`stop` or `midpoint`), kept past the lift.</summary>
    internal string? LastHeld;

    /// <summary>jas STATUS-flask 974: a double marked on a press, sent after the
    /// release that closes it, as the canvas's double is (`DoubleClickGate`).</summary>
    internal readonly DoubleClickGate Double = new();

    /// <summary>The last press on a stop that did not complete a double.</summary>
    internal GradientSliderWire.Press? LastPress;

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}

/// <summary>
/// jas §373: a panel's control surface. A `Canvas` has no automation peer, so
/// the panel content id set on it reached no reader, as a `Border`'s did
/// (<see cref="SwatchTile"/>); the plain element peer is the only addition.
/// </summary>
internal sealed partial class PanelHost : Microsoft.UI.Xaml.Controls.Canvas
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}

/// <summary>
/// The place that holds a pane's keyboard when no control of it does (flask
/// §656): one pixel, unseen, unhittable. WinUI focuses only a tab stop, and a
/// round of Tab then stopped at one such place in every pane (row 746). So it is
/// a stop by itself only where <see cref="Stop"/> says so, and in any other pane
/// only while it holds the keyboard it was given. A screen reader meets it in the
/// same cases: one marked Raw while it had the keyboard was read as the panel
/// round it, with no name.
/// </summary>
internal sealed partial class FocusPlace : ContentControl
{
    private bool _stop;

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new GroupRowPeer(this);

    internal FocusPlace()
    {
        (Width, Height, Opacity) = (1, 1, 0);
        (IsHitTestVisible, UseSystemFocusVisuals) = (false, false);
        Offer(false);
        LostFocus += (_, _) => Settle();
    }

    /// <summary>Whether a round of Tab stops here.</summary>
    internal bool Stop
    {
        get => _stop;
        set { _stop = value; Settle(); }
    }

    /// <summary>Give it the keyboard.</summary>
    internal void Take(FocusState how)
    {
        Offer(true);
        if (!Focus(how)) { Settle(); }
    }

    private void Offer(bool on)
    {
        IsTabStop = on;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAccessibilityView(this, on
            ? Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Content
            : Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
    }

    // The window losing the keyboard is not this place losing it: it comes back
    // here, and it could not to a control that is no tab stop.
    private void Settle() =>
        Offer(_stop || (XamlRoot is { } root && ReferenceEquals(FocusManager.GetFocusedElement(root), this)));
}

/// <summary>
/// Row 309b: a hit surface. A Border has an automation peer only while it has a
/// Name, so a surface with no plan summary (an EMPTY Name, by the ruling) left
/// the UI Automation tree, taking its HelpText (the harness's row key) and a
/// select square's AutomationId with it: measured, 0 of the 9 such surfaces on
/// the default dock were found. Border is sealed, so a surface is this Grid,
/// with the Background and border a Border gave it and its own Group peer, the
/// shape it had before, whatever its Name.
/// </summary>
internal sealed partial class HitSurface : Grid
{
    /// <summary>Row 662: a section's header presses this; null on any other surface.</summary>
    internal Action? Press { get; set; }
    internal bool Folded { get; set; }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        Press is null ? new GroupRowPeer(this) : new SectionHeaderPeer(this);
}

/// <summary>
/// Row 662: a section's header for a screen reader and a driver: a button that
/// is expanded or collapsed. A press of either kind is the header's own click.
/// </summary>
internal sealed partial class SectionHeaderPeer : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer,
    Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider, Microsoft.UI.Xaml.Automation.Provider.IExpandCollapseProvider
{
    private readonly HitSurface _header;

    internal SectionHeaderPeer(HitSurface owner) : base(owner) { _header = owner; }

    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() =>
        Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Button;

    protected override object GetPatternCore(Microsoft.UI.Xaml.Automation.Peers.PatternInterface pattern) =>
        pattern is Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke
            or Microsoft.UI.Xaml.Automation.Peers.PatternInterface.ExpandCollapse ? this : base.GetPatternCore(pattern);

    public Microsoft.UI.Xaml.Automation.ExpandCollapseState ExpandCollapseState => _header.Folded
        ? Microsoft.UI.Xaml.Automation.ExpandCollapseState.Collapsed
        : Microsoft.UI.Xaml.Automation.ExpandCollapseState.Expanded;

    // Off the caller's stack: the press redraws the pane, and this header with it.
    public void Invoke() => _header.DispatcherQueue.TryEnqueue(() => _header.Press?.Invoke());
    public void Expand() { if (_header.Folded) { Invoke(); } }
    public void Collapse() { if (!_header.Folded) { Invoke(); } }
}

/// <summary>
/// Row 314: a floating dock's title strip (<c>float{id}_title</c>), which a
/// person drags to move the dock and double-clicks to redock it. The spec gives
/// the strip no text, so it has no Name, and as a Border it had no automation
/// peer: a driver could not find it by its id. It is this Grid instead, with
/// its own Group peer, as <see cref="HitSurface"/> is.
/// </summary>
internal sealed partial class FloatTitleBar : Grid
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new GroupRowPeer(this);
}

/// <summary>#431: an `icon_button_group`'s row of option buttons, a type of its own
/// so the value applier can tell it from any other StackPanel.</summary>
internal sealed partial class IconGroupRow : StackPanel
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new GroupRowPeer(this);
}

/// <summary>#434: a `reference_point_widget`'s grid of anchor cells, a type of its
/// own so the value applier can tell it from any other Grid; its peer makes the
/// widget id visible to UI Automation.</summary>
internal sealed partial class AnchorGrid : Grid
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(this);
}

/// <summary>S3: a `radio_group`'s row of option radios, a type of its own so the
/// value applier can tell it from any other StackPanel.</summary>
internal sealed partial class RadioGroupRow : StackPanel
{
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() =>
        new GroupRowPeer(this);

    /// <summary>Option i's radio, whether it sits in the row itself or in the
    /// Viewbox that fits it to a short row (finding 14).</summary>
    internal RadioButton? RadioAt(int i) => Children[i] switch
    {
        RadioButton r => r,
        Viewbox { Child: RadioButton r } => r,
        _ => null,
    };
}

/// <summary>
/// jas STATUS-flask 974: the system's double-click time and rectangle, read
/// each press so a person's setting is honoured at once. The rectangle's
/// metrics are physical pixels centred on the first press; the half-widths are
/// returned, and the caller turns them into DIPs.
/// </summary>
internal static partial class DoubleClickMetrics
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern uint GetDoubleClickTime();

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern int GetSystemMetrics(int index);

    private const int SmCxDoubleClk = 36;
    private const int SmCyDoubleClk = 37;

    /// <summary>The double-click time in milliseconds.</summary>
    internal static uint TimeMs() => GetDoubleClickTime();

    /// <summary>The double-click rectangle's half-width and half-height, in physical pixels.</summary>
    internal static (double X, double Y) HalfRectPx() =>
        (GetSystemMetrics(SmCxDoubleClk) / 2.0, GetSystemMetrics(SmCyDoubleClk) / 2.0);
}
