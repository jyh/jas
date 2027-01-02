using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Controls;
using Windows.Win32;
using Windows.Win32.Graphics.Direct3D;
using Windows.Win32.Graphics.Direct3D11;
using Windows.Win32.Graphics.Dxgi;
using Windows.Win32.Graphics.Dxgi.Common;
using WinRT;

namespace SbWinUi;

/// <summary>
/// <c>ISwapChainPanelNative</c>, hand-declared. MOVED HERE VERBATIM from
/// <c>SwapChainHost.cs</c>, which this file replaces.
///
/// The ONE interop type here that is not generated: it lives in Windows App SDK
/// metadata rather than Win32 metadata, so CsWin32 does not see it and
/// windows-rs has no binding for it either. One method, no inheritance beyond
/// IUnknown, so transcribing it carries none of the vtable-order risk that made
/// hand-writing IDXGIFactory2 a bad idea.
/// </summary>
[ComImport]
[Guid("63aad0b8-7c24-40ff-85a8-640d944cc325")]
[InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface ISwapChainPanelNative
{
    void SetSwapChain(IntPtr swapChain);
}

/// <summary>What <see cref="SurfacePolicy"/> answers about one proposed surface.</summary>
internal enum Decision
{
    /// <summary>A usable surface. Resize to it.</summary>
    Accept,

    /// <summary>A zero dimension AFTER a surface exists. Keep the last good one and SAY SO.</summary>
    Refuse,

    /// <summary>A zero dimension BEFORE a surface exists. Wait for the next layout pass.</summary>
    Defer,
}

/// <summary>
/// F-6's repair: THREE-VALUED, and the shell's only answer to a zero.
///
/// ⛔ WHAT IT REPLACES. `Math.Max(1, e.NewSize.Width)` sat at three sites in two
/// KINDS: the first-layout guard (`MainWindow.xaml.cs:83-84` at 3c8fddce, kept
/// because "creating a swapchain at 0x0 fails in a way that reads as a device
/// fault") and the two later-resize guards (`SwapChainHost.cs:180-181`, `:329-330`).
/// One spelling, two meanings, and the later one was a LIE: a window squeezed to
/// zero height was resized to 1 px and reported as a success, so the receipt
/// named a surface the user never had.
///
/// The two kinds are now two answers. Before a surface exists a zero is a
/// DEFERRAL -- refusing there bricks startup, because the panel genuinely has no
/// size until it is laid out. After one exists a zero is a REFUSAL: the last
/// good surface is kept, the swapchain is not touched, and the row says
/// `RESIZE REFUSED 1184x0 -- surface stays 1184x726`.
///
/// PURE, and that is what makes it testable without a window: `SB_SURFACE_PROBE`
/// drives this function directly (receipt `policy=PROBE`) while a real squeezed
/// window drives it through the window manager (receipt `policy=EVENT`). Two
/// routes, one decision procedure, and the probe is the control for the link
/// rather than a substitute for it.
/// </summary>
internal static class SurfacePolicy
{
    /// <summary>Decide one proposed surface. No side effects, no logging, no clamp.</summary>
    internal static Decision Decide(uint w, uint h, bool hasSurface)
    {
        if (w == 0 || h == 0)
        {
            return hasSurface ? Decision.Refuse : Decision.Defer;
        }
        return Decision.Accept;
    }
}

// ---------------------------------------------------------------------------
// THE COMMAND QUEUE'S VOCABULARY
// ---------------------------------------------------------------------------
//
// One class per verb rather than one class with a `kind` field: the drain has to
// treat Resize, Repaint and Pointer DIFFERENTLY (latch, collapse, never
// coalesce), and a switch over a tag would put that distinction in a comment.

internal abstract class Cmd
{
}

internal sealed class AttachCmd : Cmd
{
    internal uint Width;
    internal uint Height;
    internal float ScaleX;
    internal float ScaleY;
}

internal sealed class ResizeCmd : Cmd
{
    internal uint Width;
    internal uint Height;
    internal long ArrivedMs;
    internal string Source = "EVENT";
}

internal sealed class RepaintCmd : Cmd
{
    internal string Cause = "repaint";
}

/// <summary>The engine opener (piece 2): open dialog `Id` in the engine with
/// literal params `Params` (`jas_dialog_open`), as `SB_DIALOG_OPEN` asks.</summary>
internal sealed class DialogOpenCmd : Cmd
{
    internal string Id = "";
    internal string Params = "{}";
}

/// <summary>One key (W5-3b), queued like a pointer event. Sent to the engine
/// by `jas_dispatch_action` as `{"key", "mods"}` (jas §314).</summary>
internal sealed class KeyCmd : Cmd
{
    internal uint Code;
    internal uint Mods;
    /// <summary>A resend after `NeedsClipboard`: the request carries <see cref="Clipboard"/>.</summary>
    internal bool ClipboardCarried;
    internal string? Clipboard;
    /// <summary>jas §644/#753: the focused panel's content id, for a key sent to
    /// the panel door; null for the document's key door.</summary>
    internal string? Panel;
    /// <summary>The key is held down and says itself again.</summary>
    internal bool Repeat;
}

/// <summary>A key that counts while it is held, down or up; an empty name: the
/// window lost the keyboard.</summary>
internal sealed class KeyHeldCmd : Cmd
{
    internal string Key = "";
    internal bool Down;
    internal uint Mods;
}

internal sealed class WheelCmd : Cmd
{
    internal double X;
    internal double Y;
    internal double Dx;
    internal double Dy;
    internal uint Mods;
}

internal sealed class PointerCmd : Cmd
{
    internal uint Kind;
    internal double X;
    internal double Y;
    internal uint Mods;
}

/// <summary>The counters a gesture accumulated on the UI thread, reported once the
/// core has seen its Release. `selected` can only be read where the engine lives.</summary>
internal sealed class PointerReportCmd : Cmd
{
    internal string Kind = "REAL";
    internal uint PointerId;
    internal string Device = "Unknown";
    internal string Hit = "PANEL";
    internal int Press;
    internal int Move;
    /// How many `PointerMoved` events named a pointer FRAME the shell had
    /// already applied. Reported, never silently dropped -- see
    /// `MainWindow.OnPointerMoved`.
    internal int DupFrames;
    /// Every `PointerMoved` raised for this gesture, counted BEFORE the
    /// suppression decision. `MovesRaised == Move + DupFrames` is the identity
    /// that makes `DupFrames` checkable rather than merely present.
    internal int MovesRaised;
    internal int Release;
    /// G11 step 3: 1 when the shell sent the engine a double-click after THIS
    /// release (`DoubleClickGate`), else 0. The harness holds it to the script:
    /// exactly the double's second release reads 1.
    internal int Double;
    internal double PressX;
    internal double PressY;
    internal double ReleaseX;
    internal double ReleaseY;
}

internal sealed class LoadCmd : Cmd
{
    internal byte[] Svg = Array.Empty<byte>();
    internal string Label = "";
}

internal sealed class SceneCmd : Cmd
{
    internal string Scene = "";
}

internal sealed class DumpCmd : Cmd
{
    internal string Path = "";
}

internal sealed class HashCmd : Cmd
{
    internal string Label = "RETAINED";
}

internal sealed class DpiCmd : Cmd
{
    internal double Scale = 1.0;
}

/// <summary>
/// The XAML thread finished the sleep `SB_UI_STALL_MS` asked for, and says so
/// FROM THE SLEEP'S OWN CONTINUATION.
///
/// ⛔ WHY THE UI ARM NEEDS A COMMAND AT ALL. O3's `STALL` row is written by the
/// drain that runs AFTER the stall, and that drain was reachable only from the
/// render-thread arm: with `SB_UI_STALL_MS` set alone the row was never written
/// and the harness timed out at 140 s with nothing to read. The sleeping thread
/// cannot write the row either -- what the row must carry (what was requested
/// during the stall, what was painted after it) is known only on the render
/// thread. So the UI thread reports that it woke, and the render thread arms the
/// same latch the render arm arms.
///
/// It also carries the TID OF THE THREAD THAT ACTUALLY SLEPT, because the row's
/// `stall-tid` field is the whole point of the control and the old status text
/// said "slept on the render thread" on an arm where the render thread never
/// slept at all.
/// </summary>
internal sealed class UiStallDoneCmd : Cmd
{
    internal int Ms;
    internal int Tid;
}

/// <summary>Re-read the menu from the core and publish it for the UI thread.</summary>
internal sealed class MenuRefreshCmd : Cmd
{
    internal string Cause = "opening";
}

/// <summary>Write the document as SVG. The path is chosen on the UI thread (a
/// picker lives there); the SERIALIZATION is a call for the engine and so
/// happens here (BL2).</summary>
internal sealed class SaveCmd : Cmd
{
    internal string Path = "";
    internal SaveThen Then;
}

/// <summary>What waits for a save that wrote its file: nothing, the closing of
/// its tab, or Save All's next document (and then the window).</summary>
internal enum SaveThen { Stay, CloseTab, NextThenCloseWindow }

/// <summary>Save the document in front into its own file; one that has none, or
/// Save As, asks the UI thread for a place.</summary>
internal sealed class SaveRequestCmd : Cmd
{
    internal bool AskPlace;
}

/// <summary>Load an SVG the UI thread chose. Same split as <see cref="SaveCmd"/>.</summary>
internal sealed class OpenCmd : Cmd
{
    internal string Path = "";
}

/// <summary>One op envelope of Q6's replay, applied where it is made and never
/// queued: no act of a person's is a bare document op.</summary>
internal sealed class OpCmd
{
    internal string OpJson = "";
    internal string Label = "";
}

internal sealed class QuitCmd : Cmd
{
}

/// <summary>
/// jas §299: a person asked to quit (`menu` or the window's X, `window`). The
/// ENGINE runs `quit`; its reply decides whether the window closes or stays
/// to show a dialog (<see cref="ApplyCloseWindow"/>).
/// </summary>
internal sealed class QuitRequestCmd : Cmd
{
    internal string Via = "";
}

/// <summary>
/// Open a pane of the registry (the toolbar, or a dock group) on a panel: read
/// its plan and publish it under the pane's KEY. Re-opening a key switches its
/// panel (a dock group's tab).
/// </summary>
internal sealed class DockOpenCmd : Cmd
{
    internal string Name = "";
    internal long AvailW;
}

/// <summary>A dock layout as the core answered it (`jas_layout_state`'s JSON), with the panel list its tabs are labelled from.</summary>
internal sealed record DockSnapshot(string Name, string LayoutJson, string PanelListJson, string Cause = "open");

/// <summary>
/// One `layout_apply` verb for the engine's dock layout (FP-3): the chevron's
/// `toggle_group_collapsed`. `Group` is the dock group's key, so the answer is
/// drawn on the group the person touched; `Via` is `hand` or `synth`.
/// </summary>
internal sealed class LayoutOpCmd : Cmd
{
    internal string Op = "";
    internal string Group = "";
    internal string Via = "hand";
}

/// <summary>(A) W1b: a client attached to the agent pipe; the engine starts it a fresh session.</summary>
internal sealed class McpAttachCmd : Cmd
{
    internal bool Attached = true;
}

/// <summary>(A) W1b: one whole line from the agent client, as its bytes (McpWire.LineSplitter).</summary>
internal sealed class McpLineCmd : Cmd
{
    internal byte[] Line = Array.Empty<byte>();
}

/// <summary>(A) W1c: the accept bar's Accept or Reject, decided by the artist.</summary>
internal sealed class McpDecideCmd : Cmd
{
    internal bool Accept;
    internal string Via = "hand";
}

/// <summary>
/// Row 313: the right dock's plan width changed (the splitter's answer). Sets
/// the width a right-dock group opens at and re-plans every live one.
/// </summary>
internal sealed class DockWidthCmd : Cmd
{
    internal long AvailW;
}

/// <summary>
/// Q-flask-2: an edge group's pane is planned at this width from now on; a
/// pane already open at another width is re-planned at it.
/// </summary>
internal sealed class PaneWidthCmd : Cmd
{
    internal string Key = "";
    internal long AvailW;
}

/// <summary>
/// R1-4b S2: ask `jas_layout_edge_rects` for the edge-dock rects over the
/// canvas cell (W x H, in DIPs, at the origin: the rects come back in the
/// cell's own coordinates). `Cause` names what asked.
/// </summary>
internal sealed class EdgeRectsCmd : Cmd
{
    internal double W;
    internal double H;
    internal string Cause = "";
    /// <summary>The ask's number (jas 836 Low 2): an answer to any but the newest ask is dropped.</summary>
    internal int Seq;
}

/// <summary>
/// The panes (`jas_panes`): the room in DIPs, and what a hand does there, if
/// anything (<see cref="PanesWire.Ask"/>). The answer comes as <see cref="Canvas.PanesLaid"/>.
/// </summary>
internal sealed class PanesCmd : Cmd
{
    internal double W;
    internal double H;
    internal string? Hand;
    internal string? Pane;
    internal int? At;
    internal double X;
    internal double Y;
}

internal sealed class PaneOpenCmd : Cmd
{
    internal string Key = "";
    internal string PanelId = "";
    internal long AvailW;
}

/// <summary>Open a panel: read its plan and publish it for the UI thread (W2-5).</summary>
internal sealed class PanelOpenCmd : Cmd
{
    internal string PanelId = "";
    internal long AvailW;

    /// <summary>
    /// WHO opened it: `app` for the pane's first panel, `hand` for a person's
    /// choice in the selector (W2b-2). It is on the open row.
    /// </summary>
    internal string Via = "app";
}

/// <summary>The open drawings are to be stored (<see cref="Canvas.KeepFolder"/>).</summary>
internal sealed class KeepCmd : Cmd { }

/// <summary>
/// A person chose a menu item the shell does not run itself. The shell reports
/// WHICH item; the engine runs its action (`jas_dispatch_action`, BL1).
/// </summary>
internal sealed class MenuActionCmd : Cmd
{
    internal string ItemId = "";
    internal string Action = "";
    /// <summary>The chosen row of the submenu <see cref="ItemId"/>, where the engine gives the rows.</summary>
    internal int? Row;
    /// <summary>A resend after `NeedsClipboard`: the request carries <see cref="Clipboard"/>.</summary>
    internal bool ClipboardCarried;
    internal string? Clipboard;
    /// <summary>The whole request, of an act that is no menu line: the colour picked on the screen.</summary>
    internal string? Whole;
}

/// <summary>A hand that drags rows of a panel's list (`jas_row_drag`).</summary>
internal sealed class RowDragCmd : Cmd
{
    /// <summary>What the hand does (<see cref="RowWire.Ask"/>).</summary>
    internal string Ask = "";
    /// <summary>A move over the rows: of those that follow each other only the last one counts.</summary>
    internal bool Over;
    /// <summary>Takes the engine's answer, on the UI thread.</summary>
    internal Action<string>? Told;
}

/// <summary>
/// Row 257 D4: READ a row's context menu (`jas_panel_row_menu`) for the pane
/// to draw. It is queued right after the row's `secondary_press`, so the menu
/// is read in the selection that press left. A pick is a <see cref="PanelClickCmd"/>
/// with <see cref="PanelClickCmd.MenuIndex"/>.
/// </summary>
internal sealed class RowMenuCmd : Cmd
{
    internal string PanelId = "";
    internal string Path = "";
    internal string Via = "hand";
}

/// <summary>
/// A dock group's panel menu (the owner's note 3, 2026-10-12). `Index` &lt; 0
/// READS the menu (`jas_panel_menu`) and posts its rows to the UI thread to
/// draw; `Index` &gt;= 0 RUNS that item in the engine with its panel active
/// (`jas_dispatch_action`, `{"panel","menu_index"}`). The shell names the
/// panel and the index; the core reads the item's action and params.
/// </summary>
internal sealed class PanelMenuCmd : Cmd
{
    internal string Group = "";
    internal string PanelId = "";
    internal int Index = -1;
    /// <summary>jas §915: an `items_from` item's row, sent as `"row"`; -1 for a plain item.</summary>
    internal int Row = -1;
    internal string Via = "hand";
}

/// <summary>
/// A person clicked a panel control. The shell reports WHICH control and the
/// modifier keys; the engine runs what the panel spec declares (BL1, A6).
/// </summary>
internal sealed class PanelClickCmd : Cmd
{
    internal string PanelId = "";
    internal string Widget = "";
    /// <summary>W2b-19: the leaf's plan path, as the plan printed it, or null.</summary>
    internal string? Path;
    internal bool Alt;
    internal bool Shift;
    internal bool Ctrl;
    internal bool Meta;

    /// <summary>
    /// The widget event (W2b-2): `click` for a press, `commit` for a value.
    /// Only `WIDGET_EVENTS.md`'s names are sent; the core refuses the rest.
    /// </summary>
    internal string Event = "click";

    /// <summary>
    /// A commit's TEXT, exactly as the control held it, or null for a press.
    /// The core parses it by the widget's kind; this shell never does.
    /// </summary>
    internal string? Value;

    /// <summary>
    /// A timer tick's `seq` (jas 864 item 4): the start's own number, echoed so
    /// the engine runs only that start. Null on every other act.
    /// </summary>
    internal long? Seq;

    /// <summary>
    /// A slider gesture's RAW parameters (`WIDGET_EVENTS.md` §The stops kind),
    /// sent as an OBJECT `value` by <see cref="PanelWire.GestureJson"/>; null for
    /// every other act. Set, it replaces <see cref="Value"/> on the wire and in
    /// the row.
    /// </summary>
    internal Dictionary<string, object>? Gesture;

    /// <summary>
    /// jas item 40: a `keydown`'s key, as its W3C name (`PanelWire.KeyName`);
    /// null for every other act.
    /// </summary>
    internal string? Key;

    /// <summary>
    /// Row 257 D4: a row context menu's pick, the item's index in the DECLARED
    /// list; null for every other act. Set, the act crosses as
    /// <see cref="RowMenuWire.PickJson"/> (the index a JSON number, which the
    /// engine requires), and runs through the click's whole reply path.
    /// </summary>
    internal int? MenuIndex;

    /// <summary>
    /// WHO clicked: `hand` for a person, `synth:&lt;step&gt;` for Q6's replay.
    /// It is on every row the click writes, so a row can never claim a
    /// provenance its caller did not give it.
    /// </summary>
    internal string Via = "hand";
}

/// <summary>
/// S2: a widget of the OPEN dialog, acted on (`jas_dialog_event`, #420). The
/// act is a panel click's fields with no panel: a dialog's buttons carry no
/// id, so `Path` is their address.
/// </summary>
internal sealed class DialogEventCmd : Cmd
{
    internal PanelClickCmd Act = new();

    /// <summary>The request of an Enter (`KeyWire.Request`), which acts on the
    /// dialog and on no widget by name; null for a widget's act.</summary>
    internal string? Key;
}

/// <summary>S2: Escape, or the dialog frame's close box (`jas_dialog_dismiss`).</summary>
internal sealed class DialogDismissCmd : Cmd
{
    internal string Via = "hand";

    /// <summary>The close box and a press outside close the dialogs beneath too; Escape only the top one.</summary>
    internal bool All;
}

/// <summary>
/// S2: one published reading of the open dialog, IMMUTABLE for the reason
/// <see cref="PanelSnapshot"/> is. `Reading` is null when the engine's reply
/// could not be read, which the UI shows as an error, never as "closed".
/// `Opener` is the panel control whose act opened the dialog shown, where a
/// flyout is placed (#783); null when no panel control opened it.
/// </summary>
internal sealed record DialogSnapshot(DialogReading? Reading, long AvailW, long Seq, string Cause,
                                      DialogOpener? Opener = null);

/// <summary>#783: the panel control whose act opened a dialog, by its plan path.</summary>
internal sealed record DialogOpener(string Panel, string Widget, string? Path);

/// <summary>
/// Replay Q6's click sequence on the open panel's widget (W2-6, `SB_PANEL_SYNTH`).
/// </summary>
internal sealed class PanelSynthCmd : Cmd
{
    internal string PanelId = "";
    internal string Widget = "";
}

/// <summary>
/// Replay W2b-3's value sequence on the open panel (`SB_PANEL_COMMIT`,
/// `SB_PANEL_PRESS`): two commits into <see cref="Commit"/>, two presses of
/// <see cref="Press"/>.
/// </summary>
internal sealed class PanelValueSynthCmd : Cmd
{
    internal string PanelId = "";
    internal string Commit = "";
    internal string Text = "";
    internal string Press = "";
}

/// <summary>
/// One published reading of an open panel: the plan bytes as the core wrote
/// them, and the sequence number that dates them.
///
/// ⛔ IMMUTABLE, FOR THE SAME REASON AS <see cref="MenuSnapshot"/>: the render
/// thread builds one and swaps the reference, and the UI thread reads whatever
/// is there, so it can never see a half-written plan. `Seq` lets the drawn row
/// say how many publications it skipped. `AvailW` is the width the plan was
/// laid out at when the view must draw at that width (an edge group,
/// Q-flask-2); 0 means the view's own.
/// </summary>
internal sealed record PanelSnapshot(string PanelId, string PlanJson, long Seq, string Cause, long AvailW = 0);

/// <summary>
/// One published reading of the menu: the STATIC half, the DYNAMIC half, and
/// the sequence number that dates it.
///
/// ⛔ IMMUTABLE, AND THAT IS THE THREAD CONTRACT. The render thread builds one
/// and swaps the reference; the UI thread reads whatever is there. Nothing is
/// edited in place, so the UI thread can never observe a half-written menu —
/// which would look like a core defect and be a shell defect.
///
/// `Seq` is what turns §3.2's one-open staleness from a claim into a number on
/// the receipt (`state-age`): the UI thread records the `Seq` it drew and the
/// next row says how far behind it was.
/// </summary>
internal sealed record MenuSnapshot(string StructureJson, string StateJson, string RowsJson, long Seq);

/// <summary>
/// ⭐ THE RETAINED CANVAS. One object, one render thread, one engine.
///
/// WHAT IT REPLACES, AND WHY THE ONE-SHOT METHODS HAD TO GO. `SwapChainHost`
/// exposed `RenderFrame`, `RenderGoldens`, `RenderDocument` and
/// `RenderSelection`: four methods that each opened a workload, drew it and
/// returned, called SYNCHRONOUSLY FROM THE XAML THREAD -- `RenderFrame` from the
/// `Canvas.SizeChanged` handler. Three consequences, all measured:
///
///   * F-4 -- nothing was RETAINED. `RenderDocument` created an engine at entry
///     and freed it at exit, so after a resize there was no document to repaint;
///     the resize path repainted the PROBE.
///   * F-5 -- the resize path ran a 60-FRAME BENCHMARK. `SB_FRAMES` was read
///     inside `RenderFrame`, which the resize handler called: about 363 ms per
///     `SizeChanged` event at 984x526 (flask, kenai, N0b) for a frame the next
///     event would replace.
///   * F-3 -- every frame was painted and presented on the UI thread, so the
///     window could not pump messages while the core drew.
///
/// ⛔ AND BL2 IS WHY THIS IS A THREAD AND NOT A TASK. `ffi.rs:16-17`: "all calls
/// for a given engine must occur on the thread that created it. The core is
/// `Rc`-based and therefore not `Send`." A thread-pool continuation is a
/// DIFFERENT thread each time, so the engine would be called from many threads
/// and the ABI's one documented precondition would be violated on the happy
/// path. A dedicated `Thread` has a stable identity for the engine's whole life,
/// and that identity is printed on every receipt row (`render-tid=`), which is
/// how a reader checks the claim instead of believing it.
///
/// SO THE OWNERSHIP IS: the render thread owns the engine, the device, the
/// swapchain and the back buffer. The UI thread owns the panel and the window,
/// and its ONLY swapchain touch is `SetSwapChain` -- at handoff and again after
/// each successful `ResizeBuffers` -- posted FIRE-AND-FORGET. Nothing on either
/// side ever blocks on the other, because a wait in the resize path is the
/// deadlock the freeze names as stop 2.
/// </summary>
internal sealed unsafe class Canvas : IDisposable
{
    /// <summary>
    /// <c>D3D11_SDK_VERSION</c>, as a literal.
    ///
    /// CsWin32 does not generate it: the Win32 metadata carries it only as prose
    /// in the <c>D3D11CreateDevice</c> documentation, not as a constant. Written
    /// out with this note rather than silently, because a bare <c>7</c> in an
    /// interop call is exactly the kind of number a later reader cannot check.
    /// </summary>
    private const uint SdkVersion = 7;

    /// <summary>
    /// <c>DXGI_STATUS_OCCLUDED</c>, as a literal, for the same reason
    /// <c>SdkVersion</c> is one.
    ///
    /// FROM THE SDK ON THIS BOX -- winerror.h (10.0.22621.0, line 58184), under
    /// the heading "DXGI status (success) codes":
    ///
    ///   MessageText: The Present operation was invisible to the user.
    ///   #define DXGI_STATUS_OCCLUDED  _HRESULT_TYPEDEF_(0x087A0001L)
    ///
    /// A code whose documented meaning is "nobody saw this frame", filed by the
    /// platform as a SUCCESS. Its sign bit is clear, so <c>hr.Failed</c> is false
    /// and it must be tested for BY NAME or not at all.
    /// </summary>
    private const int StatusOccluded = unchecked((int)0x087A0001);

    /// <summary>How many resize arrival stamps one run's rows carry. See the use site.</summary>
    private const int ArrivalWindow = 200;

    /// <summary>
    /// How long the drain waits for the post-stall backlog before writing the
    /// STALL row with `resize-during-stall=none`.
    ///
    /// O3's resize is posted DURING the stall, so by the time the sleep ends the
    /// `ResizeCmd` is already queued and this timeout never fires. It exists so
    /// that a run where NOBODY resized still emits its STALL row instead of the
    /// render thread blocking in `Take()` with the row un-written -- a missing
    /// row and a `resize-during-stall=none` row look nothing alike, and only one
    /// of them can be read.
    /// </summary>
    private const int StallDrainGraceMs = 2000;

    /// <summary>
    /// How long <c>SB_PAINT_ON_UI</c>'s marshalled paint step waits for the
    /// UI thread before refusing BY NAME.
    ///
    /// ⚠️ THIS IS THE ONE PLACE THE RENDER THREAD WAITS ON THE DISPATCHER, and it
    /// exists only under the DESIGN-RED control knob. It is bounded because
    /// `SB_PAINT_ON_UI=1` and `SB_UI_STALL_MS=20000` together would otherwise
    /// hang: the thread that must run the paint is the thread that is asleep.
    /// The two controls answer different questions and are meant to be run
    /// separately; the bound is what makes running them together a REFUSAL
    /// instead of a hang somebody has to diagnose.
    /// </summary>
    private const int PaintOnUiWaitMs = 5000;

    /// <summary>
    /// How long a scene waits for a REAL hand when `SB_POINTER_WAIT_MS` says
    /// nothing. Named here rather than written at the two call sites, because a
    /// default that appears twice is a default that will disagree with itself
    /// once, and the README's knob table quotes exactly one number.
    /// </summary>
    private const int DefaultHandWaitMs = 30000;

    /// <summary>
    /// ⚖️ O3's SECOND CONTROL, AND IT IS DESIGNED TO GO RED (FREEZE §2 O3(a)).
    ///
    /// `SB_PAINT_ON_UI=1` marshals the paint AND the present through the
    /// `DispatcherQueue`, so `paint-tid == present-tid == ui-tid` on every row
    /// and O3's residency assertion FAILS BY CONSTRUCTION. That is the whole
    /// point: it is §5 stop 1's named fallback made visible, so a reader can see
    /// what the tid assertion looks like when it is not satisfied, rather than
    /// trusting that a green one was ever capable of red.
    ///
    /// ⛔ A SWITCH INSIDE THE PAINT STEP, NEVER A SECOND PAINT PATH. Two code
    /// paths would drift, and the day they differed the control would be
    /// measuring the drift rather than the thread. Read ONCE into a static so a
    /// run cannot change its answer half way through.
    /// </summary>
    private static readonly bool PaintOnUi =
        Environment.GetEnvironmentVariable("SB_PAINT_ON_UI") == "1";

    // ---- the pump ---------------------------------------------------------

    private readonly BlockingCollection<Cmd> _queue = new();
    private readonly Action<string> _report;
    private Thread? _thread;
    private DispatcherQueue? _ui;

    /// <summary>
    /// The panel. Held so the post-resize re-bind can reach it, and TOUCHED ONLY
    /// INSIDE A <c>_ui.TryEnqueue</c> CALLBACK -- that is what makes holding it
    /// legal. `panel.As&lt;ISwapChainPanelNative&gt;()` is a XAML interop call and
    /// `SwapChainHost.cs:257` at 3c8fddce already said so ("Must happen on the UI
    /// thread"). The half of that sentence this design supersedes is the second
    /// one, "so must every later Present" -- decided at the machine, never
    /// assumed (FREEZE §5 stop 1).
    /// </summary>
    private SwapChainPanel? _panel;

    // ---- the device, the swapchain, the surface ----------------------------

    private ID3D11Device? _device;
    private ID3D11DeviceContext? _immediate;
    private ID3D11Texture2D? _offscreen;
    private ID3D11Resource? _offscreenRes;
    private IDXGISwapChain1? _swapChain;

    // NO Marshal.ReleaseComObject ANYWHERE IN THE FRAME PATH, and that is a fix
    // rather than a style choice. Over sixty frames it corrupted the heap: the
    // host died with 0xC0000374 in ntdll. ReleaseComObject decrements a
    // reference the runtime is also tracking, so pairing it with an explicit
    // Marshal.Release double-releases. The RCW's own reference belongs to the
    // runtime; only the pointer taken by GetIUnknownForObject belongs to us.

    /// <summary>
    /// The swapchain's raw IUnknown, taken ONCE on the render thread and handed
    /// to the UI thread as a bare pointer.
    ///
    /// ⭐ A POINTER, NOT THE RCW, AND THAT IS THE CROSS-THREAD DECISION. Passing
    /// the managed RCW to the UI thread would put a COM object's lifetime in the
    /// hands of two threads' marshalling rules; passing the interface pointer
    /// does not, because DXGI objects are free-threaded and `SetSwapChain`
    /// addrefs whatever it keeps. Released once, in <see cref="Dispose"/>.
    /// </summary>
    private IntPtr _swapChainUnknown;

    private uint _width;
    private uint _height;
    private float _scaleX = 1f;
    private float _scaleY = 1f;

    /// <summary>
    /// Written on the render thread, read on the UI thread by
    /// <c>SurfacePolicy.Decide</c>'s `hasSurface` argument. `volatile` rather
    /// than locked: it is one bit that only ever goes false -> true, and the
    /// worst a stale read can do is DEFER one event that could have been
    /// refused -- which the next `SizeChanged` corrects, and which the receipt
    /// names (`policy=DEFER`) rather than hiding.
    /// </summary>
    private volatile bool _hasSurface;

    // ---- the retained document (coat 1) -----------------------------------

    /// <summary>
    /// THE ENGINE, CREATED ONCE AND HELD. `jas_engine_new` at Attach,
    /// `jas_engine_free` at Quit, both on the render thread (BL2).
    ///
    /// ⚖️ THE FORK, AS THE FREEZE DECIDED IT (§1.1): what the shell retains is the
    /// ENGINE HANDLE, not a display list. `jas_paint_document` exists precisely
    /// to REMOVE the display-list round trip (`ffi_paint.rs:648`), and BL1 says
    /// the shell holds a handle and never a document. So coat 1 is "the engine
    /// held once across resize, paint and input", and O1 proves IDENTITY from the
    /// core's own `EngineNew`/`EngineFree` crossings rather than from appearance.
    /// </summary>
    private IntPtr _engine;

    /// <summary>
    /// How many times THIS SHELL called <c>jas_load_svg</c>.
    ///
    /// ⚠️ LABELLED `loads(shell)` ON EVERY ROW BECAUSE IT IS NOT THE ORACLE.
    /// There is no `LoadSvg` crossing in the core (`ffi_instr.rs:56-73` carries
    /// eleven variants and none of them is a load; `ffi_paint.rs:506` records
    /// nothing), so this is the shell counting itself -- exactly the shape a
    /// reload-per-resize shell could lie about. O1's identity clause reads the
    /// CORE's `engines-created`/`engines-freed` instead, and its mutation clause
    /// catches the reload-on-a-held-engine shape that no counter here can see.
    /// </summary>
    private int _loadsShell;

    // ---- thread identity, on every row ------------------------------------

    private int _uiTid;
    private int _renderTid;
    private int _paintTid;
    private int _presentTid;
    private bool _renderHasDispatcher = true;

    // ---- the resize census (O2) -------------------------------------------

    private long _eventsTotal;
    private readonly HashSet<string> _distinctSizes = new();
    private readonly List<long> _arrivals = new();
    private long _firstArrivalMs = -1;

    /// <summary>Set by a <see cref="HashCmd"/>; consumed by the next paint.</summary>
    private string? _hashLabel;

    // =======================================================================
    // SB_PROBE (2026-10-10): THE UNATTENDED END-TO-END READING. After each
    // pointer release, and after each key, the render thread writes ONE file holding what the
    // gesture produced at every level a harness can judge without a person:
    // the core's document (and its selection), the open panel's resolved plan
    // (the widget tree as the core resolved it), and the hash of the frame now
    // on screen. It decides nothing; `prove_e2e.ps1` compares it with frozen
    // baselines and writes the certificate.
    // =======================================================================

    /// <summary>Where the probe is written (beside the exe), or null when the knob is unset.</summary>
    private static readonly string? ProbePath =
        Environment.GetEnvironmentVariable("SB_PROBE") is { } probe && !string.IsNullOrWhiteSpace(probe)
            ? probe.Trim()
            : null;

    private bool _probePending;

    /// <summary>The last menu action was deferred for a clipboard read (#514):
    /// its resend, not this pass, is the one SB_PROBE reads.</summary>
    private bool _menuDeferred;
    private int _probeSeq;
    private string? _lastHash;
    private string _lastHashSurface = "";

    private void ApplyProbe()
    {
        if (_engine == IntPtr.Zero || ProbePath is null) { return; }
        _probeSeq++;
        PaintAndHash("PROBE");
        try
        {
            // jas STATUS-flask 1042 item 3: closed is doc=none with no bytes.
            var (docState, doc) = ProbeWire.Doc(JasCore.jas_document_is_open(_engine), JasCore.TakeString(JasCore.jas_document_json(_engine)));
            var plan = Panel?.PlanJson ?? "";
            string selection;
            using (var d = System.Text.Json.JsonDocument.Parse(doc.Length == 0 ? "{}" : doc))
            {
                selection = d.RootElement.TryGetProperty("selection", out var sel) ? sel.GetRawText() : "null";
            }
            var docSha = ProbeWire.DocSha(docState, doc, Sha256Of);
            var planSha = plan.Length == 0 ? "NONE" : Sha256Of(plan);
            // §260: the canvas strip's tabs (name and active state), so `tree`
            // also watches the document tab. §265: NONE when the strip is not
            // open, UNREADABLE when its plan does not parse; both are written as
            // the sha too, never hashed, so neither can pass for a reading.
            var tabs = PanelWire.TabProbeReading(Panes.TryGetValue(CanvasPaneKey, out var strip), strip?.PlanJson);
            var tabSha = tabs is "NONE" or "UNREADABLE" ? tabs : Sha256Of(tabs);
            var frame = _lastHash ?? "NONE";
            // Row 275 C2: the open dialog, for a script's {"read": "dialog"}.
            var dialogSnap = Dialog;
            var dialog = ProbeWire.DialogField(dialogSnap is not null, dialogSnap?.Reading);
            var body = "{"
                + $"\"seq\":{_probeSeq},"
                + $"\"surface\":\"{_lastHashSurface}\","
                + $"\"frame_hash\":\"{frame}\","
                + $"\"doc_state\":\"{docState}\","
                + $"\"doc_sha\":\"{docSha}\","
                + $"\"dialog\":\"{dialog}\","
                + $"\"selection\":{selection},"
                + $"\"plan_panel\":\"{Panel?.PanelId ?? ""}\","
                + $"\"plan_sha\":\"{planSha}\","
                + $"\"tab\":{System.Text.Json.JsonSerializer.Serialize(tabs)},"
                + $"\"tab_sha\":\"{tabSha}\","
                + $"\"doc\":{(doc.Length == 0 ? "null" : doc)},"
                + $"\"plan\":{(plan.Length == 0 ? "null" : plan)}"
                + "}";
            var full = System.IO.Path.Combine(AppContext.BaseDirectory, ProbePath);
            System.IO.File.WriteAllText(full, body);
            // docs/TESTING.md section 6: the read-back is compared BYTE FOR BYTE with
            // the script's expected document, so the core's bytes are also written
            // ALONE: pulling `doc` back out of the body through a JSON parser would
            // re-serialize it (1.0 becomes 1) and compare a different document.
            System.IO.File.WriteAllText(System.IO.Path.ChangeExtension(full, ".doc.json"), doc);
            _report($"PROBE seq={_probeSeq} surface={_lastHashSurface} frame={frame} doc={docState} doc-sha={docSha} dialog={dialog} "
                  + $"selection={selection.Replace(" ", "")} plan={Panel?.PanelId ?? "NONE"} plan-sha={planSha} tab-sha={tabSha} "
                  + $"-> {ProbePath} {Tids()}");
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL PROBE threw {ex.GetType().Name}: {ex.Message} {Tids()}");
        }
    }

    // ---- N3's scenes: the latches the drain has to know about --------------
    //
    // ⛔ EVERY ONE OF THESE IS TOUCHED ONLY ON THE RENDER THREAD. They are the
    // state that makes `stall` and `pointer` observable WITHOUT blocking the
    // pump: a scene that waited for a hand by sleeping inside `ApplyScene`
    // would be waiting on a queue only it can drain, so the hand's own events
    // would never arrive. Both waits are therefore LATCHES plus a bounded
    // `TryTake` at the head of the loop.

    /// <summary>True once a present has succeeded. O3's DXGI eye is timed against
    /// the FIRST worker-thread present, so that present is named in the log.</summary>
    private bool _firstPresentSeen;

    /// <summary>ms the NEXT <see cref="RepaintOnce"/> sleeps for, then zeroed.</summary>
    private int _stallMs;

    /// <summary>The stall that actually happened, and the thread that slept.</summary>
    private int _stallSlept;
    private int _stallTid;
    private int _uiStallMs;

    /// <summary>Set when a render stall ENDS; cleared when the STALL row is written
    /// by the drain that applied the post-stall resize (or by the grace timeout).</summary>
    private bool _stallArmed;

    /// <summary>The LATEST size requested by a Resize in the drain being applied.</summary>
    private string _lastResizeRequested = "none";

    /// <summary>`TickCount64` after which a waited-for hand is `NOT RUN`. -1 = not waiting.</summary>
    private long _handDeadlineMs = -1;

    /// <summary>Which scene is waiting for the hand (`retained` or `pointer`).</summary>
    private string _handScene = "";

    /// <summary>How long the wait was asked to be, for the refusal's own text.</summary>
    private int _handWaitMs;

    /// <summary>A press arrived while waiting, so a timeout is a DIFFERENT refusal.</summary>
    private bool _handPressSeen;

    /// <summary>
    /// What moved the document between `A` and `A-MUT`: `SYNTHETIC` (the seam's
    /// control replayed a drag), `REAL` (a hand closed through the WinUI
    /// handlers) or `NONE` (no gesture was available and the clause is NOT RUN).
    ///
    /// ⛔ IT IS ON THE `A-MUT` ROW BECAUSE `A-MUT == A` IS THEN A CONSTRUCTION,
    /// NOT A FINDING. With no gesture the two hashes are equal by definition;
    /// without this field a reader would see O1.6 (`A != A-MUT`) red and read it
    /// as "the mutation did not reach the document", which is a claim about the
    /// pointer seam that this run cannot make. `mutation=NONE` is what turns
    /// that red into a NOT RUN.
    /// </summary>
    private string _mutation = "NONE";

    /// <summary>The scene posted <see cref="SceneCompleted"/> itself -- EARLY (`stall`,
    /// so the harness can resize DURING the stall) or LATE (`pointer`/`retained`
    /// waiting for a hand). <see cref="ApplyScene"/>'s `finally` must then not post
    /// a second one.</summary>
    private bool _scenePostsItsOwnCompletion;

    public string LastStatus { get; private set; } = "not started";

    /// The core tool the engine selects at attach (`jas_set_tool`), set by the
    /// window from SB_TOOL before `Attach`; 0 (selection) when unset. Written on
    /// the UI thread before the render thread creates the engine, read once there.
    public nuint ToolIndex { get; set; }

    public string Adapter { get; private set; } = "unknown";

    public string DebugLayer { get; private set; } = "off";

    /// <summary>The last resize, split into its three parts. "not resized" until one happens.</summary>
    public string ResizeCost { get; private set; } = "not resized";

    public uint Width => _width;

    public uint Height => _height;

    public bool HasSurface => _hasSurface;

    /// <summary>
    /// Raised ON THE UI THREAD after a drain that applied a resize, so a caller
    /// driving a LIST of sizes (`SB_RESIZE=1000x600,original`) can post the next
    /// step when the previous one has actually landed -- rather than sleeping,
    /// which measures the sleep.
    /// </summary>
    internal Action? SurfaceSettled { get; set; }

    /// <summary>
    /// Raised ON THE UI THREAD once a scene has run to completion on the render
    /// thread -- including the paths that refuse. The window uses it to drive the
    /// probe, the squeeze and the `SB_RESIZE` list, none of which may fire before
    /// the surface exists: `Attach` is asynchronous now, so a probe posted
    /// straight after it would read `hasSurface == false` and print DEFER on a
    /// row about a surface that exists.
    /// </summary>
    internal Action? SceneCompleted { get; set; }

    /// <summary>
    /// The menu the UI thread should draw, published by the render thread.
    ///
    /// ⛔ THIS IS §3.2's DECISION MADE VISIBLE, AND IT IS NOT A CACHE FOR
    /// SPEED. Coat 3's handoff is fire-and-forget by design — a blocking wait in
    /// the resize path is the 09/03 freeze's deadlock. But a menu `Opening`
    /// handler needs an ANSWER before it can populate, and it runs on the UI
    /// thread while the render thread may be inside a 360 ms paint. So the menu
    /// is drawn from the LAST published state and `Opening` enqueues a refresh
    /// for the NEXT open. That is a bounded one-open staleness, and `Seq` is
    /// what makes it visible on the receipt as `state-age` rather than merely
    /// true.
    ///
    /// ⛔ A REFERENCE SWAP OF AN IMMUTABLE RECORD, NEVER A MUTATION. Two threads
    /// touch this; an object edited in place would let the UI thread read a
    /// half-written menu, which would look like a core defect.
    /// </summary>
    internal volatile MenuSnapshot? Menu;

    /// <summary>The document has unsaved changes. Raised on the UI thread.</summary>
    internal Action<bool>? DocumentDirtyChanged { get; set; }

    /// <summary>
    /// Row 528: the active tool's canonical cursor token changed. Raised on
    /// the UI thread so <c>MainWindow</c> updates <c>CanvasCursorHost</c>.
    /// </summary>
    internal Action<string>? CursorChanged { get; set; }

    private string? _lastCursor;

    /// <summary>
    /// flask §556 finding H: the menu action a refused command chord names,
    /// posted to the UI thread for the menu item to run (`MainWindow.InvokeByKey`).
    /// </summary>
    internal Action<string>? MenuKeyChord { get; set; }

    /// <summary>
    /// flask §1146 (spec #1241): the engine left a canvas Tab unhandled (no tool
    /// captures the keyboard), so it goes on as the platform's focus traversal;
    /// true for Shift+Tab (backward). Posted to the UI thread
    /// (`MainWindow.OnTabLeftCanvas`).
    /// </summary>
    internal Action<bool>? TabLeftCanvas { get; set; }

    /// <summary>
    /// A new <see cref="Menu"/> has been published. Raised on the UI thread.
    ///
    /// ⚖️ THIS REPLACES §3.2's `Opening`-PULL, AND THE CHANGE IMPROVES THE
    /// DESIGN RATHER THAN WORKING AROUND IT. §3.2 chose "draw from the last
    /// published state, refresh on `Opening`" to avoid a UI-thread wait on a
    /// render thread that may be mid-paint — the right instinct. But it rests on
    /// a WinUI claim this seat cannot check (that a top-level `MenuBarItem`
    /// raises an `Opening` the shell can hook), and it accepts a one-open
    /// staleness as the price.
    ///
    /// ⇒ PUSHING COSTS NEITHER. The render thread already owns a
    /// `DispatcherQueue` handle and already posts to the UI thread; publishing a
    /// snapshot and announcing it is the same fire-and-forget handoff coat 3
    /// uses everywhere else. **There is no blocking wait, no platform event to
    /// verify, and no staleness at all** — the menu is rebuilt exactly when the
    /// core's answer changes, which is startup, an open, and a mutation.
    ///
    /// `menu-rebuilds` still counts them, so §7 stop 4's per-frame regression
    /// stays visible; it is now a count of CORE ANSWERS, not of menu openings.
    /// </summary>
    internal Action? MenuChanged { get; set; }

    /// <summary>How many times the render thread has rebuilt the menu (P4).</summary>
    private long _menuRebuilds;

    /// <summary>The static half, read ONCE — it cannot change without a rebuild.</summary>
    private string? _menuStructure;

    private bool _dirty;

    /// <summary>
    /// Raised ON THE UI THREAD after a hash row has been written. O1's
    /// `SB_RESIZE` walk steps on THIS and not on <see cref="SurfaceSettled"/>:
    /// the previous stop is not finished when its surface settles, it is
    /// finished when its hash has been taken.
    /// </summary>
    internal Action? HashTaken { get; set; }

    /// <summary>
    /// OFFSCREEN mode: Rust paints a texture WE own, and we copy it into the back
    /// buffer. DIRECT mode: Rust paints the back buffer itself.
    ///
    /// Both are legitimate designs, not a workaround and a real one. Direct is
    /// zero-copy and is what the variant wants; offscreen costs one full-surface
    /// GPU copy per frame and is what every compositor-hosted renderer that
    /// cannot touch the swapchain does.
    /// </summary>
    public static bool OffscreenMode =>
        Environment.GetEnvironmentVariable("SB_MODE") != "direct";

    internal Canvas(Action<string> report)
    {
        _report = report;
    }

    // =======================================================================
    // THE UI-THREAD SURFACE. Everything below this line ENQUEUES and returns.
    // =======================================================================

    /// <summary>
    /// Start the render thread and hand it a surface to build.
    ///
    /// ⛔ THE SPLIT IS THE POINT (FREEZE §1.3 / A7). `panel.CompositionScaleX/Y`
    /// and `panel.As&lt;ISwapChainPanelNative&gt;()` are XAML-object touches and
    /// belong to the UI thread; `D3D11CreateDevice` and
    /// `CreateSwapChainForComposition` do not. So the scale is read HERE, on the
    /// XAML thread, and crosses as two SCALARS; the render thread never receives
    /// a `panel` parameter it could dereference. The `DispatcherQueue` is
    /// captured HERE too, BEFORE the thread starts -- `GetForCurrentThread()` on
    /// the render thread returns null by design, and that null is asserted on
    /// every receipt row as `render-has-dispatcher=false`.
    /// </summary>
    internal bool Attach(DispatcherQueue ui, SwapChainPanel panel, uint width, uint height,
                         float scaleX, float scaleY)
    {
        var decision = SurfacePolicy.Decide(width, height, _hasSurface);
        if (decision != Decision.Accept)
        {
            // A zero at first layout is a DEFERRAL, not a refusal: the panel has
            // no size until it is laid out, and refusing here bricks startup.
            LastStatus = $"attach {width}x{height}: {decision}";
            _report($"RESIZE DEFERRED {width}x{height} — no surface yet policy=DEFER {Tids()}");
            return false;
        }

        _ui = ui;
        _panel = panel;
        _uiTid = Environment.CurrentManagedThreadId;
        _scaleX = scaleX <= 0 ? 1f : scaleX;
        _scaleY = scaleY <= 0 ? 1f : scaleY;

        _thread = new Thread(RenderLoop)
        {
            IsBackground = true,
            Name = "jas-render",
        };
        _thread.Start();
        _queue.Add(new AttachCmd { Width = width, Height = height, ScaleX = _scaleX, ScaleY = _scaleY });
        return true;
    }

    /// <summary>
    /// Ask for a new surface size. Decided, then ENQUEUED -- never applied here.
    ///
    /// The second door, and it decides again on purpose. The `SizeChanged`
    /// handler decides so it can name the POLICY SOURCE on the receipt
    /// (`policy=EVENT` vs `policy=PROBE`); this decides because it is the only
    /// path to `ResizeBuffers` and a gate that trusts its caller is not a gate.
    /// `Decide` is pure, so deciding twice cannot disagree with itself.
    /// </summary>
    internal bool Resize(uint width, uint height, string source)
    {
        var decision = SurfacePolicy.Decide(width, height, _hasSurface);
        if (decision != Decision.Accept)
        {
            _report($"RESIZE REFUSED {width}x{height} — surface stays {_width}x{_height} "
                  + $"policy=CANVAS source={source} {Tids()}");
            return false;
        }
        _queue.Add(new ResizeCmd
        {
            Width = width,
            Height = height,
            ArrivedMs = Environment.TickCount64,
            Source = source,
        });
        return true;
    }

    internal void Repaint(string cause) => _queue.Add(new RepaintCmd { Cause = cause });

    internal void Scene(string scene) => _queue.Add(new SceneCmd { Scene = scene });

    internal void Load(byte[] svg, string label) => _queue.Add(new LoadCmd { Svg = svg, Label = label });

    internal void Pointer(uint kind, double x, double y, uint mods) =>
        _queue.Add(new PointerCmd { Kind = kind, X = x, Y = y, Mods = mods });

    internal void Key(uint code, uint mods, string? panel = null, bool repeat = false) =>
        _queue.Add(new KeyCmd { Code = code, Mods = mods, Panel = panel, Repeat = repeat });

    internal void KeyHeld(string key, bool down, uint mods) => _queue.Add(new KeyHeldCmd { Key = key, Down = down, Mods = mods });

    internal void Wheel(double x, double y, double dx, double dy, uint mods) =>
        _queue.Add(new WheelCmd { X = x, Y = y, Dx = dx, Dy = dy, Mods = mods });

    internal void PointerReport(PointerReportCmd report) => _queue.Add(report);

    internal void DialogOpen(string id, string paramsJson) =>
        _queue.Add(new DialogOpenCmd { Id = id, Params = paramsJson });

    internal void SetDpiScale(double scale) => _queue.Add(new DpiCmd { Scale = scale });

    /// <summary>
    /// Dump the retained document as canonical test JSON. A QUEUE COMMAND, and
    /// that is BL2 rather than tidiness: `jas_document_json` is a call for this
    /// engine and must happen on the thread that created it, whichever thread is
    /// convenient for the harness.
    /// </summary>
    internal void Dump(string path) => _queue.Add(new DumpCmd { Path = path });

    /// <summary>Paint once and hash the back buffer BEFORE presenting it (O1).</summary>
    internal void Hash(string label) => _queue.Add(new HashCmd { Label = label });

    /// <summary>
    /// Ask for a fresh menu reading. ⛔ ENQUEUED, NEVER AWAITED: the caller is
    /// the UI thread inside an `Opening` handler, and a blocking wait there is a
    /// UI-thread stall on a render thread that may be mid-paint (§3.2).
    /// </summary>
    internal void RefreshMenu(string cause) => _queue.Add(new MenuRefreshCmd { Cause = cause });

    internal void Save(string path, SaveThen then) => _queue.Add(new SaveCmd { Path = path, Then = then });

    /// <summary>File ▸ Save, or Save As with <paramref name="askPlace"/>.</summary>
    internal void RequestSave(bool askPlace) => _queue.Add(new SaveRequestCmd { AskPlace = askPlace });

    internal void Open(string path) => _queue.Add(new OpenCmd { Path = path });

    internal void Quit() => _queue.Add(new QuitCmd());

    internal void RequestQuit(string via) => _queue.Add(new QuitRequestCmd { Via = via });

    /// <summary>The window may close: the engine named `close_window`, or Save All saved. Raised on the UI thread.</summary>
    internal Action? CloseApproved { get; set; }

    /// <summary>
    /// jas §299: Quit and the window's X run the engine's `quit`. With nothing
    /// edited the reply names `close_window: true` and the window closes; an
    /// edited document's reply names `save_changes_window`, which the dialog
    /// door shows, and the window stays. A refusal keeps it. Every outcome is
    /// a row.
    /// </summary>
    private void ApplyQuitRequest(QuitRequestCmd cmd)
    {
        var head = $"via={cmd.Via}";
        if (_engine == IntPtr.Zero)
        {
            _report($"QUIT ASKED {head} outcome=close -- no engine {Tids()}");
            PostToUi(() => CloseApproved?.Invoke());
            return;
        }
        var json = System.Text.Encoding.UTF8.GetBytes("{\"action\":\"quit\"}");
        var reply = JasCore.TakeString(JasCore.jas_dispatch_action(_engine, json, (nuint)json.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        var close = ActWire.CloseWindow(reply);
        _report($"QUIT ASKED {head} outcome={(close ? "close" : "stay")} reply={(reply.Length == 0 ? "(empty)" : "read")} "
              + $"channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}");
        if (reply.Length == 0) { return; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            OpenNamedDialog(doc.RootElement, $"item=quit action=quit {head}");
        }
        catch (System.Text.Json.JsonException)
        {
            _report($"RUSTFAIL QUIT REPLY UNREADABLE {head} {Tids()}");
            return;
        }
        ApplyCloseWindow(reply, $"item=quit action=quit {head}");
        ApplyClipboardWrite(reply, $"item=quit action=quit {head}");
        ApplyExportPdf(reply, $"item=quit action=quit {head}");
        ApplyLayoutReply(reply, $"item=quit action=quit {head}");
        ApplySaveThen(reply, $"item=quit action=quit {head}");
        ApplyLibraryWrites(reply, $"item=quit action=quit {head}");
        ApplyMenuPopup(reply, $"item=quit action=quit {head}", null);
    }

    /// <summary>
    /// jas §314: a key goes to the engine as a dispatch, `{"key", "mods"}`, and
    /// the ENGINE resolves it (the active tool's claim, then `shortcuts.yaml`).
    /// Its act reply is read as any act's: a dialog it names (Delete's orphan
    /// confirm), a tab removal, a window close. A key nothing handled
    /// (`KeyUnhandled`) is no failure and writes no row; any other refusal does.
    /// </summary>
    private bool ApplyKey(KeyCmd k)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var name = KeyWire.Name(k.Code);
        if (name is null)
        {
            _report($"RUSTFAIL KEY UNNAMED code=0x{k.Code:X} -- no key name to send {Tids()}");
            return false;
        }
        var request = KeyWire.Request(name, (k.Mods & JasCore.ModShift) != 0,
                                      (k.Mods & JasCore.ModAlt) != 0, (k.Mods & JasCore.ModCmd) != 0, k.Panel, k.Repeat)!;
        if (k.ClipboardCarried) { request = ActWire.WithClipboard(request, k.Clipboard); }
        var json = System.Text.Encoding.UTF8.GetBytes(request);
        var reply = JasCore.TakeString(JasCore.jas_dispatch_action(_engine, json, (nuint)json.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        var head = k.Panel is null ? $"key={name} mods={k.Mods}" : $"key={name} mods={k.Mods} panel={k.Panel}";
        if (reply.Length == 0)
        {
            // jas §644/#753: a key the focused panel does not bind goes on to the
            // document's key door, so a panel with focus keeps nothing it does
            // not claim (Delete on a Color panel button still deletes).
            if (k.Panel is not null && KeyWire.UnboundPanelKey(channel))
            {
                _report($"PANEL KEY UNBOUND {head} -> document {Tids()}");
                _queue.Add(new KeyCmd { Code = k.Code, Mods = k.Mods });
                return false;
            }
            var code = k.Code; var mods = k.Mods;
            if (ClipboardAsked(channel, k.ClipboardCarried, head, text => _queue.Add(
                    new KeyCmd { Code = code, Mods = mods, ClipboardCarried = true, Clipboard = text })))
            {
                return true;
            }
            if (!channel.Contains("\"KeyUnhandled\"", StringComparison.Ordinal))
            {
                _report(channel.Length == 0
                    ? $"RUSTFAIL KEY SILENT {head} -- an empty reply and an empty error channel {Tids()}"
                    : $"KEY REFUSED {head} channel={channel} {Tids()}");
            }
            else if (KeyWire.TabTraversal(name, (k.Mods & JasCore.ModShift) != 0, (k.Mods & JasCore.ModAlt) != 0,
                                          (k.Mods & JasCore.ModCmd) != 0, channel) is string tabDir)
            {
                // flask §1146 (spec #1241): no tool took the canvas's Tab, so it
                // goes on as the platform's focus traversal, on the UI thread.
                var previous = tabDir == "previous";
                PostToUi(() => TabLeftCanvas?.Invoke(previous));
            }
            else if (KeyWire.MenuAction(channel) is string menuAction)
            {
                // flask §556 finding H: a command chord the engine leaves to
                // the menu, which `OnKeyDown` kept from the accelerator.
                PostToUi(() => MenuKeyChord?.Invoke(menuAction));
            }
            return false;
        }
        bool docChanged;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            docChanged = doc.RootElement.GetProperty("doc_changed").GetBoolean();
            OpenNamedDialog(doc.RootElement, head);
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL KEY REPLY UNREADABLE {head} {ex.GetType().Name} {Tids()}");
            return false;
        }
        ApplyRemoveTab(reply, head);
        ApplyCloseWindow(reply, head);
        ApplyClipboardWrite(reply, head);
        ApplyExportPdf(reply, head);
        ApplyLayoutReply(reply, head);
        ApplySaveThen(reply, head);
        ApplyLibraryWrites(reply, head);
        ApplyMenuPopup(reply, head, null);
        if (k.Panel is not null)
        {
            // A panel key can move panel state with no document change (the
            // tree's arrows, a rename): re-read the panes as a click does.
            ApplyMenuRefresh("panel");
            ApplyPanelRefresh("key");
            ApplyPanesRefresh("key");
        }
        _report($"KEY RAN {head} doc-changed={(docChanged ? "true" : "false")} "
              + $"dialog={DialogWire.Named(reply) ?? "none"} channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}");
        return false;
    }

    /// <summary>
    /// jas §300: a reply that names `close_window: true` closes the window, as
    /// `remove_tab` closes a tab: `quit` with nothing edited, or Save Changes'
    /// Don't Save. Read beside <see cref="ApplyRemoveTab"/> on every act reply.
    /// </summary>
    private void ApplyCloseWindow(string reply, string head)
    {
        if (!ActWire.CloseWindow(reply)) { return; }
        _report($"WINDOW CLOSE named {head} {Tids()}");
        PostToUi(() => CloseApproved?.Invoke());
    }

    /// <summary>
    /// Finding 1 (#771): a reply's `timers`, handed to the UI thread to run. The
    /// shell runs only the clock; the engine kept the effects. A malformed act
    /// is `RUSTFAIL TIMER REFUSED` with its own text, one row each: the engine
    /// is the reply's only author, so it broke its contract (#778's review).
    /// </summary>
    private void ApplyTimers(string reply, PanelClickCmd click, string head)
    {
        var (acts, refused) = TimerWire.Parse(reply);
        foreach (var act in refused)
        {
            _report($"RUSTFAIL TIMER REFUSED {head} act={act} {Tids()}");
        }
        if (acts.Count == 0) { return; }
        var named = string.Join(",", acts.Select(a => a.Cancel ? $"cancel:{a.Id}" : $"start:{a.Id}@{a.DelayMs}"));
        _report($"TIMERS {head} acts={named} {Tids()}");
        var (panel, widget, path) = (click.PanelId, click.Widget, click.Path);
        PostToUi(() => TimersRequested?.Invoke(panel, widget, path, acts));
    }

    /// <summary>A tick's answer, to the UI thread: whether the engine ran the
    /// timer's effects (non-empty) or answered StaleTimer (empty).</summary>
    private void AnswerTick(PanelClickCmd click, bool opened)
    {
        var (panel, widget) = (click.PanelId, click.Widget);
        PostToUi(() => TimerAnswered?.Invoke(panel, widget, opened));
    }

    /// <summary>
    /// jas §364: a reply that names `clipboard_write: <text>` (Copy, Cut, Cut's
    /// orphan confirm OK) puts that text on the system clipboard as plain
    /// text, unchanged. The clipboard is the UI thread's, so the write is
    /// posted there and its outcome written as a row. Read beside
    /// <see cref="ApplyCloseWindow"/> on every act reply.
    /// </summary>
    private void ApplyClipboardWrite(string reply, string head)
    {
        var text = ActWire.ClipboardWrite(reply);
        if (text is null) { return; }
        PostToUi(() =>
        {
            try
            {
                ClipboardShell.Write(text);
                _report($"CLIPBOARD WRITTEN {head} chars={text.Length} {Tids()}");
            }
            catch (Exception ex)
            {
                _report($"RUSTFAIL CLIPBOARD WRITE {head} {ex.GetType().Name}: {ex.Message} {Tids()}");
            }
        });
    }

    /// <summary>
    /// jas §637 (#733): a reply that names `export_pdf: <file name>` (Print >
    /// Print) asks for the document's PDF to be saved under that suggested
    /// name. The bytes are the engine's (`jas_document_pdf`, on this thread);
    /// where they go is the UI's (<see cref="ExportPdfReady"/>). A span that is
    /// not a PDF is reported and never handed on. Read beside
    /// <see cref="ApplyClipboardWrite"/> on every act reply.
    /// </summary>
    private void ApplyExportPdf(string reply, string head)
    {
        var name = ActWire.ExportPdf(reply);
        if (name is null) { return; }
        var bytes = JasCore.TakeBytes(JasCore.jas_document_pdf(_engine));
        if (!ActWire.IsPdf(bytes))
        {
            _report($"RUSTFAIL PDF EXPORT NOT A PDF {head} name={PanelWire.RowValue(name)} bytes={bytes.Length} {Tids()}");
            return;
        }
        _report($"PDF EXPORT named {head} name={PanelWire.RowValue(name)} bytes={bytes.Length} {Tids()}");
        PostToUi(() => ExportPdfReady?.Invoke(name, bytes));
    }

    /// <summary>
    /// jas §916: the library files an act reply names in `writes` (the engine
    /// owns no file system), each written under <see cref="LibraryRoot"/> at
    /// <see cref="LibraryWrite.RelativePath"/>. Every write is a row: `LIBRARY
    /// WRITE wrote` with its path and bytes, or `RUSTFAIL LIBRARY WRITE
    /// REFUSED` naming why (a kind or slug the path refuses, no manifest, an
    /// I/O error); a refused write is never written somewhere else.
    /// </summary>
    private void ApplyLibraryWrites(string reply, string head)
    {
        foreach (var w in ActWire.Writes(reply))
        {
            var what = $"kind={PanelWire.RowValue(w.Kind)} slug={PanelWire.RowValue(w.Slug)}";
            if (LibraryWrite.RelativePath(w.Kind, w.Slug) is not { } rel)
            {
                _report($"RUSTFAIL LIBRARY WRITE REFUSED {head} {what} -- the kind or slug names no library path {Tids()}");
                continue;
            }
            if (w.Manifest is null)
            {
                _report($"RUSTFAIL LIBRARY WRITE REFUSED {head} {what} -- the write carries no manifest {Tids()}");
                continue;
            }
            var path = System.IO.Path.Combine(LibraryRoot, rel.Replace('/', System.IO.Path.DirectorySeparatorChar));
            try
            {
                var bytes = new System.Text.UTF8Encoding(false).GetBytes(w.Manifest);
                System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
                var tmp = path + ".tmp";
                System.IO.File.WriteAllBytes(tmp, bytes);
                System.IO.File.Move(tmp, path, overwrite: true);
                _report($"LIBRARY WRITE wrote {head} {what} path={PanelWire.RowValue(path)} bytes={bytes.Length} {Tids()}");
            }
            catch (Exception ex) when (ex is System.IO.IOException or UnauthorizedAccessException)
            {
                _report($"RUSTFAIL LIBRARY WRITE REFUSED {head} {what} path={PanelWire.RowValue(path)} -- {ex.GetType().Name} {Tids()}");
            }
        }
    }

    /// <summary>jas §916: the app's data root, `%LOCALAPPDATA%\Jas` (the Mac's is
    /// `Application Support/Jas`); library writes go under it and the launch reads
    /// it back (row 149). `SB_LIBRARY_ROOT` moves it (jas §932: a proving run's
    /// fresh, empty root), see `UserLibrariesWire.RootFor`.</summary>
    internal static string LibraryRoot => UserLibrariesWire.RootFor(
        Environment.GetEnvironmentVariable("SB_LIBRARY_ROOT"),
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData));

    /// <summary>
    /// jas §915: an act reply that names a `menu` asks the shell to pop up that
    /// panel-menu item's rows at the act's control. The rows are read from
    /// `jas_panel_menu` of the act's panel and found by the plan row's `id`; the
    /// window draws them at <paramref name="at"/>. Named, never silent: `PANEL
    /// MENU POPUP` with the row count, or `RUSTFAIL PANEL MENU POPUP REFUSED`
    /// when no control anchors it or no plan row carries that id.
    /// </summary>
    private void ApplyMenuPopup(string reply, string head, DialogOpener? at)
    {
        if (ActWire.Menu(reply) is not { } menu) { return; }
        var what = $"menu={PanelWire.RowValue(menu)}";
        if (at is null)
        {
            _report($"RUSTFAIL PANEL MENU POPUP REFUSED {head} {what} -- this act has no panel control to pop it up at {Tids()}");
            return;
        }
        var pid = System.Text.Encoding.UTF8.GetBytes(at.Panel);
        var rowsJson = JasCore.TakeString(JasCore.jas_panel_menu(_engine, pid, (nuint)pid.Length));
        if (PanelMenuWire.ById(PanelMenuWire.Parse(rowsJson), menu) is not { Rows: { } rows } item)
        {
            _report($"RUSTFAIL PANEL MENU POPUP REFUSED {head} {what} panel={at.Panel} -- no plan row of the panel's menu carries that id with rows {Tids()}");
            return;
        }
        var on = rows.Where(r => r.Checked == true).Select(r => r.Index.ToString(System.Globalization.CultureInfo.InvariantCulture));
        _report($"PANEL MENU POPUP {head} {what} panel={at.Panel} index={item.Index} rows={rows.Count} checked=[{string.Join(",", on)}] {Tids()}");
        PostToUi(() => PanelMenuPopup?.Invoke(at, item));
    }

    /// <summary>jas §915: raised on the UI thread with the act's control and the
    /// plan row whose rows to pop up there.</summary>
    internal Action<DialogOpener, PanelMenuRow>? PanelMenuPopup { get; set; }

    /// <summary>Pick from Screen was chosen. Raised on the UI thread.</summary>
    internal Action? ScreenColorWanted { get; set; }

    /// <summary>The colour picked on the screen, chosen as one of the Color panel is.</summary>
    internal void ChooseColor(string hex) =>
        MenuAction(new MenuActionCmd { Action = "set_active_color", Whole = ScreenPickWire.Chosen(hex) });

    /// <summary>jas §637: a PDF the engine named is ready to save (its suggested name, its bytes). Raised on the UI thread.</summary>
    internal Action<string, byte[]>? ExportPdfReady { get; set; }

    /// <summary>
    /// jas §642 (#738): an act reply that names a `layout` (Window > Toolbar /
    /// Panels, the canvas maximize) is published as `jas_layout_apply`'s answer
    /// is: the dock redrawn from it when a dock is loaded, and its panes applied
    /// either way. Read beside <see cref="ApplyExportPdf"/> on every act reply.
    /// </summary>
    private void ApplyLayoutReply(string reply, string head)
    {
        if (ActWire.Layout(reply) is not { } layout) { return; }
        if (_dockName.Length > 0) { PublishLayout(layout, "act"); }
        else { PublishPanes(layout, "act"); }
    }

    /// <summary>
    /// jas §642: the pane state a layout carries, handed to the UI to apply to
    /// its columns (<see cref="PanesChanged"/>). A layout with no `panes` (an
    /// older engine) changes nothing.
    /// </summary>
    private void PublishPanes(string layout, string cause)
    {
        if (LayoutWire.Panes(layout) is not { } panes) { return; }
        PostToUi(() => PanesChanged?.Invoke(panes, cause));
    }

    /// <summary>jas §642: the engine's pane state changed (or was loaded). Raised on the UI thread.</summary>
    internal Action<PaneState, string>? PanesChanged { get; set; }

    /// <summary>
    /// jas §364: a paste refused with `NeedsClipboard` has run nothing. Read the
    /// clipboard's text on the UI thread (null when it holds none or the read
    /// throws) and hand it to <paramref name="resend"/>, which queues THE SAME
    /// command again carrying it. The pump never waits on the UI thread for it.
    /// </summary>
    private void ReadClipboardThenResend(string head, Action<string?> resend)
    {
        _report($"CLIPBOARD READ asked {head} {Tids()}");
        PostToUi(() => ClipboardShell.Read((text, outcome) =>
        {
            _report($"CLIPBOARD READ {head} {outcome} {Tids()}");
            resend(text);
        }));
    }

    /// <summary>
    /// What a refused dispatch asks of the clipboard. True when it was refused
    /// for it and the read-and-resend is under way; a second refusal after the
    /// request carried it is written as a failure, never retried.
    /// </summary>
    private bool ClipboardAsked(string channel, bool carried, string head, Action<string?> resend)
    {
        switch (ActWire.ClipboardStep(ActWire.NeedsClipboard(channel), carried))
        {
            case "read":
                ReadClipboardThenResend(head, resend);
                return true;
            case "refused-again":
                _report($"RUSTFAIL CLIPBOARD REFUSED AGAIN {head} channel={channel} -- the request carried it {Tids()}");
                return true;
            default:
                return false;
        }
    }

    /// <summary>The document in front has no file yet, or Save As: choose a place,
    /// with its name as the suggestion. Raised on the UI thread.</summary>
    internal Action<string, SaveThen>? SavePlaceWanted { get; set; }

    /// <summary>`SB_SAVE_PATH`: the file of every Save of a driven run, whatever
    /// file the document has, so that a run never writes into what it opened.</summary>
    private static readonly string? DrivenSavePath =
        Environment.GetEnvironmentVariable("SB_SAVE_PATH") is { } p && !string.IsNullOrWhiteSpace(p) ? p : null;

    /// <summary>
    /// Save the document in front: into its own file, which the ENGINE holds
    /// beside the document, so a save never lands in the file of another tab.
    /// </summary>
    private void SaveFront(bool askPlace, SaveThen then)
    {
        if (_engine == IntPtr.Zero) { return; }
        if (!_documentOpen) { _report($"SAVE REFUSED no document is open then={then} {Tids()}"); return; }
        if (DrivenSavePath is { } driven && !askPlace) { ApplySave(driven, then); return; }
        var path = askPlace ? "" : JasCore.TakeString(JasCore.jas_document_path(_engine));
        if (path.Length > 0) { ApplySave(path, then); return; }
        var name = JasCore.TakeString(JasCore.jas_document_name(_engine));
        _report($"SAVE PLACE WANTED name={name} then={then} {Tids()}");
        PostToUi(() => SavePlaceWanted?.Invoke(name, then));
    }

    /// <summary>
    /// The two replies that wait for a save, which the engine cannot do: Save
    /// Changes' Save All (jas §305) and Save at a tab's closing. Read beside
    /// <see cref="ApplyCloseWindow"/> on every act reply. A save that is
    /// cancelled or fails ends it there: the window and the tab stay.
    /// </summary>
    private void ApplySaveThen(string reply, string head)
    {
        if (ActWire.SaveAllThenClose(reply)) { SaveAllNext(head); }
        else if (ActWire.SaveThenCloseTab(reply))
        {
            _report($"SAVE THEN CLOSE TAB named {head} {Tids()}");
            SaveFront(askPlace: false, SaveThen.CloseTab);
        }
    }

    /// <summary>Save All, one document at a time, each shown while it is saved;
    /// the window closes after the last.</summary>
    private void SaveAllNext(string head)
    {
        var step = ActWire.SaveAllStep(JasCore.jas_document_show_modified(_engine));
        _report($"SAVE ALL {head} step={step} {Tids()}");
        _frontMoved = true;
        if (step == "close") { PostToUi(() => CloseApproved?.Invoke()); }
        else if (step == "save") { SaveFront(askPlace: false, SaveThen.NextThenCloseWindow); }
    }

    /// <summary>The save wrote its file: what waited for it.</summary>
    private void AfterSave(SaveThen then)
    {
        if (then == SaveThen.NextThenCloseWindow) { SaveAllNext("after a save"); }
        if (then != SaveThen.CloseTab) { return; }
        var json = System.Text.Encoding.UTF8.GetBytes("{\"action\":\"close_saved_tab\"}");
        var reply = JasCore.TakeString(JasCore.jas_dispatch_action(_engine, json, (nuint)json.Length));
        if (ActWire.RemoveTab(reply) is null)
        {
            _report($"RUSTFAIL CLOSE SAVED TAB channel={JasCore.TakeString(JasCore.jas_last_error_json(_engine))} {Tids()}");
        }
        ApplyRemoveTab(reply, "action=close_saved_tab");
    }

    /// <summary>
    /// THREAD IDENTITY, ON EVERY ROW (FREEZE §1.3 / A3).
    ///
    /// ⛔ `Responding=True` IS NOT RESIDENCY. Any non-UI thread satisfies it --
    /// including §5 stop 1's own fallback, where the render thread paints and the
    /// UI thread presents. So residency is proven by IDS, each captured AT ITS
    /// OWN SITE, and O3 asserts `paint-tid == present-tid == render-tid != ui-tid`
    /// on every row. `render-has-dispatcher=false` is the same claim from the
    /// other side: a thread WinUI knows nothing about has no dispatcher queue.
    ///
    /// ⛔ A ROW WRITTEN BEFORE THE RENDER THREAD EXISTS PRINTS `n/a`, NOT A
    /// NUMBER, AND THAT IS A MEASURED DEFECT REPAIR. `STARTUP` is written at
    /// first layout ON THE UI THREAD, before <see cref="RenderLoop"/> has run:
    /// its whole tid tail was therefore zeros, and
    /// `_renderHasDispatcher` -- initialised `true` so that an UNSET value can
    /// never read as the reassuring one -- described the UI thread. Measured on
    /// kenai 2026-09-04: that one row made O3.2 red in 8 of 8 runs, and the red
    /// was true of the field and false of the claim. A row must not carry a
    /// field it cannot mean, so `_renderTid == 0` (the render thread has not
    /// reached its own first line) prints `n/a` for all four render-side fields
    /// and keeps `ui-tid`, which the writing thread does know.
    ///
    /// ⚠️ `paint-tid=0` ON A ROW WHOSE `render-tid` IS A NUMBER STILL MEANS
    /// ZERO, not n/a: a `DUMP` row painted nothing and says so. The two are
    /// different readings and the harness reads them differently -- O3.1 counts
    /// painting rows, O3.1/O3.2 count rows the render thread wrote.
    /// </summary>
    /// The dialog door (design 2026-10-14): an act's reply names the dialog the
    /// engine opened in its store (`"dialog": <id> | null`, #414). S2: the
    /// shell reads that dialog's plan and publishes it for the overlay host.
    /// Before S2 this dismissed it unshown (`DIALOG UNSHOWN`). A panel act
    /// names its control as the `opener`, which places a flyout (#783).
    private void OpenNamedDialog(System.Text.Json.JsonElement reply, string head, DialogOpener? opener = null)
    {
        if (!reply.TryGetProperty("dialog", out var dialog)
            || dialog.ValueKind != System.Text.Json.JsonValueKind.String)
        {
            return;
        }
        // `dialog` is state: the one already shown is not shown again (a
        // `mouse_up` after the tool flyout opened names it a second time).
        var named = dialog.GetString();
        if (!DialogWire.Reopens(named, Dialog?.Reading?.Open == true, Dialog?.Reading?.Id))
        {
            _report($"DIALOG UNCHANGED {head} dialog={named} {Tids()}");
            return;
        }
        _report($"DIALOG OPENED {head} dialog={named} {Tids()}");
        _dialogOpener = opener is null || named is null ? null : (named, opener);
        ApplyDialogRefresh("open");
    }

    /// <summary>
    /// The engine opener (piece 2, `SB_DIALOG_OPEN`): open a dialog BY ID in the
    /// engine (`jas_dialog_open`), with no menubar item, and show it through the
    /// same refresh a menu-opened dialog takes. The ENGINE returns `Ok` only when
    /// its open dialog is then that id (`jas_dialog_open`, piece 2); this reads
    /// the status alone. Any other status is refused by name with the engine's
    /// own reason (`jas_last_error_json`), never shown as an empty pane.
    /// </summary>
    private void ApplyDialogOpen(DialogOpenCmd d)
    {
        if (_engine == IntPtr.Zero)
        {
            _report($"RUSTFAIL DIALOG OPEN REFUSED dialog={d.Id} -- no engine {Tids()}");
            return;
        }
        var id = System.Text.Encoding.UTF8.GetBytes(d.Id);
        var ps = System.Text.Encoding.UTF8.GetBytes(d.Params);
        var rc = JasCore.jas_dialog_open(_engine, id, (nuint)id.Length, ps, (nuint)ps.Length);
        if (rc != 0)
        {
            var why = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL DIALOG OPEN REFUSED dialog={d.Id} status={rc} params={d.Params} error={why} {Tids()}");
            return;
        }
        _report($"DIALOG OPENED engine dialog={d.Id} params={d.Params} {Tids()}");
        _dialogOpener = null;
        ApplyDialogRefresh("open");
    }

    /// <summary>
    /// #422: a reply that names a tab to remove (`"remove_tab": <index>`): the
    /// engine closes that document (`jas_document_close`) and the one beside it
    /// comes to the front; after the last one the surface is covered
    /// (<see cref="DocumentOpenChanged"/>). An index that names no tab is a row.
    /// </summary>
    private void ApplyRemoveTab(string reply, string head)
    {
        if (ActWire.RemoveTab(reply) is not { } index) { return; }
        var close = ActWire.CloseReading(JasCore.jas_document_close(_engine, (nuint)index));
        _report($"{(close == "closed" ? "" : "RUSTFAIL ")}TAB REMOVED {head} index={index} close={close} {Tids()}");
        _frontMoved = true;
    }

    /// <summary>A sentence for the person: what Windows refused to do with a file. Raised on the UI thread.</summary>
    internal Action<string>? Told { get; set; }

    /// <summary>Another document may be in front than the one last drawn. Render thread only.</summary>
    private bool _frontMoved;

    /// <summary>Whether the engine holds an open document. Render thread only.</summary>
    private bool _documentOpen = true;

    /// <summary>The document was closed (false) or opened again (true). Raised on the UI thread.</summary>
    internal Action<bool>? DocumentOpenChanged { get; set; }

    private void SetDocumentOpen(bool open)
    {
        if (_documentOpen == open) { return; }
        _documentOpen = open;
        PostToUi(() => DocumentOpenChanged?.Invoke(open));
    }

    // =======================================================================
    // S2 — THE DIALOG HOST'S RENDER HALF
    //
    // The ENGINE owns the dialog (its store holds the stack, #416); the shell
    // holds a drawing of the top one and nothing else. Every act on it is a
    // `jas_dialog_event` or a `jas_dialog_dismiss`, and after each the plan is
    // read again: a click can close the dialog, return to a parent, or open a
    // child, and the reply plus the next plan say which.
    // =======================================================================

    /// <summary>
    /// The width a dialog with NO declared width is planned at. jas §271: the
    /// reply carries the declared width (15 of 33 declare one, 300 to 720) or
    /// null, and the engine invents no default, so this is the shell's. A
    /// dialog that declares one is planned at this first, then re-planned at
    /// its own; every DIALOG PLAN row says `avail-w=` and `width=`.
    /// </summary>
    internal const long DialogAvailW = 420;

    private long _dialogSeq;

    /// <summary>#783: the dialog a panel act opened, and that act's control.
    /// Render thread only; dropped when that dialog is no longer the one shown.</summary>
    private (string Id, DialogOpener Opener)? _dialogOpener;

    /// <summary>The newest dialog reading, published by the render thread for the UI thread.</summary>
    internal volatile DialogSnapshot? Dialog;

    /// <summary>A <see cref="Dialog"/> was published. Raised on the UI thread.</summary>
    internal Action? DialogChanged { get; set; }

    internal void DialogEvent(PanelClickCmd act) => _queue.Add(new DialogEventCmd { Act = act });

    /// <summary>An Enter, for the dialog's default button (`dispatch_dialog_key`).</summary>
    internal void DialogEnter(string request) =>
        _queue.Add(new DialogEventCmd { Act = new PanelClickCmd { Via = "key", Event = "enter" }, Key = request });

    internal void DialogDismiss(string via, bool all = false) => _queue.Add(new DialogDismissCmd { Via = via, All = all });

    /// <summary>Read the open dialog's plan and publish it, open or closed.</summary>
    private void ApplyDialogRefresh(string cause)
    {
        if (_engine == IntPtr.Zero) { return; }
        var raw = JasCore.TakeString(JasCore.jas_dialog_plan(_engine, DialogAvailW, 0));
        var reading = DialogWire.Read(raw);
        var availW = DialogWire.PlanWidth(reading?.Width, DialogAvailW);
        if (reading is { Open: true } && availW != DialogAvailW)
        {
            raw = JasCore.TakeString(JasCore.jas_dialog_plan(_engine, availW, 0));
            reading = DialogWire.Read(raw);
        }
        _dialogSeq++;
        // The opener belongs to the dialog it opened: a close, or another
        // dialog on top, ends it (a nested modal is never placed by it).
        if (reading is not null && (!reading.Open || _dialogOpener?.Id != reading.Id)) { _dialogOpener = null; }
        Dialog = new DialogSnapshot(reading, availW, _dialogSeq, cause, _dialogOpener?.Opener);
        PostToUi(() => DialogChanged?.Invoke());
        if (reading is null)
        {
            _report($"RUSTFAIL DIALOG PLAN UNREADABLE cause={cause} bytes={raw.Length} seq={_dialogSeq} {Tids()}");
            return;
        }
        _report(reading.Open
            ? $"DIALOG PLAN open=true dialog={reading.Id} depth={reading.Depth} modal={(reading.Modal ? "true" : "false")} "
              + $"avail-w={availW} width={reading.Width?.ToString() ?? "none"} {PlanReading(reading.PlanJson!)} "
              + $"cause={cause} seq={_dialogSeq} {Tids()}"
            : $"DIALOG PLAN open=false cause={cause} seq={_dialogSeq} {Tids()}");
    }

    /// <summary>
    /// A click, commit or press on the open dialog's widget. A refusal runs
    /// nothing and is reported by class; an act re-reads the dialog, the panes
    /// and the menu, since a dialog's OK can write the document and app state.
    /// </summary>
    private bool ApplyDialogEvent(DialogEventCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var act = cmd.Act;
        var head = $"via={act.Via} widget={(act.Widget.Length == 0 ? "-" : act.Widget)} "
                 + $"path={act.Path ?? "-"} event={act.Event}";
        var ev = cmd.Key is { } key ? System.Text.Encoding.UTF8.GetBytes(key) : PanelEventJson(act);
        // The engine answers a key that presses a button as it answers the press.
        var reply = JasCore.TakeString(cmd.Key is null
            ? JasCore.jas_dialog_event(_engine, ev, (nuint)ev.Length)
            : JasCore.jas_dispatch_action(_engine, ev, (nuint)ev.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        if (reply.Length == 0)
        {
            _report(channel.Length == 0
                ? $"RUSTFAIL DIALOG EVENT SILENT {head} -- an empty reply and an empty error channel {Tids()}"
                : $"DIALOG EVENT REFUSED {head} channel={channel} {Tids()}");
            // `Unchanged` is a refusal with nothing run, and `NoDialog` means the
            // drawing is stale: either way the plan is read again.
            ApplyDialogRefresh("refused");
            return false;
        }
        bool docChanged;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            docChanged = doc.RootElement.GetProperty("doc_changed").GetBoolean();
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL DIALOG EVENT REPLY UNREADABLE {head} {ex.GetType().Name} {Tids()}");
            ApplyDialogRefresh("unreadable");
            return false;
        }
        var after = DialogWire.Named(reply);
        ApplyRemoveTab(reply, head);
        ApplyCloseWindow(reply, head);
        ApplyClipboardWrite(reply, head);
        ApplyExportPdf(reply, head);
        ApplyLayoutReply(reply, head);
        ApplySaveThen(reply, head);
        ApplyLibraryWrites(reply, head);
        ApplyMenuPopup(reply, head, null);
        _report($"DIALOG EVENT {head} doc-changed={(docChanged ? "true" : "false")} "
              + $"dialog-after={after ?? "none"} channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}");
        ApplyDialogRefresh("event");
        DirtyFromModel();
        ApplyMenuRefresh("dialog");
        ApplyPanelRefresh("dialog");
        ApplyPanesRefresh("dialog");
        return docChanged;
    }

    /// <summary>The engine closes the top dialog, restoring its preview, and then those under it if the command says so.</summary>
    private bool ApplyDialogDismiss(DialogDismissCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var closed = JasCore.jas_dialog_dismiss(_engine);
        while (cmd.All && closed == 1 && JasCore.jas_dialog_dismiss(_engine) == 1) { }
        _report($"DIALOG DISMISS via={cmd.Via} closed={closed} {Tids()}");
        ApplyDialogRefresh("dismiss");
        if (closed != 1) { return false; }
        // A dismissed preview restores the document (`close_dialog`'s snapshot).
        DirtyFromModel();
        ApplyMenuRefresh("dialog");
        ApplyPanelRefresh("dialog");
        ApplyPanesRefresh("dialog");
        return true;
    }

    internal string Tids()
    {
        if (_renderTid == 0)
        {
            return $"ui-tid={_uiTid} render-tid=n/a paint-tid=n/a present-tid=n/a "
                 + "render-has-dispatcher=n/a";
        }
        return $"ui-tid={_uiTid} render-tid={_renderTid} paint-tid={_paintTid} present-tid={_presentTid} "
             + $"render-has-dispatcher={(_renderHasDispatcher ? "true" : "false")}";
    }

    public void Dispose()
    {
        try { _queue.CompleteAdding(); } catch (ObjectDisposedException) { }
    }

    // =======================================================================
    // THE RENDER THREAD. Nothing below this line runs on the XAML thread.
    // =======================================================================

    /// <summary>
    /// ⭐ THE DRAIN, AND ITS SHAPE IS A CORRECTNESS CLAUSE (FREEZE §1.3 / A5).
    ///
    /// ONE blocking <c>Take()</c>, then <c>TryTake()</c> TO EXHAUSTION. The
    /// obvious spelling -- `foreach (var c in _queue.GetConsumingEnumerable())` --
    /// takes ONE item per pass, which is a repaint per pointer event: F-5's shape
    /// at a new scale, and no text gate can see it. With this shape a drag's
    /// whole backlog is applied in ONE pass and costs ONE frame, so latency is
    /// bounded by a drain period.
    ///
    /// THE BATCH IS APPLIED IN ENQUEUE ORDER, and only CONSECUTIVE resizes latch.
    /// Sorting resizes to the front would let a Move be applied after its
    /// Release -- a gesture reordered into nonsense -- so the order is the
    /// contract and the coalescing is what fits inside it.
    /// </summary>
    private void RenderLoop()
    {
        _renderTid = Environment.CurrentManagedThreadId;

        // The claim `render-has-dispatcher=false`, MEASURED at the site rather
        // than asserted in a comment. A render thread that somehow had a
        // dispatcher would be a thread WinUI is pumping, and every residency
        // reading below would be about a different thread than the one named.
        _renderHasDispatcher = DispatcherQueue.GetForCurrentThread() is not null;

        try
        {
            while (true)
            {
                Cmd? first = null;
                bool got;

                // ⛔ THE HEAD OF THE LOOP IS BOUNDED ONLY WHEN A LATCH IS ARMED,
                // and never otherwise. A poll would burn a core and, worse,
                // would make "the pump is alive" unfalsifiable: an idle render
                // thread MUST block, so that a run in which nothing arrives is
                // visibly a run in which nothing arrived. The two armed waits --
                // the post-stall backlog and a scene waiting for a real hand --
                // are the only cases where the ABSENCE of a command is itself
                // the measurement, and each writes its own row when it fires.
                var timeout = PendingTimeoutMs();
                try
                {
                    if (timeout < 0)
                    {
                        first = _queue.Take();
                        got = true;
                    }
                    else
                    {
                        got = _queue.TryTake(out first, timeout);
                    }
                }
                catch (Exception)
                {
                    // CompleteAdding + empty, or disposed. Either way there is
                    // nothing left to drain and the loop is done.
                    break;
                }

                if (!got)
                {
                    if (_stallArmed || _handDeadlineMs >= 0) { FlushArmedTimeouts(); }
                    else if (StepMoves() && _swapChain is not null) { RepaintOnce(MovesCause, 0); }
                    continue;
                }

                // `got` is true only when Take or TryTake handed back a command,
                // so `first` is set here; the compiler cannot see that through `got`.
                var batch = new List<Cmd> { first! };
                while (_queue.TryTake(out var more))
                {
                    batch.Add(more);
                }

                // ONE PROBE PER ACT (flask STATUS-flask 1124): under SB_PROBE a
                // batch may end early at an act that armed the probe, so its
                // remainder is applied as the next batch, in order, until every
                // command ran. Without SB_PROBE this is one pass.
                var start = 0;
                var quit = false;
                while (start < batch.Count)
                {
                    if (!ApplyBatch(batch, start, out start)) { quit = true; break; }
                }
                if (quit)
                {
                    break;
                }
            }
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL render thread died: {ex.GetType().Name}: {ex.Message} {Tids()}");
        }
        finally
        {
            // ONE free, at the end of the thread that made it (BL2). A process
            // exiting would release the memory anyway; the point is that the
            // COUNT is right, because O1 reads `engines-freed` from the core.
            _keepClock?.Dispose();
            if (_engine != IntPtr.Zero)
            {
                if (_kept) { JasCore.jas_keep_documents(_engine); }
                JasCore.jas_engine_free(_engine);
                _engine = IntPtr.Zero;
            }
            // Our own reference on the swapchain, released on the thread that
            // took it. `SetSwapChain` addrefs whatever it keeps, so the panel's
            // reference is not this one and the panel does not go dark first.
            if (_swapChainUnknown != IntPtr.Zero)
            {
                Marshal.Release(_swapChainUnknown);
                _swapChainUnknown = IntPtr.Zero;
            }
        }
    }

    /// <summary>
    /// Apply one drained batch from <paramref name="start"/>. Returns false when
    /// a Quit was seen. <paramref name="next"/> is where the caller resumes:
    /// the batch's end, or, under SB_PROBE, the command after one that armed
    /// the probe (<see cref="ProbeWire.EndsBatch"/>).
    /// </summary>
    private bool ApplyBatch(List<Cmd> batch, int start, out int next)
    {
        next = batch.Count;
        var dirty = false;
        var cause = "repaint";
        var resizes = 0;
        var applied = false;
        // (A) W1b: did this drain hold a crossing that CAN edit the document?
        var editing = false;

        for (var i = start; i < batch.Count; i++)
        {
            if (McpWire.ObserveAfter(batch[i].GetType().Name)) { editing = true; }
            switch (batch[i])
            {
                case QuitCmd _:
                    return false;

                case QuitRequestCmd q:
                    ApplyQuitRequest(q);
                    break;

                case KeepCmd _:
                    if (_engine != IntPtr.Zero) { JasCore.jas_keep_documents(_engine); }
                    break;

                case AttachCmd a:
                    ApplyAttach(a);
                    break;

                case ResizeCmd r:
                    _eventsTotal++;
                    _distinctSizes.Add($"{r.Width}x{r.Height}");
                    // The LATEST requested size in this drain, for O3's
                    // `resize-during-stall` field. It is what was ASKED FOR;
                    // `painted-after-stall` is what the surface became, and the
                    // two are different questions (a window size is not a
                    // surface size -- the whole reason `original` is a sentinel).
                    _lastResizeRequested = $"{r.Width}x{r.Height}";
                    if (_firstArrivalMs < 0) { _firstArrivalMs = r.ArrivedMs; }
                    // BOUNDED, and the bound is named on the row. `arrivals` is
                    // an inter-arrival SERIES for O2 to read a drag's cadence
                    // from; an unbounded one would make one log line grow past
                    // what a receipt can carry on a long drag. The count is
                    // `events_total`, which is never truncated -- so a reader can
                    // always tell a truncated series from a short one.
                    if (_arrivals.Count < ArrivalWindow) { _arrivals.Add(r.ArrivedMs - _firstArrivalMs); }
                    resizes++;
                    // ⭐ THE LATCH, AND IT IS DELIBERATELY LOCAL. Only a run of
                    // CONSECUTIVE resizes collapses: if the next command is
                    // another Resize, this one is superseded and never reaches
                    // the swapchain. A Resize with a Pointer behind it is
                    // applied, because the pointer's coordinates are in the
                    // surface this resize creates.
                    if (i + 1 < batch.Count && batch[i + 1] is ResizeCmd)
                    {
                        break;
                    }
                    if (ApplyResize(r))
                    {
                        dirty = true;
                        cause = "resize";
                        applied = true;
                    }
                    break;

                case RepaintCmd rp:
                    // MANY COLLAPSE TO ONE. A repaint is idempotent, so a
                    // backlog of them describes one frame.
                    dirty = true;
                    if (cause == "repaint") { cause = rp.Cause; }
                    break;

                case PointerCmd p:
                    // IN ORDER, NEVER COALESCED. A tool's `on_move` is a state
                    // machine; dropping intermediate moves changes what the
                    // gesture MEANS, which is not the shell's to decide (BL1).
                    ApplyPointer(p);
                    dirty = true;
                    cause = "pointer";
                    // A release is where a gesture lands on the document (a
                    // selection, a move), so an open panel's plan is re-read.
                    if (p.Kind == JasCore.PointerRelease)
                    {
                        _panelStale = true;
                        // jas §368: enablement follows the state a gesture
                        // changes (a selection makes Copy available), so the
                        // menu is re-read after every act, not only a menu one.
                        ApplyMenuRefresh("pointer");
                        if (ProbePath is not null) { _probePending = true; }
                    }
                    break;

                case KeyCmd k:
                    // IN ORDER with the pointer events around it: Escape between a
                    // press and its release is what cancels a marquee.
                    // A paste refused for the clipboard ran nothing; it is
                    // probed when its resend lands, not now.
                    var keyDeferred = ApplyKey(k);
                    DirtyFromModel();
                    dirty = true;
                    cause = "key";
                    // A shortcut may have switched the tool, so an open panel is re-read.
                    _panelStale = true;
                    // jas §368: and the menu, whose enablement a key changes as
                    // surely as a menu item does. A deferred paste refreshes on
                    // its resend.
                    if (!keyDeferred) { ApplyMenuRefresh("key"); }
                    // SB_PROBE: a key lands on the document as a release does
                    // (shortcut.delete, shortcut.undo), so it is read the same way.
                    if (ProbePath is not null && !keyDeferred) { _probePending = true; }
                    break;

                case KeyHeldCmd kh:
                    if (_engine == IntPtr.Zero) { break; }
                    var heldKey = System.Text.Encoding.UTF8.GetBytes(kh.Key);
                    var heldRc = JasCore.jas_key_held(_engine, heldKey, (nuint)heldKey.Length, kh.Down ? (byte)1 : (byte)0, kh.Mods);
                    _report($"{(heldRc == JasCore.StatusOk ? "" : "RUSTFAIL ")}KEY HELD key={(kh.Key.Length == 0 ? "(lost)" : kh.Key)} "
                          + $"down={(kh.Down ? "true" : "false")} mods={kh.Mods} status={heldRc} {Tids()}");
                    // The Hand or the tool that came back shows in the toolbar.
                    DirtyFromModel();
                    dirty = true;
                    cause = "key";
                    _panelStale = true;
                    break;

                case WheelCmd wh:
                    if (_engine == IntPtr.Zero) { break; }
                    var wheelRc = JasCore.jas_wheel_event(_engine, wh.X, wh.Y, wh.Dx, wh.Dy, wh.Mods);
                    if (wheelRc != JasCore.StatusOk) { _report($"RUSTFAIL WHEEL status={wheelRc} {Tids()}"); }
                    dirty = true;
                    cause = "wheel";
                    break;

                case PointerReportCmd pr:
                    ApplyPointerReport(pr);
                    break;

                case DialogOpenCmd dop:
                    ApplyDialogOpen(dop);
                    dirty = true;
                    cause = "dialog";
                    break;

                case LoadCmd l:
                    var loaded = ApplyLoad(l);
                    _report(loaded
                        ? $"RUSTOK {LastStatus} {Tids()}"
                        : $"RUSTFAIL {LastStatus} {Tids()}");
                    // Row 284: a script's app_state, right after the launch's open.
                    if (loaded) { ApplySeeds(); }
                    dirty = true;
                    cause = "load";
                    _panelStale = true;
                    break;

                case SceneCmd s:
                    ApplyScene(s.Scene);
                    break;

                case DumpCmd d:
                    ApplyDump(d.Path);
                    break;

                case HashCmd h:
                    _hashLabel = h.Label;
                    dirty = true;
                    break;

                case DpiCmd dp:
                    if (_engine != IntPtr.Zero) { JasCore.jas_set_dpi_scale(_engine, dp.Scale); }
                    _scaleX = (float)dp.Scale;
                    break;

                case UiStallDoneCmd u:
                    ApplyUiStallDone(u);
                    break;

                case MenuRefreshCmd mr:
                    ApplyMenuRefresh(mr.Cause);
                    break;

                case SaveCmd sv:
                    ApplySave(sv.Path, sv.Then);
                    break;

                case SaveRequestCmd sr:
                    SaveFront(sr.AskPlace, SaveThen.Stay);
                    break;

                case OpenCmd op:
                    if (ApplyOpen(op.Path)) { dirty = true; cause = "open"; _panelStale = true; }
                    break;

                case PanelOpenCmd po:
                    ApplyPanelOpen(po);
                    break;

                case PaneOpenCmd pn:
                    ApplyPaneOpen(pn);
                    break;

                case DockOpenCmd dk:
                    ApplyDockOpen(dk);
                    break;

                case LayoutOpCmd lo:
                    ApplyLayoutOp(lo);
                    // The Window menu's check marks say which panels are on the screen.
                    if (ForPerson) { ApplyMenuRefresh("layout"); }
                    break;

                case PanesCmd pane:
                    // Of moves that follow each other only the last one counts.
                    if (pane.Hand == "move" && i + 1 < batch.Count && batch[i + 1] is PanesCmd { Hand: "move" }) { break; }
                    // A minimised window has no room, and its panes stay as they were.
                    if (pane.W > 0 && pane.H > 0) { _roomAsked = (pane.W, pane.H); }
                    LayPanes(pane, always: true);
                    break;

                case EdgeRectsCmd er:
                    ApplyEdgeRects(er);
                    break;

                case DockWidthCmd dw:
                    ApplyDockWidth(dw);
                    break;

                case PaneWidthCmd pw:
                    ApplyPaneWidth(pw);
                    break;

                case McpAttachCmd mat:
                    ApplyMcpAttach(mat);
                    break;

                case McpLineCmd ml:
                    // A proposal previews IN the document, so a line can move it
                    // as a key can: read the model, repaint, re-read the panes.
                    ApplyMcpLine(ml);
                    DirtyFromModel();
                    dirty = true;
                    cause = "mcp";
                    _panelStale = true;
                    ApplyMenuRefresh("mcp");
                    break;

                case McpDecideCmd md:
                    ApplyMcpDecide(md);
                    DirtyFromModel();
                    dirty = true;
                    cause = "mcp";
                    _panelStale = true;
                    ApplyMenuRefresh("mcp");
                    break;

                case PanelClickCmd pc:
                    if (ApplyPanelClick(pc)) { dirty = true; cause = "panel"; }
                    // SB_PROBE (jas §373): a panel step lands on the document as a
                    // key does, so it is read the same way, run or refused.
                    if (ProbePath is not null) { _probePending = true; }
                    break;

                case DialogEventCmd de:
                    if (ApplyDialogEvent(de)) { dirty = true; cause = "dialog"; }
                    // SB_PROBE (jas 1006 A): a dialog event, OK included, lands on
                    // the document as a panel step does, so it is read the same
                    // way, run or refused (ProbeWire.Kinds).
                    if (ProbePath is not null) { _probePending = true; }
                    break;

                case DialogDismissCmd dd:
                    if (ApplyDialogDismiss(dd)) { dirty = true; cause = "dialog"; }
                    // SB_PROBE (jas 1006 A): a dismiss restores a previewed document.
                    if (ProbePath is not null) { _probePending = true; }
                    break;

                case MenuActionCmd ma:
                    if (ApplyMenuAction(ma)) { dirty = true; cause = "menu"; }
                    // SB_PROBE (jas §389): a menu step lands on the document as a
                    // key does, so it is read the same way; a paste deferred for
                    // the clipboard is read when its resend lands.
                    if (ProbePath is not null && !_menuDeferred) { _probePending = true; }
                    break;

                case PanelMenuCmd pm:
                    if (ApplyPanelMenu(pm)) { dirty = true; cause = "panel-menu"; }
                    // SB_PROBE (jas 1006 A): an item RUN, run or refused; a read
                    // of the menu (Index < 0) moves nothing and is not probed.
                    if (ProbePath is not null && pm.Index >= 0) { _probePending = true; }
                    break;

                case RowDragCmd rd:
                    if (rd.Over && i + 1 < batch.Count && batch[i + 1] is RowDragCmd { Over: true }) { break; }
                    if (ApplyRowDrag(rd)) { dirty = true; cause = "panel"; if (ProbePath is not null) { _probePending = true; } }
                    if (!rd.Over) { _panelStale = true; }
                    break;

                case RowMenuCmd rm:
                    ApplyRowMenu(rm);  // a read: it moves nothing
                    break;

                case PanelSynthCmd ps:
                    // It paints and hashes at each of its own steps, so it
                    // asks this drain for nothing.
                    ApplyPanelSynth(ps);
                    break;

                case PanelValueSynthCmd pv:
                    // It hashes nothing, so a step that moved the document
                    // asks this drain for a frame, as a person's click does.
                    if (ApplyPanelValueSynth(pv)) { dirty = true; cause = "panel"; }
                    // SB_PROBE (jas 1006 A): it commits as a person's click does.
                    if (ProbePath is not null) { _probePending = true; }
                    break;
            }
            // ONE PROBE PER ACT (flask STATUS-flask 1124): under SB_PROBE an act
            // that armed the probe ends this batch, so its probe describes it
            // alone; the drain runs the rest as the next batch.
            if (ProbeWire.EndsBatch(ProbePath is not null, _probePending))
            {
                next = i + 1;
                break;
            }
        }

        // Another document came to the front (a tab closed, a save's next step):
        // what shows is drawn again, whatever the act itself answered.
        if (_frontMoved)
        {
            _frontMoved = false;
            _panelStale = true;
            if (!dirty) { dirty = true; cause = "document"; }
            DirtyFromModel();
            ApplyMenuRefresh("document");
        }

        // (A) W1b: the artist's edits reach the client by PULL (BL3: no
        // callback crosses the ABI). Once per drain that held a crossing that
        // CAN edit, while a client is attached; one that owed nothing is quiet.
        if (_mcpAttached && editing) { McpWrite(JasCore.jas_mcp_observe(_engine), "observe"); }

        // ONE plan re-read per drain, however many commands in it could have
        // moved the document -- the same collapse a repaint gets.
        if (_panelStale)
        {
            _panelStale = false;
            ApplyPanelRefresh(cause);
            // The toolbar's `checked` follows `active_tool`, which a gesture's
            // tool can move; it is re-read with the dock, never inside the
            // dock's own refresh (Q6.2 counts the dock open's crossings).
            ApplyPanesRefresh(cause);
        }

        // Any act can have moved the panes (a menu line, a shortcut, the dock's own).
        if (_roomAsked is { } room && batch.Any(c => c is not (PointerCmd or ResizeCmd or RepaintCmd or WheelCmd or PanesCmd)))
        {
            LayPanes(new PanesCmd { W = room.W, H = room.H }, always: false);
        }

        RefreshCursor();
        TellNameField();
        // A step or a blink that fell due among these commands needs its frame too,
        // the last one of a glide above all.
        if (StepMoves() && !dirty) { dirty = true; cause = MovesCause; }

        if (dirty && _swapChain is not null)
        {
            // ONE frame per drain. That is what removes F-5: sixty frames per
            // event becomes one frame per BATCH of events.
            RepaintOnce(cause, resizes);
        }

        // SB_PROBE: after a gesture lands, AFTER the plan re-read and the
        // repaint above, so every reading describes the same moment.
        if (_probePending) { _probePending = false; ApplyProbe(); }

        // O3's row, written HERE and not at the end of the sleep, because the
        // two facts it has to carry -- what was requested during the stall and
        // what was actually painted after it -- are not both known until the
        // post-stall drain has run. A row written earlier would have to say
        // `pending` in the field the oracle reads.
        if (_stallArmed && resizes > 0)
        {
            FlushStallRow(resizes, _lastResizeRequested);
        }

        if (applied)
        {
            PostToUi(() => SurfaceSettled?.Invoke());
        }
        return true;
    }

    /// <summary>
    /// How long the head of the loop may wait, or -1 to block forever.
    ///
    /// ⛔ NO CLAMP HELPER, DELIBERATELY (FREEZE §1.5 / O2b). A past deadline
    /// yields 0 -- "take whatever is already there, then fire" -- written as an
    /// `if`, because `Math.Max` is banned in this shell as a whole identifier
    /// and the ban is on the SHAPE, not on the three sites F-6 found.
    /// </summary>
    private int PendingTimeoutMs()
    {
        if (_stallArmed) { return StallDrainGraceMs; }
        if (_handDeadlineMs >= 0)
        {
            var left = _handDeadlineMs - Environment.TickCount64;
            if (left < 0) { return 0; }
            if (left > int.MaxValue) { return int.MaxValue; }
            return (int)left;
        }
        if (_moveDueMs < 0) { return -1; }
        var wait = _moveDueMs - Environment.TickCount64;
        return wait < 0 ? 0 : (int)wait;
    }

    private const string MovesCause = "moves";

    /// <summary>When something that moves by itself is drawn next; -1 when nothing does.</summary>
    private long _moveDueMs = -1;
    private bool _gliding;
    private readonly Windows.UI.ViewManagement.UISettings _system = new();

    /// <summary>
    /// One look at what moves by itself (`jas_step_moves`), before each frame of a
    /// window that a person uses. Windows' "Animation effects" off: nothing glides.
    /// </summary>
    /// <returns>Whether it moved, so that the picture is another.</returns>
    private bool StepMoves()
    {
        if (!ForPerson || _engine == IntPtr.Zero) { return false; }
        var moved = _gliding || (_moveDueMs >= 0 && Environment.TickCount64 >= _moveDueMs);
        var next = JasCore.jas_step_moves(_engine, _system.AnimationsEnabled ? (byte)1 : (byte)0);
        _moveDueMs = next < 0 ? -1 : Environment.TickCount64 + next;
        // The panels hear of the view when it has come to rest.
        if (_gliding && next != 0) { ApplyPanelRefresh(MovesCause); ApplyPanesRefresh(MovesCause); }
        _gliding = next == 0;
        return moved || _gliding;
    }

    /// <summary>
    /// A bounded wait expired with nothing in the queue. Each armed latch writes
    /// its OWN row -- silence is never the answer.
    /// </summary>
    private void FlushArmedTimeouts()
    {
        if (_stallArmed)
        {
            FlushStallRow(0, "none");
            return;
        }
        if (_handDeadlineMs < 0) { return; }

        // ⛔ NEVER A SYNTHETIC RECEIPT WEARING `REAL` (FREEZE §5 stop 4). The
        // hand did not arrive, so the scene is NOT RUN and says why. The two
        // refusals are DIFFERENT facts and are not merged: "no press at all"
        // means the injector never reached the window (UIPI is undetectable at
        // the injector, per the SendInput page); "pressed and never released"
        // means it did reach it and the gesture was left open.
        var scene = _handScene;
        var waited = _handWaitMs;
        var pressed = _handPressSeen;
        _handDeadlineMs = -1;
        _handScene = "";
        _handPressSeen = false;

        var why = pressed
            ? $"pressed but never released within {waited}ms"
            : $"no press within {waited}ms";
        LastStatus = $"NOT RUN: hand refused ({why})";
        _report($"{LastStatus} scene={scene} surface={_width}x{_height} {Tids()}");

        // ⭐ AND THE SCENE IS NOT OVER. `retained`'s round trip does not need a
        // gesture -- retention is the claim, and a refused hand only costs it
        // the mutation clause -- so the mutation is marked NOT RUN on its own
        // row and everything downstream of it runs. `pointer` IS the gesture and
        // has nothing to proceed to.
        if (string.Equals(scene, "retained", StringComparison.Ordinal))
        {
            CompleteRetainedWithoutGesture(why);
        }
        PostToUi(() => SceneCompleted?.Invoke());
    }

    /// <summary>
    /// The UI thread woke up. Arm the SAME latch the render arm arms, so the
    /// post-stall drain (or its bounded grace) writes O3's `STALL` row.
    ///
    /// ⛔ ARMED HERE AND NOT BEFORE THE SLEEP, AND THE ORDER IS THE MEASUREMENT.
    /// The latch's grace is <see cref="StallDrainGraceMs"/>; armed before a 20 s
    /// UI sleep it would expire while the XAML thread was still asleep and write
    /// `resize-during-stall=none` -- and it would be TRUE, because the thread
    /// that posts `SB_RESIZE`'s steps is the thread that is sleeping. The stall
    /// is over when the sleeper says so.
    ///
    /// The status is set HERE for the same reason: the old text claimed a sleep
    /// that had not happened yet, on an arm where the render thread never sleeps
    /// at all.
    /// </summary>
    private void ApplyUiStallDone(UiStallDoneCmd u)
    {
        _stallSlept = 0;
        _stallTid = u.Tid;
        _stallArmed = true;
        LastStatus = $"UI-STALL DONE ui-stall={u.Ms}ms stall-tid={u.Tid} slept on the XAML "
                   + $"THREAD (not the render thread); the STALL row carries what the "
                   + $"post-stall drain applied surface={_width}x{_height}";
        _report($"UI-STALL DONE ui-stall={u.Ms}ms stall-tid={u.Tid} "
              + $"surface={_width}x{_height} {Tids()}");
    }

    /// <summary>O3's one row, written once. A second call is a no-op.</summary>
    private void FlushStallRow(int resizes, string requested)
    {
        if (!_stallArmed) { return; }
        _stallArmed = false;
        // The verdict prefix: this row ENDS the `stall` scene, so it is the row
        // the window title carries when the run finishes (see PaintAndHash).
        _report($"RUSTOK STALL render-stall={_stallSlept}ms stall-tid={_stallTid} "
              + $"ui-stall={_uiStallMs}ms resize-during-stall={requested} "
              + $"resizes-in-drain={resizes} painted-after-stall={_width}x{_height} "
              + $"{Tids()}");
    }

    /// <summary>
    /// Name the FIRST present in the log, once (FREEZE §2 O3's DXGI-eye clause).
    ///
    /// The camera is a GATE for exactly one row -- the first worker-thread
    /// present in the `retained` scene -- because the realistic failure there is
    /// S-OK-SHAPED: every call succeeds and the panel shows a stale or blank
    /// surface. A capture is only evidence if the harness knows WHICH present it
    /// is a photograph of, so the present announces itself with the surface it
    /// put up and the thread that put it there.
    ///
    /// ⚠️ EMITTED FROM <see cref="RepaintOnce"/> ONLY, which is the only present
    /// path the `retained` scene takes. The one-shot scenes (`goldens`,
    /// `document`, `selection-marquee`) present through their own loops and do
    /// NOT emit this row -- said here so its absence from those runs is not read
    /// as a present that did not happen.
    /// </summary>
    private void MarkFirstPresent()
    {
        if (_firstPresentSeen) { return; }
        _firstPresentSeen = true;
        _report($"FIRST-PRESENT surface={_width}x{_height} "
              + $"paint-on-ui={(PaintOnUi ? "1" : "0")} {Tids()}");
    }

    /// <summary>
    /// Run one paint step ON THE UI THREAD and wait for it. Returns null on
    /// success, or the refusal text.
    ///
    /// ⚠️ THE ONE RENDER-SIDE WAIT IN THIS SHELL, AND IT IS THE CONTROL'S OWN
    /// MECHANISM. Everywhere else the render thread posts fire-and-forget,
    /// because a wait in the resize path is the freeze's stop 2 by a second
    /// door. Here the wait IS the design being demonstrated -- the paint has to
    /// have finished before the row that names its thread is written -- so it is
    /// bounded, and a UI thread that does not run the step within
    /// <see cref="PaintOnUiWaitMs"/> is a REFUSAL with a name rather than a hang.
    ///
    /// The event is deliberately NOT disposed: on the timeout path the UI thread
    /// may still be about to `Set()` it, and disposing under that race turns a
    /// clean refusal into an `ObjectDisposedException` on the wrong thread.
    /// </summary>
    private string? RunPaintStepOnUi(Action step)
    {
        var ui = _ui;
        if (ui is null) { return "SB_PAINT_ON_UI: there is no dispatcher to marshal to"; }

        var done = new ManualResetEventSlim(false);
        string? threw = null;
        var queued = ui.TryEnqueue(() =>
        {
            try { step(); }
            catch (Exception ex) { threw = $"{ex.GetType().Name}: {ex.Message}"; }
            finally { done.Set(); }
        });
        if (!queued) { return "SB_PAINT_ON_UI: the dispatcher refused the paint step"; }
        if (!done.Wait(PaintOnUiWaitMs))
        {
            return $"SB_PAINT_ON_UI: the UI thread did not run the paint step within "
                 + $"{PaintOnUiWaitMs}ms (is SB_UI_STALL_MS set on the same run?)";
        }
        return threw;
    }

    /// <summary>
    /// Create the device and the composition swapchain, then create the engine.
    ///
    /// SCALARS ONLY: no `panel` crosses to this thread. The bind that DOES need
    /// the panel is posted back to the UI thread, fire-and-forget.
    /// </summary>
    private void ApplyAttach(AttachCmd a)
    {
        _width = a.Width;
        _height = a.Height;
        _scaleX = a.ScaleX;
        _scaleY = a.ScaleY;

        // BGRA_SUPPORT is REQUIRED for Direct2D interop, and omitting it fails
        // later and elsewhere: the device creates fine and D2D refuses the
        // surface, which reads as a D2D fault rather than a device flag.
        // DEBUG LAYER FIRST, falling back if it is not installed. The layer is an
        // optional Windows feature, so its absence must not become the failure --
        // but with it, D3D states the REASON a call was rejected instead of
        // leaving an HRESULT to be guessed at.
        const D3D11_CREATE_DEVICE_FLAG bgra = D3D11_CREATE_DEVICE_FLAG.D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        var flags = bgra | D3D11_CREATE_DEVICE_FLAG.D3D11_CREATE_DEVICE_DEBUG;
        DebugLayer = "on";

        // WARP fallback so a box with no usable GPU produces a slow frame rather
        // than an unexplained device failure. The Rust-side tests use WARP for
        // the same reason.
        var hr = PInvoke.D3D11CreateDevice(
            null, D3D_DRIVER_TYPE.D3D_DRIVER_TYPE_HARDWARE, default, flags, default,
            SdkVersion, out var device, out var immediate);
        if (hr.Failed)
        {
            // Almost certainly the debug layer missing; retry without it.
            flags = bgra;
            DebugLayer = "unavailable";
            hr = PInvoke.D3D11CreateDevice(
                null, D3D_DRIVER_TYPE.D3D_DRIVER_TYPE_HARDWARE, default, flags, default,
                SdkVersion, out device, out immediate);
        }
        Adapter = "hardware";
        if (hr.Failed)
        {
            PInvoke.D3D11CreateDevice(
                null, D3D_DRIVER_TYPE.D3D_DRIVER_TYPE_WARP, default, flags, default,
                SdkVersion, out device, out immediate).ThrowOnFailure();
            Adapter = "warp";
        }
        _device = device;
        _immediate = immediate;

        // The factory comes FROM the device rather than from CreateDXGIFactory2,
        // so the swapchain is guaranteed to be on the same adapter as the device
        // that draws into it. A mismatch there produces a black panel and no
        // error, which is the failure shape this whole branch exists to refuse.
        ((IDXGIDevice)_device).GetAdapter(out var adapter);
        adapter.GetParent<IDXGIFactory2>(out var factory);

        var desc = new DXGI_SWAP_CHAIN_DESC1
        {
            Width = _width,
            Height = _height,
            Format = DXGI_FORMAT.DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo = false,
            SampleDesc = new DXGI_SAMPLE_DESC { Count = 1, Quality = 0 },
            BufferUsage = DXGI_USAGE.DXGI_USAGE_RENDER_TARGET_OUTPUT,
            // Two buffers and a FLIP model: composition swapchains REQUIRE flip,
            // and MSAA is not permitted, which is why SampleDesc is 1/0. It is
            // also why O1's hash needs NO TOLERANCE: there is no multisample
            // resolve to introduce a machine-dependent bit.
            BufferCount = 2,
            Scaling = DXGI_SCALING.DXGI_SCALING_STRETCH,
            SwapEffect = DXGI_SWAP_EFFECT.DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode = DXGI_ALPHA_MODE.DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags = 0,
        };

        factory.CreateSwapChainForComposition(_device, in desc, null, out var swapChain);
        _swapChain = swapChain;

        // Same rule as Resize: the direct route never touches this surface.
        if (OffscreenMode) { CreateOffscreenTarget(); }

        _swapChainUnknown = Marshal.GetIUnknownForObject(_swapChain);
        _hasSurface = true;

        // ⛔ THE ENGINE IS CREATED HERE, ON THIS THREAD, AND EXACTLY ONCE. Coat 1.
        _engine = JasCore.jas_engine_new();
        if (_engine == IntPtr.Zero)
        {
            LastStatus = "ATTACH FAILED: the core would not create a session";
            _report($"RUSTFAIL {LastStatus} {Tids()}");
            return;
        }
        JasCore.jas_set_dpi_scale(_engine, _scaleX);
        var picker = System.Text.Encoding.UTF8.GetBytes("picks_screen_color");
        var lent = JasCore.jas_host_lends(_engine, picker, (nuint)picker.Length, 1);
        if (lent != JasCore.StatusOk) { _report($"RUSTFAIL jas_host_lends returned {lent} {Tids()}"); }
        KeepIn(KeepFolder());
        DirtyFromModel();   // a drawing of the last session may come back unsaved
        // jas row 149: the libraries this shell saved (under `LibraryRoot`, where
        // `ApplyLibraryWrites` puts them) join the bundle's before the first plan,
        // as the Mac's do at launch. One row says what the engine took.
        var root = UserLibrariesWire.RootBytes(LibraryRoot);
        _report(UserLibrariesWire.Row(JasCore.TakeString(
            JasCore.jas_engine_load_user_libraries(_engine, root, (nuint)root.Length))) + $" root={LibraryRoot}");
        TellViewport();
        // The window validated SB_TOOL against `jas_tool_count`; a refusal
        // here would mean the core's list moved under it, and it is named.
        var toolStatus = JasCore.jas_set_tool(_engine, ToolIndex);
        if (toolStatus != 0)
        {
            _report($"RUSTFAIL jas_set_tool({ToolIndex}) returned {toolStatus} {Tids()}");
        }
        RefreshCursor();

        BindPanelFromRenderThread();
        LastStatus = $"attached {SurfaceLabel()} on {Adapter}";
    }

    /// <summary>
    /// Post the `SetSwapChain` to the UI thread and RETURN IMMEDIATELY.
    ///
    /// ⛔ FIRE-AND-FORGET, AND A BLOCKING WAIT HERE IS §5 STOP 2's DEADLOCK BY A
    /// SECOND DOOR. If this thread waited for the dispatcher while the dispatcher
    /// was waiting for a frame, neither would move and the window would look
    /// exactly like a hung app -- which is what the pump exists to prevent.
    /// </summary>
    private void BindPanelFromRenderThread()
    {
        var unk = _swapChainUnknown;
        PostToUi(() =>
        {
            try
            {
                var panel = _panel;
                if (panel is null || unk == IntPtr.Zero) { return; }
                var native = panel.As<ISwapChainPanelNative>();
                native.SetSwapChain(unk);
            }
            catch (Exception ex)
            {
                _report($"RUSTFAIL SetSwapChain threw {ex.GetType().Name}: {ex.Message} {Tids()}");
            }
        });
    }

    private void PostToUi(Action action)
    {
        var ui = _ui;
        if (ui is null) { return; }
        ui.TryEnqueue(() => action());
    }

    /// <summary>
    /// (Re)create the offscreen target at the CURRENT `_width`/`_height`.
    ///
    /// SPLIT OUT FOR THE RESIZE PATH, and the split is the fix rather than
    /// tidying: while this lived inline it ran exactly once, so the target kept
    /// its initial size for the life of the window.
    /// </summary>
    private void CreateOffscreenTarget()
    {
        var texDesc = new D3D11_TEXTURE2D_DESC
        {
            Width = _width,
            Height = _height,
            MipLevels = 1,
            ArraySize = 1,
            Format = DXGI_FORMAT.DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc = new DXGI_SAMPLE_DESC { Count = 1, Quality = 0 },
            Usage = D3D11_USAGE.D3D11_USAGE_DEFAULT,
            BindFlags = D3D11_BIND_FLAG.D3D11_BIND_RENDER_TARGET,
            CPUAccessFlags = 0,
            MiscFlags = 0,
        };
        _device!.CreateTexture2D(in texDesc, null, out var off);
        _offscreen = off;
        // Resolve the base interface ONCE, here, where a failure is legible and
        // happens before any frame. Doing it at the call site made the marshaller
        // convert on every copy and it threw from InterfaceMarshaler.
        _offscreenRes = (ID3D11Resource)off;
    }

    /// <summary>
    /// Resize the swapchain AND the offscreen target. Both, or neither.
    ///
    /// ⛔ THE PAIRING IS THE WHOLE POINT. `ResizeBuffers` alone leaves the back
    /// buffer bigger than the target, and `CopyResource` is `void` -- D3D11 DROPS
    /// a mismatched copy instead of faulting.
    ///
    /// THE OLD BUFFER REFERENCES MUST BE GONE FIRST. `ResizeBuffers` fails with
    /// DXGI_ERROR_INVALID_CALL while any back-buffer reference is outstanding,
    /// and the RCW `GetBuffer` hands back is only released when the GC finalizes
    /// it. The collect below is what makes the call legal; it runs ON THIS
    /// THREAD, once per drain rather than once per frame, and never touches the
    /// hot path that the README records corrupting the heap.
    /// </summary>
    private bool ApplyResize(ResizeCmd r)
    {
        if (_swapChain is null || _device is null)
        {
            LastStatus = "resize: not started";
            return false;
        }
        var w = r.Width;
        var h = r.Height;
        if (w == _width && h == _height) { return false; }

        // Drop our reference to the old target BEFORE resizing, so the only
        // outstanding references are the swapchain's own.
        _offscreenRes = null;
        _offscreen = null;

        var swGc = System.Diagnostics.Stopwatch.StartNew();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        swGc.Stop();

        // ⚠️ `ResizeBuffers` IS PROJECTED AS `void`, NOT AS AN HRESULT, unlike
        // `Present` which returns one. CsWin32 generates it PreserveSig(false),
        // so failure arrives as a thrown COMException. Two neighbouring calls on
        // the SAME interface with two different error conventions is exactly the
        // kind of thing that gets "tidied" into a silent hole later.
        var swBuf = new System.Diagnostics.Stopwatch();
        try
        {
            swBuf.Start();
            _swapChain.ResizeBuffers(0, w, h, DXGI_FORMAT.DXGI_FORMAT_UNKNOWN, 0);
            swBuf.Stop();
        }
        catch (Exception ex)
        {
            LastStatus = $"resize {w}x{h}: ResizeBuffers threw {ex.GetType().Name}: {ex.Message}";
            _report($"RUSTFAIL {LastStatus} {Tids()}");
            _width = 0;
            _height = 0;
            _hasSurface = false;
            return false;
        }

        _width = w;
        _height = h;
        var swTgt = System.Diagnostics.Stopwatch.StartNew();
        if (OffscreenMode) { CreateOffscreenTarget(); }
        swTgt.Stop();

        // ⭐ THE RE-BIND, AFTER EVERY SUCCESSFUL ResizeBuffers. The UWP
        // DirectX-interop page's own note says the panel must be handed the
        // swapchain again; the tree at 3c8fddce never did (`SwapChainHost.cs:
        // 329-372`) and F-4's resize still repainted, which is counter-evidence
        // and not a refutation -- that resize repainted the PROBE, and nothing
        // asserted the composed output. So it is done, fire-and-forget, and its
        // omission would have been a named negative rather than a silent
        // invariant.
        BindPanelFromRenderThread();
        TellViewport();

        ResizeCost = $"rcw-release={swGc.Elapsed.TotalMilliseconds:F2}ms "
                   + $"resizebuffers={swBuf.Elapsed.TotalMilliseconds:F2}ms "
                   + $"target-recreate={swTgt.Elapsed.TotalMilliseconds:F2}ms";
        LastStatus = $"resized to {SurfaceLabel()} :: {ResizeCost}";
        return true;
    }

    /// <summary>
    /// The engine's viewport is this surface, so Fit in Window, Fit Artboard and
    /// the View menu's zoom centre on what is on screen and not on the model's
    /// 888x900 default (the 10-30 feel sitting's page, §3). Physical pixels, as
    /// every pointer is; the core divides by the scale it was told, and a scale
    /// change alone re-derives it there.
    /// </summary>
    private void TellViewport()
    {
        if (_engine == IntPtr.Zero || _width == 0 || _height == 0) { return; }
        var rc = JasCore.jas_set_viewport_size(_engine, _width, _height);
        if (rc != 0) { _report($"RUSTFAIL jas_set_viewport_size({_width}x{_height}) returned {rc} {Tids()}"); }
    }

    private void ApplyPointer(PointerCmd p)
    {
        if (_engine == IntPtr.Zero) { return; }
        // A scene WAITING for a hand stops asking "did anyone press?" the moment
        // one does, so its timeout can distinguish an injector that never
        // reached the window from a gesture left open.
        if (_handDeadlineMs >= 0 && p.Kind == JasCore.PointerPress) { _handPressSeen = true; }
        JasCore.jas_pointer_event(_engine, p.Kind, p.X, p.Y, p.Mods);
        // A double click changes the model and opens a dialog as a release does
        // (isolation, the Artboard Options).
        if (p.Kind is JasCore.PointerRelease or JasCore.PointerDoubleClick)
        {
            DirtyFromModel();
            ApplyDialogAfterRelease();
        }
    }

    /// <summary>
    /// jas §284 (a): a tool may open a dialog (Alt+click with Scale), and
    /// `jas_pointer_event` has no reply to say so. Read the plan after the
    /// release and publish it only when it differs from the dialog shown.
    /// </summary>
    private void ApplyDialogAfterRelease()
    {
        var raw = JasCore.TakeString(JasCore.jas_dialog_plan(_engine, DialogAvailW, 0));
        var shown = Dialog?.Reading is { Open: true } r ? r.Id : null;
        if (DialogWire.AfterRelease(shown, DialogWire.Read(raw))) { ApplyDialogRefresh("release"); }
    }

    /// <summary>
    /// The gesture's receipt, written where `jas_selection_len` can be read (BL2).
    ///
    /// ⛔ THE COUNTERS COME FROM THE WinUI HANDLERS AND NOWHERE ELSE. A synthetic
    /// gesture cannot increment them, which is what makes `POINTER REAL` mean
    /// something -- the marquee at `SwapChainHost.cs:858-893` emitted
    /// `press=1 move=2 release=1` for its whole life without a pointer ever
    /// existing.
    /// </summary>
    private void ApplyPointerReport(PointerReportCmd r)
    {
        // ⛔ AN UNLOADED ENGINE IS `NOT RUN`, NEVER A `selected=0` -- a repair
        // folded in from flask's rows on the merged shell (R7/R8). A real hand
        // on the `document` scene reported `selected=0` while the synthesised
        // gesture reported 1, and the cause was that the control paints through
        // its OWN engine and never loads the HELD one, so the pointer drove an
        // EMPTY document. The tell was `loads(shell)=0`, on a row that did not
        // carry it.
        //
        // The scenes N3 adds (`pointer`, `retained`) load the held engine, so
        // that cause is gone -- but THE HAZARD IS NOT, because an empty-held-
        // engine `selected=0` is BYTE-IDENTICAL to O4's empty-canvas negative
        // control, which is a row that must read `selected=0` and mean the
        // opposite thing. Two states that produce the same row cannot both be
        // measured by it. So every gesture row now carries `doc=HELD|NONE` and
        // `loads(shell)=`, and a row about an engine that has never been loaded
        // REFUSES to print a selection figure at all.
        var loaded = _engine != IntPtr.Zero && _loadsShell > 0;
        var doc = loaded ? "HELD" : "NONE";
        string selField;
        if (loaded)
        {
            var selected = JasCore.jas_selection_len(_engine);
            selField = selected == nuint.MaxValue
                ? "selected=n/a"
                : $"selected={selected}";
        }
        else
        {
            selField = "NOT RUN: held engine has no document";
        }

        // ⛔ THE PROVENANCE IS A FIELD, DERIVED FROM THE KIND AND FROM NOTHING
        // ELSE. `SYNTHETIC` is set only by the replay of `SB_SYNTH_DRAG`;
        // `REAL` is reachable only from the WinUI handlers, which are the only
        // things that can increment the counters. A row can therefore never
        // claim a provenance its counters did not come from.
        var provenance = string.Equals(r.Kind, "SYNTHETIC", StringComparison.Ordinal)
            ? "SYNTHETIC"
            : "REAL";

        // ⛔ `n/a`, NOT `0`, ON THE SYNTHETIC ARM -- AND THE DIFFERENCE IS THIS
        // SEAT'S OWN F-A FINDING, ONE FIELD ON. `raised` counts every
        // `PointerMoved` the WINDOW raised, in `MainWindow.OnPointerMoved`; the
        // synthetic replay is applied inline on the render thread and enters
        // that method never, so the counter is not zero-because-nothing-
        // happened, it is zero-because-nobody-looked. Printing `0` there makes
        // the identity `raised == move + dup-frames` read as VIOLATED on a row
        // that cannot hold it -- measured 2026-09-06, one red -- which is
        // exactly the shape of #117's `STARTUP render-tid=0`: an unmeasured
        // slot wearing a measurement's spelling. The harness reads a
        // non-numeric value as "this arm does not apply" and says so by name.
        var raisedField = string.Equals(provenance, "REAL", StringComparison.Ordinal)
            ? r.MovesRaised.ToString()
            : "n/a";
        _report(
            $"POINTER {r.Kind} press={r.Press} move={r.Move} release={r.Release} double={r.Double} "
          + $"dup-frames={r.DupFrames} raised={raisedField} "
          + $"id={r.PointerId} device={r.Device} hit={r.Hit} tool=0 pointer={provenance} "
          + $"doc={doc} loads(shell)={_loadsShell} "
          + $"press@=({r.PressX:F1},{r.PressY:F1}) release@=({r.ReleaseX:F1},{r.ReleaseY:F1}) "
          + $"{selField} surface={_width}x{_height} scale={_scaleX:0.##} {Tids()}");

        // A SCENE THAT WAS WAITING FOR THIS GESTURE IS NOW FINISHED, and only a
        // gesture that came through the handlers closes it: the synthetic replay
        // is applied inline by the scene that asked for it and never arrives
        // here as the thing being waited for.
        if (_handDeadlineMs < 0 || provenance != "REAL") { return; }
        var scene = _handScene;
        _handDeadlineMs = -1;
        _handScene = "";
        _handPressSeen = false;
        ApplyDump("sb-doc-after.json");
        if (string.Equals(scene, "retained", StringComparison.Ordinal))
        {
            // The mutation's own frame, hashed at the surface `A` was hashed at,
            // BEFORE the resize walk starts. `A-MUT` is the round trip's H0, and
            // it says on its face which hand moved the document -- a REAL one
            // here, because only the WinUI handlers reach this method.
            _mutation = "REAL";
            PaintAndHash("A-MUT");
        }
        // The verdict prefix: this row ENDS the `pointer` scene (see
        // PaintAndHash for why every completion row carries one).
        _report($"RUSTOK HAND CLOSED scene={scene} pointer=REAL doc={doc} loads(shell)={_loadsShell} "
              + $"{selField} the scene's completion is posted now "
              + $"surface={_width}x{_height} {Tids()}");
        PostToUi(() => SceneCompleted?.Invoke());
    }

    /// <summary>Row 284: whether `SB_PANEL_SEED` was applied (once, to the launch's document).</summary>
    private bool _seedsApplied;

    /// <summary>
    /// Row 284 (jas STATUS-flask 1027 item 2): `SB_PANEL_SEED` (a script's
    /// `app_state`, <see cref="SeedWire"/>) seeded into the engine right after the
    /// launch's open, through `jas_script_seed_panel`, so the panels read it back
    /// as they would a person's own selection. Once per launch. Named, never
    /// silent: `SEED panel=… key=… ok` per seed, `SEED DONE seeds=N`, or
    /// `RUSTFAIL SEED REFUSED` with the knob's or the engine's reason.
    /// </summary>
    private void ApplySeeds()
    {
        if (_seedsApplied) { return; }
        _seedsApplied = true;
        var (seeds, why) = SeedWire.Seeds(Environment.GetEnvironmentVariable("SB_PANEL_SEED"));
        if (why is not null) { _report($"RUSTFAIL SEED REFUSED -- {why} {Tids()}"); return; }
        if (seeds.Count == 0) { return; }
        foreach (var (panel, key, value) in seeds)
        {
            var json = System.Text.Encoding.UTF8.GetBytes(SeedWire.Envelope(panel, key, value));
            var rc = JasCore.jas_script_seed_panel(_engine, json, (nuint)json.Length);
            if (rc != 0)
            {
                var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
                _report($"RUSTFAIL SEED REFUSED panel={panel} key={key} status={rc} channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
                return;
            }
            _report($"SEED panel={panel} key={key} ok {Tids()}");
        }
        _report($"SEED DONE seeds={seeds.Count} {Tids()}");
        _panelStale = true;
        ApplyMenuRefresh("seed");
    }

    /// <summary>
    /// COAT 1's `Load`: <c>jas_load_svg</c> ON THE HELD ENGINE, replacing whatever
    /// it held. It does not create an engine and it does not free one.
    ///
    /// Returns success and sets <see cref="LastStatus"/>; it does NOT report,
    /// because it has two callers with different receipts -- the queue (which
    /// writes a `LOADED`/`LOAD FAILED` row) and the `selection` scene (which
    /// folds the failure into its own). A method that reported for itself would
    /// give the scene two rows for one event.
    /// </summary>
    private bool ApplyLoad(LoadCmd l)
    {
        if (_engine == IntPtr.Zero)
        {
            LastStatus = "LOAD FAILED: no engine";
            return false;
        }
        var rc = JasCore.jas_load_svg(_engine, l.Svg, (nuint)l.Svg.Length);
        _loadsShell++;
        if (rc != JasCore.PaintOk)
        {
            LastStatus = $"LOAD FAILED '{l.Label}': {JasCore.Explain(rc)}";
            return false;
        }
        LastStatus = $"LOADED '{l.Label}' ({l.Svg.Length} bytes) into the RETAINED engine "
                   + $"loads(shell)={_loadsShell}";
        // jas §274: a load opens a document again after `jas_document_close`.
        SetDocumentOpen(true);
        return true;
    }

    /// <summary>
    /// Write the retained document's canonical test JSON beside the exe.
    ///
    /// BL4 held at the one place it is easiest to break: the span is Rust-owned,
    /// so it is COPIED and then freed, and the free happens even when the write
    /// throws.
    /// </summary>
    private void ApplyDump(string path)
    {
        if (_engine == IntPtr.Zero) { return; }
        try
        {
            var json = JasCore.TakeString(JasCore.jas_document_json(_engine));
            var full = System.IO.Path.Combine(AppContext.BaseDirectory, path);
            System.IO.File.WriteAllText(full, json);
            _report($"DUMP {path} bytes={json.Length} {Tids()}");
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL dump '{path}' threw {ex.GetType().Name}: {ex.Message} {Tids()}");
        }
    }

    /// <summary>
    /// The core's own crossing counters, as (created, freed) for `jas_engine_new`
    /// and `jas_engine_free`.
    ///
    /// ⭐ READ FROM THE CORE, NOT FROM THIS SHELL, AND THAT IS O1's IDENTITY
    /// CLAUSE. A shell counting its own calls is a witness to its own good
    /// behaviour. `ffi.rs:274/:284` record the crossings; this reads the dump.
    /// Read LAST in an interaction: its own `jas_free` is a counted crossing
    /// (`ffi.rs:551-556`).
    /// </summary>
    private (long Created, long Freed) EngineCounters()
    {
        try
        {
            var json = JasCore.TakeString(JasCore.jas_instr_counters_json());
            if (json.Length == 0) { return (-1, -1); }
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            long created = -1, freed = -1;
            foreach (var row in doc.RootElement.GetProperty("per_fn").EnumerateArray())
            {
                var fn = row.GetProperty("fn").GetString();
                var calls = row.GetProperty("calls").GetInt64();
                if (fn == "jas_engine_new") { created = calls; }
                else if (fn == "jas_engine_free") { freed = calls; }
            }
            return (created, freed);
        }
        catch (Exception)
        {
            return (-1, -1);
        }
    }

    // =======================================================================
    // COAT 2 — Repaint() SPLIT FROM Benchmark()
    // =======================================================================

    /// <summary>
    /// ONE frame. No frame count, NO KNOB, no loop.
    ///
    /// ⛔ THIS IS THE SPLIT F-5 NEEDED. The method the resize path reaches now
    /// draws exactly one frame, and there is no value it could report other than
    /// `frames=1`. The 60-frame loop still exists -- verbatim, in
    /// <see cref="Benchmark"/> -- so every S-B and S-C number on record keeps the
    /// loop that produced it; it is simply no longer reachable from a resize.
    /// </summary>
    private void RepaintOnce(string cause, int resizes)
    {
        if (_swapChain is null || _engine == IntPtr.Zero) { return; }

        var swPaint = new System.Diagnostics.Stopwatch();
        var swPresent = new System.Diagnostics.Stopwatch();
        string? failure = null;
        var occluded = 0;
        string? hash = null;

        // ⭐ O3's STALL, AND IT IS INSIDE ONE REPAINT ON THE RENDER THREAD
        // (FREEZE §2 O3). Not inside the marshalled paint step below: under
        // `SB_PAINT_ON_UI=1` that step runs on the XAML thread, and a stall that
        // moved with it would silently turn the RENDER-stall arm into the
        // UI-stall arm -- two controls answering different questions, collapsed
        // into one by an implementation detail. The sleep is latched to ONE
        // repaint: `_stallMs` is zeroed before it starts, so a stalled scene
        // does not stall every later frame.
        if (_stallMs > 0)
        {
            var ms = _stallMs;
            _stallMs = 0;
            _stallSlept = ms;
            _stallTid = Environment.CurrentManagedThreadId;
            Thread.Sleep(ms);
            _stallArmed = true;
        }

        // ⛔ ONE PAINT STEP, TWO THREADS TO RUN IT ON -- and it is deliberately
        // ONE body. `SB_PAINT_ON_UI` is O3's design-red control (see the field's
        // note); implementing it as a second paint path would let the two drift,
        // and the control would then be measuring the drift.
        void PaintStep()
        {
            _swapChain!.GetBuffer<IDXGISurface>(0, out var back);
            // GetComInterfaceForObject, NOT GetIUnknownForObject: for a COM
            // object exposing several interfaces those are DIFFERENT pointers,
            // and calling through the wrong vtable manifested as 0xC0000374 in
            // ntdll rather than as a clean failure.
            var backPtr = Marshal.GetComInterfaceForObject(back, typeof(IDXGISurface));
            try
            {
                _paintTid = Environment.CurrentManagedThreadId;
                swPaint.Restart();
                var rc = JasCore.jas_paint_frame(_engine, backPtr, _width, _height);
                swPaint.Stop();
                if (rc != JasCore.PaintOk) { failure = JasCore.Explain(rc); }
            }
            finally
            {
                Marshal.Release(backPtr);
            }

            if (failure is null && _hashLabel is not null)
            {
                // ⛔ BEFORE Present, NOT AFTER. Under the flip model Present
                // rotates the buffers, so a read-back after presenting samples a
                // DIFFERENT buffer than the one just painted -- a hash that
                // looks stable and describes the wrong frame.
                hash = BackBufferSha256(out var hashNote);
                if (hash is null) { failure = hashNote; }
            }

            if (failure is null)
            {
                _presentTid = Environment.CurrentManagedThreadId;
                swPresent.Restart();
                var hr = _swapChain!.Present(1, default);
                swPresent.Stop();
                if (hr.Failed) { failure = $"Present 0x{hr.Value:X8}"; }
                else if (hr.Value == StatusOccluded) { occluded++; }
                if (failure is null) { MarkFirstPresent(); }
            }
        }

        if (PaintOnUi)
        {
            var refused = RunPaintStepOnUi(PaintStep);
            if (refused is not null && failure is null) { failure = refused; }
        }
        else
        {
            PaintStep();
        }

        var head = failure is null ? "REPAINT" : "REPAINT-FAILED";
        var arrivals = _arrivals.Count == 0 ? "none" : string.Join(",", _arrivals);
        var row = $"{head} events_total={_eventsTotal} distinct_sizes={_distinctSizes.Count} "
                + $"arrivals={arrivals} frames=1 cause={cause} resizes-in-drain={resizes} "
                + $"surface={_width}x{_height} "
                + $"paint={swPaint.Elapsed.TotalMilliseconds:F2}ms "
                + $"present={swPresent.Elapsed.TotalMilliseconds:F2}ms occluded={occluded} "
                + $"loads(shell)={_loadsShell} {Tids()}";
        if (failure is not null) { row += $" failure={failure}"; }
        LastStatus = row;
        // A frame nobody asked for (a caret's blink) has no receipt of its own.
        if (failure is not null || cause != MovesCause) { _report(failure is null ? $"RUSTOK {row}" : $"RUSTFAIL {row}"); }

        if (_hashLabel is not null)
        {
            var label = _hashLabel;
            _hashLabel = null;

            // ⛔ THE COUNTERS ARE THE LAST CORE CALL BEFORE THE ROW (FREEZE
            // O1(i)), AND THE ORDER IS THE MEASUREMENT. `jas_instr_counters_json`
            // counts its own `jas_free`, and `jas_engine_free` is a recorded
            // crossing -- so a row composed before a free that is about to
            // happen reports the state one call ago. That is exactly the defect
            // flask measured on the `document` control (`2 / 0`), repaired at
            // its site by freeing before counting. Here nothing is freed at all,
            // which is the whole claim: the `retained` scene holds ONE engine
            // for the life of the window, so these rows must read
            // `engines-created=1 engines-freed=0` at every stop of the walk.
            var (created, freed) = EngineCounters();
            // `mutation=` rides on the MUTATED row and on no other, because it
            // describes what happened between `A` and this one. Putting it on
            // every hash row would invite a reader to compare a field that is
            // meaningless on three of the four.
            var mutation = string.Equals(label, "A-MUT", StringComparison.Ordinal)
                ? $"mutation={_mutation} "
                : "";
            // ⛔ THE VERDICT PREFIX, AND IT IS THE TITLE ORACLE'S REPAIR.
            // `Report` puts the LAST row in the window title, and the session-1
            // oracle requires `| RUSTOK` in it -- this seat's own hard-won rule,
            // since a bare title passes a window that says RUSTFAIL. The
            // `retained` scene's last row is `A'`, which carried no verdict, so
            // three successful runs on kenai 2026-09-04 (`retained`, `stall`,
            // the o6 squeeze) were FAILED by the oracle. The rule is right; the
            // completion rows were missing the field it reads.
            var hashVerdict = (hash is null || failure is not null) ? "RUSTFAIL" : "RUSTOK";
            _lastHash = failure is null ? hash : null;
            _lastHashSurface = $"{_width}x{_height}";
            _report(
                $"{hashVerdict} {label} surface={_width}x{_height} hash={hash ?? "n/a"} "
              + $"engines-created={created} engines-freed={freed} loads(shell)={_loadsShell} "
              + $"{mutation}{Tids()}");
            // ⛔ THE NEXT RESIZE STEP IS POSTED FROM HERE, NOT FROM THE SETTLE.
            // O1's list walks the surface AWAY and BACK, hashing at each stop.
            // If the next `AppWindow.Resize` were posted the moment the previous
            // one settled, the hash command and the next resize could land in
            // ONE drain -- one paint, at the NEW size, wearing the OLD step's
            // label. The hash row is the only point at which the previous stop
            // is finished, so it is the only safe place to ask for the next.
            PostToUi(() => HashTaken?.Invoke());
        }
    }

    /// <summary>
    /// Paint one frame and hash it, RIGHT HERE on the render thread.
    ///
    /// The scenes use this instead of <see cref="Hash"/> because they are ALREADY
    /// on the render thread: enqueuing from here would put two hash commands in
    /// one batch, and a batch paints once -- the second label would overwrite the
    /// first and one of the two hashes would silently never be taken. Same code
    /// path as the queued one, so the two cannot drift.
    /// </summary>
    private void PaintAndHash(string label)
    {
        _hashLabel = label;
        RepaintOnce("hash", 0);
    }

    /// <summary>
    /// ⭐ THE BENCHMARK LOOP, MOVED HERE VERBATIM IN BEHAVIOUR from
    /// <c>SwapChainHost.RenderFrame</c>.
    ///
    /// ⛔ AND THIS IS THE ONLY PLACE OUTSIDE `Report` THAT READS `SB_FRAMES`.
    /// That is O2b's clause, and the reason it is a gate rather than a habit: at
    /// 3c8fddce the knob was read inside `RenderFrame`, and `RenderFrame` was
    /// what `Canvas.SizeChanged` called. First frame excluded from the mean,
    /// occlusion counted and fatal, both routes preserved -- so every S-B/S-C
    /// number on record still means what it meant.
    /// </summary>
    private bool Benchmark()
    {
        if (_swapChain is null) { LastStatus = "BENCHMARK FAILED: no swapchain"; return false; }

        var frames = int.TryParse(Environment.GetEnvironmentVariable("SB_FRAMES"), out var f) ? f : 60;
        var offscreen = OffscreenMode && _offscreen is not null;
        var paint = new List<double>();
        var copy = new List<double>();
        var present = new List<double>();
        var sw = new System.Diagnostics.Stopwatch();
        string? failure = null;
        var occluded = 0;

        for (var i = 0; i < frames && failure is null; i++)
        {
            // WHICH SURFACE RUST PAINTS is the whole difference between the two
            // routes. Everything else below is identical, deliberately, so the
            // measured delta is the copy and not the scaffolding.
            if (offscreen)
            {
                _swapChain.GetBuffer<IDXGISurface>(0, out var back);
                var backPtr = Marshal.GetComInterfaceForObject(back, typeof(IDXGISurface));
                var offPtr = Marshal.GetComInterfaceForObject(_offscreen!, typeof(IDXGISurface));
                try
                {
                    _paintTid = Environment.CurrentManagedThreadId;
                    sw.Restart();
                    var rc = JasCore.jas_paint_probe_offscreen(backPtr, offPtr, _width, _height);
                    sw.Stop();
                    copy.Add(sw.Elapsed.TotalMilliseconds);
                    if (rc != JasCore.PaintOk) { failure = $"paint+copy {JasCore.Explain(rc)}"; break; }
                }
                finally
                {
                    Marshal.Release(backPtr);
                    Marshal.Release(offPtr);
                }
            }
            else
            {
                _swapChain.GetBuffer<IDXGISurface>(0, out var target);
                var ptr = Marshal.GetComInterfaceForObject(target, typeof(IDXGISurface));
                try
                {
                    _paintTid = Environment.CurrentManagedThreadId;
                    sw.Restart();
                    var rc = JasCore.jas_paint_probe_surface(ptr, _width, _height);
                    sw.Stop();
                    paint.Add(sw.Elapsed.TotalMilliseconds);
                    if (rc != JasCore.PaintOk) { failure = $"paint {JasCore.Explain(rc)}"; break; }
                }
                finally
                {
                    Marshal.Release(ptr);
                }
            }

            _presentTid = Environment.CurrentManagedThreadId;
            sw.Restart();
            var hr = _swapChain.Present(1, default);
            sw.Stop();
            present.Add(sw.Elapsed.TotalMilliseconds);
            if (hr.Failed) { failure = $"Present 0x{hr.Value:X8}"; break; }

            // ⛔ OCCLUSION IS A SUCCESS CODE. `hr.Failed` tests the sign bit, and
            // DXGI_STATUS_OCCLUDED has it clear, so an occluded present passed
            // straight through and was counted as an ordinary frame -- while its
            // documented meaning is that THE PRESENT WAS INVISIBLE TO THE USER.
            if (hr.Value == StatusOccluded) { occluded++; }
        }

        // ⛔ AN OCCLUDED RUN IS RED, NOT A SLOW ONE. Reporting timings from
        // frames nobody saw would be reporting a measurement that did not
        // happen -- and it would look entirely plausible.
        if (failure is null && occluded > 0)
        {
            failure = $"OCCLUDED {occluded}/{present.Count} presents were INVISIBLE TO THE USER "
                    + "(DXGI_STATUS_OCCLUDED, a success code) -- these timings do not describe "
                    + "frames anyone saw; re-run with the window unobscured";
        }

        var route = offscreen ? "OFFSCREEN+copy" : "DIRECT";
        if (failure is not null)
        {
            LastStatus = $"BENCHMARK {route} FAILED at frame {paint.Count}: {failure} [{Stat("paint", paint)}]";
            return false;
        }

        // `surface=` IS A FIELD HERE AND PROSE EVERYWHERE ELSE, DELIBERATELY.
        // O2.2's band source reads this row with the same anchored field reader
        // every other row is read with; before this it scraped `([0-9]+x[0-9]+)px`
        // out of the label and got the doubly-scaled half.
        LastStatus = $"BENCHMARK frames={frames} {route} surface={SurfaceLabel()} on {Adapter} :: "
                   + $"{Stat("paint", paint)} | {Stat("paint+copy", copy)} | {Stat("present", present)} "
                   + $"{Tids()}";
        return true;
    }

    /// <summary>
    /// THE FIRST FRAME IS EXCLUDED FROM THE MEAN, not merely printed beside it.
    /// It carries device warm-up, shader compilation and one-time allocation:
    /// measured at 1092 ms on the offscreen route against a 0.71 ms minimum.
    /// Averaging that in produced a "mean" of 19.20 ms that described nothing.
    /// </summary>
    private static string Stat(string name, List<double> xs)
    {
        if (xs.Count == 0) { return $"{name} n/a"; }
        if (xs.Count == 1) { return $"{name} first={xs[0]:F2}ms (one frame only)"; }
        var rest = xs.Skip(1).ToList();
        return $"{name} first={xs[0]:F2}ms steady-mean={rest.Average():F2}ms " +
               $"min={rest.Min():F2}ms max={rest.Max():F2}ms n={rest.Count}+1";
    }

    // =======================================================================
    // THE SCENES — dispatched HERE, on the render thread, because every one of
    // them calls the core (BL2).
    // =======================================================================

    private void ApplyScene(string scene)
    {
        // THE COMPLETION IS POSTED ON EVERY PATH, INCLUDING THE REFUSALS. A
        // notification that only fires on success is a notification the window
        // waits for forever after a bad SB_SVG -- and the run would look hung
        // rather than refused.
        //
        // ⚠️ TWO SCENES POST IT THEMSELVES, in opposite directions, and both say
        // so by setting `_scenePostsItsOwnCompletion`:
        //   * `stall` posts it EARLY, BEFORE the render thread sleeps -- O3's
        //     resize has to be posted DURING the stall, and the window cannot
        //     post it until it has been told the scene is up.
        //   * `pointer` and `retained` waiting for a real hand post it LATE,
        //     when the gesture closes or the wait is refused by name -- the
        //     resize round trip must not start before the mutation it is
        //     supposed to carry across.
        // Every one of those paths ends in exactly one post, and the hand's is
        // bounded by SB_POINTER_WAIT_MS, so no path can leave the window
        // waiting forever.
        _scenePostsItsOwnCompletion = false;
        try { ApplySceneInner(scene); }
        finally
        {
            if (!_scenePostsItsOwnCompletion)
            {
                PostToUi(() => SceneCompleted?.Invoke());
            }
        }
    }

    private void ApplySceneInner(string scene)
    {
        bool ok;
        try
        {
            // ⭐ AN EMPTY SB_SCENE RESOLVES TO `benchmark` IN A BUILD TREE (and to
            // `app` in an installed layout) BEFORE IT ARRIVES HERE
            // (`MainWindow.EffectiveScene`), so every historical invocation -- including the
            // committed 4K sweep, which never set the knob -- keeps meaning what
            // it meant. The sweep now sets it explicitly so its receipts say
            // what they ran.
            if (string.Equals(scene, "benchmark", StringComparison.OrdinalIgnoreCase))
            {
                ok = Benchmark();
            }
            else if (string.Equals(scene, "goldens", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderGoldens();
            }
            else if (string.Equals(scene, "document", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderDocumentControl();
            }
            else if (string.Equals(scene, "selection-marquee", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderSelection();
            }
            else if (string.Equals(scene, "retained", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderRetained();
            }
            else if (string.Equals(scene, "stall", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderStall();
            }
            else if (string.Equals(scene, "pointer", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderPointer();
            }
            else if (string.Equals(scene, "stay", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderStay();
            }
            else if (string.Equals(scene, "abi", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderAbiProbe();
            }
            else if (string.Equals(scene, "app", StringComparison.OrdinalIgnoreCase))
            {
                ok = RenderApp();
            }
            else if (string.Equals(scene, "selection", StringComparison.OrdinalIgnoreCase))
            {
                // ⛔ THE OLD NAME IS REFUSED, POINTING AT THE NEW ONE, AND THAT
                // IS THE WHOLE VALUE OF THE RENAME. `selection` drives a MARQUEE
                // that moves nothing and selects N (FREEZE §1.4 / A4); it is a
                // control, not O4's positive arm. If the old spelling silently
                // ran the new scene, every invocation written before the rename
                // would keep working and nobody would ever find out which arm
                // their receipt came from.
                LastStatus = "SB_SCENE='selection' is RENAMED 'selection-marquee'. It is a "
                           + "CONTROL: its gesture is synthetic (pointer=SYNTHETIC), it moves "
                           + "nothing, and it proves nothing about the pointer seam. For a "
                           + "real gesture use SB_SCENE=pointer; for the seam's positive "
                           + "control use SB_SYNTH_DRAG on 'pointer' or 'retained'";
                _report($"RUSTFAIL {LastStatus} {Tids()}");
                return;
            }
            else
            {
                // An UNRECOGNISED value is refused BY NAME rather than falling
                // back to the probe. A run asked for goldens that quietly drew a
                // square would report RUSTOK over the wrong workload.
                LastStatus = $"SB_SCENE='{scene}' is not recognised; use 'benchmark', "
                           + "'goldens', 'document', 'retained', 'stall', 'pointer', "
                           + "'stay', 'abi', 'app' or 'selection-marquee'";
                _report($"RUSTFAIL {LastStatus} {Tids()}");
                return;
            }
        }
        catch (Exception ex)
        {
            LastStatus = $"{ex.GetType().Name}: {ex.Message}";
            _report($"RUSTFAIL scene '{scene}' threw {LastStatus} {Tids()}");
            return;
        }

        _report(ok ? $"RUSTOK {LastStatus}" : $"RUSTFAIL {LastStatus}");
    }

    /// <summary>
    /// ⭐ PAINT THE GOLDENS, not the probe. The recorded corpus, walked through
    /// the real <c>Direct2DPainter</c> onto the back buffer this window presents.
    ///
    /// ⛔ A REFUSAL IS NOT A FAILURE HERE. The core REFUSES a scene it cannot
    /// fully draw (<c>PaintSceneIncomplete</c>) rather than presenting
    /// artwork-missing pixels; two goldens land there by design. So an incomplete
    /// is TALLIED and anything else is a hard stop -- and the EXPECTED TALLY is
    /// not written down on this side, because that would make the shell a second
    /// source of truth about the corpus.
    /// </summary>
    private bool RenderGoldens()
    {
        if (_swapChain is null) { LastStatus = "GOLDENS FAILED: no swapchain"; return false; }

        var n = (nuint)JasCore.jas_corpus_len();
        if (n == 0)
        {
            LastStatus = "GOLDENS FAILED: the core reports an EMPTY corpus";
            return false;
        }

        var hold = SceneHold();

        // THE FINAL FRAME IS CHOSEN, NOT INHERITED FROM THE LOOP ORDER. A
        // screenshot is only evidence if it is deterministic.
        var finalName = Environment.GetEnvironmentVariable("SB_SCENE_FINAL") ?? "ref_shapes.json";

        var painted = new List<string>();
        var refused = new List<string>();
        string? failure = null;
        nuint finalIndex = 0;
        var haveFinal = false;

        for (nuint i = 0; i < n && failure is null; i++)
        {
            var (name, sceneBytes, len) = JasCore.Golden(i);
            if (name == finalName) { finalIndex = i; haveFinal = true; }

            var rc = PaintOnce(sceneBytes, len, hold, ref failure);
            if (failure is not null) { break; }

            if (rc == JasCore.PaintOk) { painted.Add(name); }
            else if (rc == JasCore.PaintSceneIncomplete) { refused.Add(name); }
            else
            {
                failure = $"{name}: {JasCore.Explain(rc)}";
            }
        }

        if (failure is null && !haveFinal)
        {
            failure = $"SB_SCENE_FINAL='{finalName}' is not in the corpus; the "
                    + $"corpus holds: {string.Join(", ", painted.Concat(refused))}";
        }

        if (failure is null)
        {
            var (name, sceneBytes, len) = JasCore.Golden(finalIndex);
            var rc = PaintOnce(sceneBytes, len, hold, ref failure);
            if (failure is null && rc != JasCore.PaintOk)
            {
                failure = $"final frame {name}: {JasCore.Explain(rc)}";
            }
        }

        if (failure is not null)
        {
            LastStatus = $"GOLDENS FAILED after {painted.Count} painted: {failure}";
            return false;
        }

        LastStatus =
            $"GOLDENS {painted.Count}/{n} painted through {SurfaceLabel()} on {Adapter}; " +
            $"{refused.Count} refused as INCOMPLETE (declared gap): " +
            $"{(refused.Count == 0 ? "none" : string.Join(", ", refused))}; " +
            $"final={finalName} {Tids()}";
        return true;
    }

    /// <summary>
    /// ⭐ O1's GOLDEN CONTROL, AND IT KEEPS ITS OWN ENGINE ON PURPOSE.
    ///
    /// This is the one-shot path as it stood at 3c8fddce (`SwapChainHost.cs:731`
    /// created an engine and `:793` freed it), moved onto the render thread and
    /// kept BY NAME as a control. O1(iii) asks whether the retained canvas paints
    /// the same pixels as a fresh engine painting the same SVG at the same
    /// observed surface: that comparison needs an arm that really does create and
    /// free an engine per call, so this arm is not a leftover -- deleting it
    /// would delete the control and leave O1 carrying self-equality, which is
    /// exactly what §4 records v1 doing.
    ///
    /// ⛔ SO ITS `engines-created` READS 2, NOT 1, and that is correct for THIS
    /// scene: the retained engine from Attach plus this one. O1's identity clause
    /// is asserted on the `retained` scene, not here.
    ///
    /// ⭐ AND `engines-freed` READS 1 BECAUSE THE FREE IS ORDERED BEFORE THE
    /// COUNTERS READ -- a repair folded in from flask's measurement of the
    /// merged shell on kenai, where the row read `2 / 0`. Nothing leaked: the
    /// free lived in the `finally`, so it ran AFTER the row was composed, and
    /// the row was a true statement about a moment that was one call too early.
    /// The count is therefore read AFTER this control's own `jas_engine_free`,
    /// and the `finally` stays as a GUARD that frees only a handle still held
    /// (the refusal paths above never reach the explicit free). An ordering
    /// fact reported as a count is exactly the shape a reader cannot tell from
    /// a leak, which is why it is fixed rather than annotated.
    /// </summary>
    private bool RenderDocumentControl()
    {
        if (_swapChain is null) { LastStatus = "DOCUMENT FAILED: no swapchain"; return false; }

        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (string.IsNullOrWhiteSpace(svgPath))
        {
            LastStatus = "DOCUMENT NOT RUN: SB_SCENE=document requires SB_SVG=<path to an .svg>";
            return false;
        }

        byte[] bytes;
        try
        {
            // ⛔ BYTES, UNDECODED. `ReadAllText` would substitute U+FFFD for any
            // byte the active code page cannot map, and the core would parse the
            // SUBSTITUTION and report success on a document that is not the file.
            bytes = System.IO.File.ReadAllBytes(svgPath);
        }
        catch (Exception ex)
        {
            LastStatus = $"DOCUMENT FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
            return false;
        }

        var engine = JasCore.jas_engine_new();
        if (engine == IntPtr.Zero)
        {
            LastStatus = "DOCUMENT FAILED: the core would not create a session";
            return false;
        }
        try
        {
            var lrc = JasCore.jas_load_svg(engine, bytes, (nuint)bytes.Length);
            if (lrc != JasCore.PaintOk)
            {
                LastStatus = $"DOCUMENT FAILED to open '{System.IO.Path.GetFileName(svgPath)}': "
                           + JasCore.Explain(lrc);
                return false;
            }

            var hold = SceneHold();
            string? failure = null;
            var rc = JasCore.PaintOk;
            string? hash = null;
            for (var f = 0; f < hold; f++)
            {
                _swapChain.GetBuffer<IDXGISurface>(0, out var back);
                var ptr = Marshal.GetComInterfaceForObject(back, typeof(IDXGISurface));
                try
                {
                    _paintTid = Environment.CurrentManagedThreadId;
                    rc = JasCore.jas_paint_document(engine, ptr, _width, _height);
                }
                finally
                {
                    Marshal.Release(ptr);
                }
                if (rc != JasCore.PaintOk) { break; }

                // The hash of the LAST painted frame, taken BEFORE its Present.
                if (f == hold - 1) { hash = BackBufferSha256(out _); }

                _presentTid = Environment.CurrentManagedThreadId;
                var hr = _swapChain.Present(1, default);
                if (hr.Failed) { failure = $"Present 0x{hr.Value:X8}"; break; }
            }

            if (rc != JasCore.PaintOk)
            {
                LastStatus = $"DOCUMENT REFUSED '{System.IO.Path.GetFileName(svgPath)}': "
                           + JasCore.Explain(rc);
                return false;
            }
            if (failure is not null)
            {
                LastStatus = $"DOCUMENT FAILED presenting: {failure}";
                return false;
            }

            // ⛔ FREE FIRST, THEN COUNT. `jas_engine_free` is a recorded
            // crossing, so a row composed before it reports the state one call
            // ago -- `engines-freed=0` about an engine this scene is about to
            // free. The handle is nulled so the `finally` below frees nothing
            // twice.
            JasCore.jas_engine_free(engine);
            engine = IntPtr.Zero;

            var (created, freed) = EngineCounters();
            LastStatus = $"DOCUMENT '{System.IO.Path.GetFileName(svgPath)}' "
                       + $"({bytes.Length} bytes) painted LIVE through {SurfaceLabel()} on {Adapter} "
                       + $"surface={_width}x{_height} hash={hash ?? "n/a"} "
                       + $"engines-created={created} engines-freed={freed} "
                       + $"loads(shell)={_loadsShell} pointer=NONE {Tids()}";
            return true;
        }
        finally
        {
            // A GUARD, not the primary free. The success path frees above, in
            // order, and nulls the handle; this catches every refusal and throw
            // between the create and that point -- a session leaked per frame is
            // a leak nobody notices until a long run.
            if (engine != IntPtr.Zero)
            {
                JasCore.jas_engine_free(engine);
                engine = IntPtr.Zero;
            }
        }
    }

    /// <summary>
    /// The RETAINED selection scene: load into the HELD engine, drive the
    /// synthesised marquee through the C ABI, present the frame WITH THE OVERLAY.
    ///
    /// ⚠️ ITS GESTURE IS SYNTHETIC AND IT SAYS SO (`pointer=SYNTHETIC`). The
    /// marquee at `SwapChainHost.cs:858-893` moved nothing and selected N; it
    /// cannot be O4's positive control and is not offered as one. What is new
    /// here is only that the engine it drives is the RETAINED one, so the
    /// document survives the scene.
    /// </summary>
    private bool RenderSelection()
    {
        if (_swapChain is null || _engine == IntPtr.Zero) { LastStatus = "SELECTION FAILED: no swapchain"; return false; }

        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (string.IsNullOrWhiteSpace(svgPath))
        {
            LastStatus = "SELECTION NOT RUN: SB_SCENE=selection-marquee requires SB_SVG=<path to an .svg>";
            return false;
        }

        byte[] bytes;
        try { bytes = System.IO.File.ReadAllBytes(svgPath); }
        catch (Exception ex)
        {
            LastStatus = $"SELECTION FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
            return false;
        }

        // THROUGH COAT 1's OWN LOAD PATH, not a second copy of it. The scene and
        // the queue command reach `jas_load_svg` by the same route, so
        // `loads(shell)` counts every load once and there is no second place for
        // the held engine's document to be replaced.
        if (!ApplyLoad(new LoadCmd { Svg = bytes, Label = System.IO.Path.GetFileName(svgPath) }))
        {
            // ⛔ THE SCENE'S NAME GOES ON THE FAILURE ROW, PREFIXED ONTO
            // `ApplyLoad`'s cause rather than over it. `ApplySceneInner`
            // writes `RUSTFAIL {LastStatus}` and the harness waits PER
            // SCENE, so a bare `LOAD FAILED '<f>': <reason>` is a row no
            // wait can match: the scene refused in milliseconds and was
            // waited out for its full timeout, then reported as a hang.
            // Censused 2026-09-09: FIVE scene methods had this branch and
            // every one of them already labelled its UNREADABLE-FILE
            // catch two lines above -- the half that was right is what
            // stopped anyone looking at the half that was not.
            LastStatus = $"SELECTION FAILED: {LastStatus}";
            return false;
        }
        ApplyDump("sb-doc-before.json");

        double x0 = _width * 0.06, y0 = _height * 0.06;
        double x1 = _width * 0.94, y1 = _height * 0.94;
        JasCore.jas_pointer_event(_engine, JasCore.PointerPress, x0, y0, 0);
        JasCore.jas_pointer_event(_engine, JasCore.PointerMove,
            (x0 + x1) / 2, (y0 + y1) / 2, JasCore.ModDragging);
        JasCore.jas_pointer_event(_engine, JasCore.PointerMove, x1, y1, JasCore.ModDragging);

        var hold = SceneHold();
        string? failure = null;
        var rc = JasCore.PaintOk;
        for (var f = 0; f < hold; f++)
        {
            _swapChain.GetBuffer<IDXGISurface>(0, out var back);
            var ptr = Marshal.GetComInterfaceForObject(back, typeof(IDXGISurface));
            try
            {
                _paintTid = Environment.CurrentManagedThreadId;
                rc = JasCore.jas_paint_frame(_engine, ptr, _width, _height);
            }
            finally { Marshal.Release(ptr); }
            if (rc != JasCore.PaintOk) { break; }
            _presentTid = Environment.CurrentManagedThreadId;
            var hr = _swapChain.Present(1, default);
            if (hr.Failed) { failure = $"Present 0x{hr.Value:X8}"; break; }
        }

        if (rc != JasCore.PaintOk)
        {
            LastStatus = $"SELECTION REFUSED '{System.IO.Path.GetFileName(svgPath)}': "
                       + JasCore.Explain(rc);
            return false;
        }
        if (failure is not null)
        {
            LastStatus = $"SELECTION FAILED presenting: {failure}";
            return false;
        }

        JasCore.jas_pointer_event(_engine, JasCore.PointerRelease, x1, y1, 0);
        ApplyDump("sb-doc-after.json");
        var n = JasCore.jas_selection_len(_engine);
        if (n == nuint.MaxValue)
        {
            LastStatus = "SELECTION FAILED: the core reported no session";
            return false;
        }
        // ⛔ SELECTING NOTHING IS A FAILURE HERE, not a quiet success. A marquee
        // over the whole document that selects zero elements means the pointer
        // never reached the tool, and the picture would look identical either way.
        if (n == 0)
        {
            LastStatus = "SELECTION FAILED: the gesture crossed but selected 0 elements";
            return false;
        }

        LastStatus = $"SELECTION '{System.IO.Path.GetFileName(svgPath)}' -- pointer=SYNTHETIC drove "
                   + $"tool 0 through the C ABI at scale {_scaleX:0.##}: {n} element(s) selected, "
                   + $"marquee overlay presented through {SurfaceLabel()} on {Adapter} "
                   + $"loads(shell)={_loadsShell} {Tids()}";
        return true;
    }

    // =======================================================================
    // N3 — THE SCENES THE FREEZE'S OBSERVABLES ARE MEASURED THROUGH
    //
    // ⚠️ NOTHING IN THIS SECTION IS A MEASUREMENT. Every method here EMITS the
    // rows an oracle reads; not one of them asserts, and not one of them has
    // been run -- the shell does not compile on the machine this was written on.
    // The assertions are the harness's (N4) and the numbers are flask's.
    // =======================================================================

    /// <summary>
    /// The SVGs whose hashes are CALIBRATED, by name.
    ///
    /// ⛔ AN UNCALIBRATED SVG IS REFUSED, NOT TOLERATED (FREEZE O1's negative
    /// control). O1 compares hashes with NO TOLERANCE, and it can do that only
    /// because the frame is deterministic for the scene that runs: `Clear` runs
    /// every frame, nothing in the paint path reads a clock or a random source,
    /// MSAA is impossible under the flip model. "Deterministic" is a property of
    /// a PARTICULAR document at a PARTICULAR surface, though, and nobody has
    /// checked it for an arbitrary one -- so the scene refuses by name rather
    /// than producing a hash whose stability is an assumption. The refusal reads
    /// `NOT RUN`, because a run that did not happen is not a run that failed.
    ///
    /// One name, and it is the one the reference renderer has been using:
    /// `complex_document.svg` (819 bytes; two layers, a rounded rect, a circle,
    /// a line in a half-opaque group, and one text element).
    /// </summary>
    private static readonly string[] CalibratedSvgs = { "complex_document.svg" };

    /// <summary>
    /// ⭐ O1's SUBJECT: the RETAINED document, across a resize round trip.
    ///
    /// Load into the HELD engine (never a new one), hash it, MUTATE it with an
    /// operation that is not on disk, hash it again, and then let
    /// `SB_RESIZE=1000x600,original` walk the surface away and back with a hash
    /// at each stop. What the harness asserts on those rows is O1's, not this
    /// method's; what this method owes is that each row is of the frame its
    /// label names.
    ///
    /// ⚖️ FOUR HASH ROWS, NOT THREE, AND THAT IS A DECISION TAKEN WITHOUT AN
    /// OPERATOR. The freeze asks O1 for both `hash(A) == hash(D)` -- the same
    /// SVG through the fresh-engine `document` control -- and `H0 == H2`, the
    /// round trip. Those cannot be the same hash: the mutation lands between
    /// them, so a hash that survives the round trip is a hash of a document the
    /// control never painted. So the pre-mutation frame and the post-mutation
    /// frame are BOTH hashed and BOTH labelled:
    ///
    ///   `A`      after Load, before the mutation  -> the arm `hash(A) == hash(D)` reads
    ///   `A-MUT`  after the mutation, same surface -> the round trip's H0
    ///   `H1`     at the away size                 -> H1 != H0
    ///   `A'`     back at `original`               -> H2, and H2 == A-MUT is retention
    ///
    /// `A != A-MUT` is the mutation's own pixel witness, which the freeze's
    /// three-hash spelling could not carry either.
    /// </summary>
    private bool RenderRetained()
    {
        if (_swapChain is null || _engine == IntPtr.Zero)
        {
            LastStatus = "RETAINED FAILED: no swapchain";
            return false;
        }

        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (string.IsNullOrWhiteSpace(svgPath))
        {
            LastStatus = "RETAINED NOT RUN: SB_SCENE=retained requires SB_SVG=<path to an .svg>";
            return false;
        }

        var name = System.IO.Path.GetFileName(svgPath);
        var calibrated = false;
        foreach (var known in CalibratedSvgs)
        {
            if (string.Equals(name, known, StringComparison.OrdinalIgnoreCase)) { calibrated = true; }
        }
        if (!calibrated)
        {
            LastStatus = $"RETAINED NOT RUN: uncalibrated SVG '{name}' -- O1 compares hashes with no "
                       + $"tolerance and only these are calibrated: {string.Join(", ", CalibratedSvgs)}";
            return false;
        }

        byte[] bytes;
        try { bytes = System.IO.File.ReadAllBytes(svgPath); }
        catch (Exception ex)
        {
            LastStatus = $"RETAINED FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
            return false;
        }

        // THROUGH COAT 1's OWN LOAD PATH. `jas_load_svg` on the engine `Attach`
        // created; no engine is made here and none is freed, which is what
        // `engines-created=1 engines-freed=0` on the rows below is a witness to.
        if (!ApplyLoad(new LoadCmd { Svg = bytes, Label = name }))
        {
            // See RenderSelection: the scene's name is what makes this row
            // reachable by a wait. `retained` waits on the A' hash row, so this
            // label does not by itself end that wait early -- it makes the
            // timeout's log say which scene died and why.
            LastStatus = $"RETAINED FAILED: {LastStatus}";
            return false;
        }
        ApplyDump("sb-doc-before.json");
        PaintAndHash("A");

        var synth = Environment.GetEnvironmentVariable("SB_SYNTH_DRAG");
        if (string.IsNullOrWhiteSpace(synth))
        {
            // NO SYNTH: WAIT FOR THE REAL HAND, and hold the resize walk until
            // it lands. Starting the round trip now would carry an unmutated
            // document across it and the receipt would still say `retained`.
            //
            // ⚠️ BUT THE WAIT ENDING IS NOT THE SCENE ENDING. A refused hand
            // used to stop the scene dead, and the RETENTION claim -- which
            // needs no gesture at all -- went unmeasured with it. Both exits now
            // lead to `CompleteRetainedWithoutGesture`, which marks the mutation
            // clause NOT RUN and lets the round trip run.
            // ⛔ THE CALLEE OWNS THE STATUS AND DOES NOT KNOW THE SCENE.
            // `TryHandWaitMs` sets a status naming the KNOB it refused (SB_POINTER_WAIT_MS),
            // which is the right thing for it to say and says nothing a wait
            // can match: the two waits inside a run end on `RUSTFAIL RETAINED `.
            // Prefixing at the call site is the shape this file already uses
            // for every other callee-owned refusal in these methods.
            if (!TryHandWaitMs(out var waitMs))
            {
                LastStatus = $"RETAINED FAILED: {LastStatus}";
                return false;
            }
            if (waitMs == 0)
            {
                CompleteRetainedWithoutGesture("SB_POINTER_WAIT_MS=0 declined the wait");
                LastStatus = $"RETAINED '{name}' ({bytes.Length} bytes) in the HELD engine; "
                           + $"NO GESTURE (the wait was declined) so mutation=NONE and A-MUT "
                           + $"equals A by construction; the SB_RESIZE walk hashes the rest "
                           + $"loads(shell)={_loadsShell} {Tids()}";
                return true;
            }
            ArmHandWait("retained", waitMs);
            LastStatus = $"RETAINED '{name}' ({bytes.Length} bytes) loaded into the HELD engine; "
                       + $"hashed as A; WAITING for a real gesture (up to {_handWaitMs}ms) before "
                       + $"the resize round trip. surface={_width}x{_height} {Tids()}";
            return true;
        }

        // ⛔ THE CALLEE OWNS THE STATUS AND DOES NOT KNOW THE SCENE.
        // `SyntheticDrag` sets a status naming the KNOB it refused (SB_SYNTH_DRAG),
        // which is the right thing for it to say and says nothing a wait
        // can match: the two waits inside a run end on `RUSTFAIL RETAINED `.
        // Prefixing at the call site is the shape this file already uses
        // for every other callee-owned refusal in these methods.
        if (!SyntheticDrag(synth, "retained"))
        {
            LastStatus = $"RETAINED FAILED: {LastStatus}";
            return false;
        }
        _mutation = "SYNTHETIC";
        PaintAndHash("A-MUT");
        ApplyDump("sb-doc-after.json");

        LastStatus = $"RETAINED '{name}' ({bytes.Length} bytes) in the HELD engine; "
                   + $"pointer=SYNTHETIC mutated it; hashed A and A-MUT at "
                   + $"surface={_width}x{_height}; the SB_RESIZE walk hashes the rest "
                   + $"loads(shell)={_loadsShell} {Tids()}";
        return true;
    }

    /// <summary>
    /// ⭐ O3's SUBJECT: a deliberate sleep INSIDE one repaint on the render
    /// thread, and the two controls beside it.
    ///
    /// `SB_RENDER_STALL_MS` is the arm: the render thread sleeps inside a
    /// repaint, a resize posted DURING that sleep piles up in the queue, and the
    /// drain after it applies the LATEST size in exactly one frame. `Responding`
    /// stays True throughout, because the UI thread is not the one sleeping --
    /// that is the coat-3 claim, and it is why `Responding` is a LIVENESS
    /// control and never a residency proof.
    ///
    /// `SB_UI_STALL_MS` is the oracle-liveness control: it sleeps the XAML
    /// thread instead, so `Responding` must read False. Without it a True is
    /// unfalsifiable -- an oracle that cannot say False says nothing when it
    /// says True.
    ///
    /// ⛔ THE COMPLETION IS POSTED BEFORE THE SLEEP. The window drives
    /// `SB_RESIZE` off the scene's completion, so a completion posted after the
    /// stall would put the resize AFTER the stall it is supposed to arrive
    /// during, and the row would read `resize-during-stall=none` on a run that
    /// did everything right.
    /// </summary>
    private bool RenderStall()
    {
        if (_swapChain is null || _engine == IntPtr.Zero)
        {
            LastStatus = "STALL FAILED: no swapchain";
            return false;
        }

        var renderMs = ParseMs(Environment.GetEnvironmentVariable("SB_RENDER_STALL_MS"));
        _uiStallMs = ParseMs(Environment.GetEnvironmentVariable("SB_UI_STALL_MS"));
        if (renderMs <= 0 && _uiStallMs <= 0)
        {
            LastStatus = "STALL NOT RUN: SB_SCENE=stall needs SB_RENDER_STALL_MS or SB_UI_STALL_MS (a positive "
                       + "number of milliseconds); a stall scene that stalls for zero is a "
                       + "scene that measures nothing";
            return false;
        }

        // A document if one was named, so the stalled frame is a picture and not
        // an empty canvas. Optional: O3 is about threads, not about pixels.
        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (!string.IsNullOrWhiteSpace(svgPath))
        {
            try
            {
                var bytes = System.IO.File.ReadAllBytes(svgPath);
                if (!ApplyLoad(new LoadCmd { Svg = bytes, Label = System.IO.Path.GetFileName(svgPath) }))
                {
                    // See RenderSelection.
                    LastStatus = $"STALL FAILED: {LastStatus}";
                    return false;
                }
            }
            catch (Exception ex)
            {
                LastStatus = $"STALL FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
                return false;
            }
        }

        _report($"STALL ARMED render-stall={renderMs}ms ui-stall={_uiStallMs}ms "
              + $"surface={_width}x{_height} {Tids()}");

        // The window may now drive its SB_RESIZE list: the sleep has not started.
        _scenePostsItsOwnCompletion = true;
        PostToUi(() => SceneCompleted?.Invoke());

        if (_uiStallMs > 0)
        {
            // ⛔ THE CONTINUATION IS PART OF THE CONTROL. `Thread.Sleep` on the
            // XAML thread is the whole arm; what was missing is that NOTHING
            // followed it. The row O3 reads is written by the post-stall drain,
            // and with only this knob set that drain was never armed -- the
            // harness waited 140 s for a row the shell had no path to write. So
            // the sleep's own continuation, on the thread that slept, tells the
            // render thread the stall is over and hands it the tid that slept.
            var ms = _uiStallMs;
            var renderArmOwnsTheRow = renderMs > 0;
            PostToUi(() =>
            {
                var tid = Environment.CurrentManagedThreadId;
                Thread.Sleep(ms);
                // WITH BOTH KNOBS SET THE RENDER ARM OWNS THE ROW, and it has
                // already armed the latch from inside its own repaint. A second
                // arming would write a second `STALL` row whose `stall-tid`
                // named the OTHER thread -- two rows, one stall, disagreeing
                // about which arm was the subject.
                if (renderArmOwnsTheRow) { return; }
                _queue.Add(new UiStallDoneCmd { Ms = ms, Tid = tid });
            });
        }

        if (renderMs > 0)
        {
            _stallMs = renderMs;
            RepaintOnce("stall", 0);
        }

        // ⚠️ THE STATUS NAMES THE ARM THAT ACTUALLY SLEPT, AND NEVER CLAIMS A
        // SLEEP THAT HAS NOT HAPPENED. This method returns while the UI arm's
        // sleep is still ahead of it (the sleep is POSTED), so the UI-only arm's
        // status says ARMED here and is replaced by `UI-STALL DONE` from the
        // sleep's continuation. The render arm's sleep is over by this line,
        // because `RepaintOnce` performed it inline on this thread.
        LastStatus = renderMs > 0
            ? $"STALL render-stall={renderMs}ms ui-stall={_uiStallMs}ms slept on the "
            + $"RENDER thread; the STALL row carries what the post-stall drain applied "
            + $"{Tids()}"
            : $"STALL ARMED render-stall=0ms ui-stall={_uiStallMs}ms; the XAML thread is "
            + $"sleeping NOW and the STALL row follows its continuation, not this line "
            + $"{Tids()}";
        return true;
    }

    /// <summary>
    /// ⭐ O4's SUBJECT: load a document, dump it, and WAIT FOR A REAL HAND.
    ///
    /// ⛔ THE WAIT IS A LATCH, NOT A SLEEP, and that is not a style choice: the
    /// hand's events arrive as queue commands, and this method runs on the
    /// thread that drains that queue. A scene that slept here would be waiting
    /// for events only it can deliver. So it arms a deadline, returns, and the
    /// gesture's own `Release` -- through the WinUI handlers, counted nowhere
    /// else -- writes the `POINTER REAL` row and the after-dump.
    ///
    /// ⛔ AND A TIMEOUT IS `NOT RUN`, NEVER A SYNTHETIC RECEIPT WEARING `REAL`
    /// (FREEZE §5 stop 4). `SB_SYNTH_DRAG` on this scene is its CONTROL and says
    /// `pointer=SYNTHETIC` on its own row; the two can never be confused,
    /// because the REAL counters can only be incremented inside the handlers.
    /// </summary>
    private bool RenderPointer()
    {
        if (_swapChain is null || _engine == IntPtr.Zero)
        {
            LastStatus = "POINTER FAILED: no swapchain";
            return false;
        }

        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (string.IsNullOrWhiteSpace(svgPath))
        {
            LastStatus = "POINTER NOT RUN: SB_SCENE=pointer requires SB_SVG=<path to an .svg>";
            return false;
        }

        byte[] bytes;
        try { bytes = System.IO.File.ReadAllBytes(svgPath); }
        catch (Exception ex)
        {
            LastStatus = $"POINTER FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
            return false;
        }

        var name = System.IO.Path.GetFileName(svgPath);
        if (!ApplyLoad(new LoadCmd { Svg = bytes, Label = name }))
        {
            // See RenderSelection.
            LastStatus = $"POINTER FAILED: {LastStatus}";
            return false;
        }
        ApplyDump("sb-doc-before.json");
        RepaintOnce("load", 0);

        var synth = Environment.GetEnvironmentVariable("SB_SYNTH_DRAG");
        if (!string.IsNullOrWhiteSpace(synth))
        {
            // ⛔ THE CALLEE OWNS THE STATUS AND DOES NOT KNOW THE SCENE.
            // `SyntheticDrag` sets a status naming the KNOB it refused (SB_SYNTH_DRAG),
            // which is the right thing for it to say and says nothing a wait
            // can match: the two waits inside a run end on `RUSTFAIL POINTER `.
            // Prefixing at the call site is the shape this file already uses
            // for every other callee-owned refusal in these methods.
            if (!SyntheticDrag(synth, "pointer"))
            {
                LastStatus = $"POINTER FAILED: {LastStatus}";
                return false;
            }
            ApplyDump("sb-doc-after.json");
            LastStatus = $"POINTER '{name}' pointer=SYNTHETIC (the CONTROL arm; the hand was "
                       + $"not asked for) surface={_width}x{_height} {Tids()}";
            return true;
        }

        // ⛔ THE CALLEE OWNS THE STATUS AND DOES NOT KNOW THE SCENE.
        // `TryHandWaitMs` sets a status naming the KNOB it refused (SB_POINTER_WAIT_MS),
        // which is the right thing for it to say and says nothing a wait
        // can match: the two waits inside a run end on `RUSTFAIL POINTER `.
        // Prefixing at the call site is the shape this file already uses
        // for every other callee-owned refusal in these methods.
        if (!TryHandWaitMs(out var waitMs))
        {
            LastStatus = $"POINTER FAILED: {LastStatus}";
            return false;
        }
        if (waitMs == 0)
        {
            // The wait was DECLINED, which is a different fact from a wait that
            // expired, and it is written as one. `pointer` has nothing to
            // proceed to -- the gesture IS the scene -- so it completes here.
            LastStatus = "NOT RUN: hand refused (SB_POINTER_WAIT_MS=0 declined the wait; no "
                       + "gesture was ever waited for)";
            _report($"{LastStatus} scene=pointer surface={_width}x{_height} {Tids()}");
            return true;
        }
        ArmHandWait("pointer", waitMs);
        LastStatus = $"POINTER '{name}' ({bytes.Length} bytes) loaded; WAITING for a real "
                   + $"gesture (up to {_handWaitMs}ms). A timeout is NOT RUN, never a "
                   + $"synthetic receipt labelled REAL. surface={_width}x{_height} {Tids()}";
        return true;
    }

    /// <summary>
    /// ⭐ O5's SUBJECT (F-2): paint once, announce the PID, and STAY.
    ///
    /// The scene does not run to completion in the sense the others do and it
    /// never exits: it paints one frame, writes a row carrying `pid=`, and
    /// leaves the app pumping until something kills it BY PID. `sitting.ps1
    /// -Stay/-Stop` is the harness's (N4); this is the row it reads, and the row
    /// is also the window's title, because a title is a channel session 0 can
    /// read when a log file is not yet flushed.
    ///
    /// ⚠️ The PID is the row's POINT: `verify_window.ps1`'s old teardown killed
    /// by NAME, which would kill a live `-Stay` belonging to someone else. A
    /// name is not an identity.
    /// </summary>
    private bool RenderStay()
    {
        if (_swapChain is null || _engine == IntPtr.Zero)
        {
            // ⛔ LABELLED, AND `stay`'s TABLE ENTRY NOW CARRIES `RUSTFAIL STAY `
            // TO READ IT. A bare "no swapchain" produced a row no wait could
            // match, so the fastest possible refusal was reported as a 120 s
            // timeout -- which reads as a hung app instead of a refused one.
            LastStatus = "STAY FAILED: no swapchain";
            return false;
        }

        var svgPath = Environment.GetEnvironmentVariable("SB_SVG");
        if (!string.IsNullOrWhiteSpace(svgPath))
        {
            try
            {
                var bytes = System.IO.File.ReadAllBytes(svgPath);
                if (!ApplyLoad(new LoadCmd { Svg = bytes, Label = System.IO.Path.GetFileName(svgPath) }))
                {
                    // See RenderSelection.
                    LastStatus = $"STAY FAILED: {LastStatus}";
                    return false;
                }
            }
            catch (Exception ex)
            {
                LastStatus = $"STAY FAILED: cannot read '{svgPath}': {ex.GetType().Name}";
                return false;
            }
        }

        RepaintOnce("stay", 0);

        var pid = Environment.ProcessId;
        LastStatus = $"STAY pid={pid} surface={_width}x{_height} — run-and-stay: this scene "
                   + $"does NOT complete and does NOT exit; stop it by PID {Tids()}";
        return true;
    }

    /// <summary>
    /// ⭐ THE APP ENTRY — what a person double-clicks. Wave 1's whole point.
    ///
    /// ⛔ IT DOES NOT COMPLETE AND IT DOES NOT EXIT, like `stay`. Every other
    /// scene is a MEASUREMENT that ends; this one is an application. A scene
    /// that posted `SceneCompleted` here would tear down a window a person is
    /// using.
    ///
    /// ⚖️ WHY `SB_SCENE` UNSET STILL MEANS `benchmark` (§3.3): every historical
    /// invocation — including the committed 4K sweep, which sets no knob — keeps
    /// its meaning. **The app a person launches is not the app the harness
    /// launches**, and that is a stated cost of not breaking the harness
    /// contract, not an oversight. Wave 2 re-opens it once panels make `app` the
    /// only sensible default.
    ///
    /// It opens `SB_SVG` if one is set, so the harness can drive it against a
    /// pinned fixture; with nothing set it starts on an EMPTY document, which is
    /// the state a person actually meets.
    /// </summary>
    private bool RenderApp()
    {
        if (_swapChain is null || _engine == IntPtr.Zero)
        {
            LastStatus = "APP FAILED: no swapchain";
            return false;
        }

        // ⛔ THE PICKER'S FALLBACK, AND IT IS §7 STOP 2's NAMED ONE. WinAppSDK
        // pickers need a window handle and, unpackaged, an initialisation call
        // — unmeasured on the box. `SB_OPEN_PATH` drives the SAME code path so
        // P1 can be measured through the fallback with the picker recorded NOT
        // RUN. ⛔ Never a synthetic receipt wearing `PICKER`.
        var preload = Environment.GetEnvironmentVariable("SB_OPEN_PATH")
                   ?? Environment.GetEnvironmentVariable("SB_SVG");
        if (!string.IsNullOrWhiteSpace(preload) && !ApplyOpen(preload, atStart: true))
        {
            // ⛔ SET EXPLICITLY, NOT PREFIXED, AND THE DIFFERENCE IS MEASURED.
            // `ApplyOpen` reports its own `RUSTFAIL OPEN ...` row, and its
            // unreadable-file path sets no `LastStatus` AT ALL -- so without
            // this line the app's failure row carried whatever unrelated status
            // happened to be last, and the table's `RUSTFAIL APP ` pattern
            // could not match it. The cause is on the OPEN row directly above;
            // this row's job is to say which SCENE stopped, so the wait ends.
            LastStatus = $"APP FAILED: could not open '{preload}' — see the OPEN row above";
            return false;
        }
        // Row 284: a script's app_state, right after the launch's open (the app
        // scene opens its document here, not through a LoadCmd).
        if (!string.IsNullOrWhiteSpace(preload)) { ApplySeeds(); }

        ApplyMenuRefresh("startup");
        RepaintOnce("app", 0);

        var m = Menu;
        var (items, enabled) = m is null ? (-1, -1) : CountMenu(m.StateJson);
        LastStatus =
            $"APP pid={Environment.ProcessId} surface={_width}x{_height} "
          + $"menu-rebuilds={_menuRebuilds} menu-items={items} menu-enabled={enabled} "
          + $"doc={(string.IsNullOrWhiteSpace(preload) ? "(empty)" : System.IO.Path.GetFileName(preload))} "
          + $"— run-and-stay: this scene does NOT complete and does NOT exit";
        _scenePostsItsOwnCompletion = true;
        return true;
    }

    /// <summary>
    /// `(nodes, labelled, kinds)` from a `menu_structure` array.
    ///
    /// ⛔ `labelled` IS SEPARATE FROM `nodes` BECAUSE THAT IS THE FAILURE THIS
    /// BINDING HAS. A structure that crossed as the right SHAPE with empty
    /// strings in every label would give a menubar of blank items — and
    /// `nodes` alone reads identically for both. `kinds` is the distinct kind
    /// set, so a walk that collapsed separators into items is visible too.
    ///
    /// Returns `(-1, -1, "REFUSED")` for the empty span, which the core returns
    /// by name. ⛔ Never `(0, 0, ...)`.
    /// </summary>
    private static (int Nodes, int Labelled, string Kinds) StructureReading(string json)
    {
        if (json.Length == 0) { return (-1, -1, "REFUSED"); }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array)
            {
                return (-1, -1, "NOT-AN-ARRAY");
            }
            var nodes = 0;
            var labelled = 0;
            var kinds = new SortedSet<string>();
            foreach (var row in doc.RootElement.EnumerateArray())
            {
                nodes++;
                if (row.TryGetProperty("kind", out var k)
                    && k.ValueKind == System.Text.Json.JsonValueKind.String)
                {
                    kinds.Add(k.GetString() ?? "?");
                }
                if (row.TryGetProperty("label", out var l)
                    && l.ValueKind == System.Text.Json.JsonValueKind.String
                    && !string.IsNullOrEmpty(l.GetString()))
                {
                    labelled++;
                }
            }
            return (nodes, labelled, string.Join("|", kinds));
        }
        catch (Exception)
        {
            return (-1, -1, "UNPARSEABLE");
        }
    }

    /// <summary>`(items, enabled)` from a published `menu_state` array.</summary>
    private static (int Items, int Enabled) CountMenu(string stateJson)
    {
        if (stateJson.Length == 0) { return (-1, -1); }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(stateJson);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array)
            {
                return (-1, -1);
            }
            var items = 0;
            var on = 0;
            foreach (var row in doc.RootElement.EnumerateArray())
            {
                items++;
                if (row.TryGetProperty("enabled", out var e)
                    && e.ValueKind == System.Text.Json.JsonValueKind.True) { on++; }
            }
            return (items, on);
        }
        catch (Exception)
        {
            return (-1, -1);
        }
    }

    /// <summary>
    /// Re-read the menu and PUBLISH it. Both halves are calls for this engine's
    /// process, so both happen here (BL2).
    ///
    /// ⛔ THE STATIC HALF IS READ ONCE. `jas_menu_structure` is a projection of
    /// the compiled bundle and cannot change without a rebuild; re-reading it on
    /// every open would be the per-frame regression §7 stop 4 names, one level
    /// down. `menu-rebuilds` on the receipt is what makes that visible.
    /// </summary>
    private void ApplyMenuRefresh(string cause)
    {
        if (_engine == IntPtr.Zero) { return; }
        _menuStructure ??= JasCore.TakeString(JasCore.jas_menu_structure());

        var ctx = ShellMenuCtx();
        // ⛔ NOT NAMED `state`. `check_shell_no_interpreter.py` bans the token
        // `state.` in shell code because that is the workspace context's own
        // spelling, and a local of that name collides with it. The gate cannot
        // tell them apart and MUST NOT be taught to — narrowing it to exempt
        // "locals" would exempt the real thing too. Renaming is the correct
        // response to this gate, and it reads better anyway.
        var menuState = JasCore.TakeString(
            JasCore.jas_menu_state(_engine, ctx, (nuint)ctx.Length));

        if (_menuStructure.Length == 0 || menuState.Length == 0)
        {
            // ⛔ AN EMPTY SPAN IS A REFUSAL THE CORE MAKES BY NAME, not "a menu
            // with no items". Publishing it would draw an empty menubar and read
            // as a working app with nothing in the File menu.
            _report($"RUSTFAIL MENU REFUSED structure-bytes={_menuStructure.Length} "
                  + $"state-bytes={menuState.Length} cause={cause} {Tids()}");
            return;
        }

        _menuRebuilds++;
        var rows = JasCore.TakeString(JasCore.jas_menu_rows(_engine));
        Menu = new MenuSnapshot(_menuStructure, menuState, rows, _menuRebuilds);
        // ⭐ THE PRODUCER'S HALF OF P4.2. The UI thread's `delivered=` is
        // compared with these rows, and they are the ONLY evidence that a
        // publication happened: a LAST notification that never arrives leaves
        // the menubar stale and writes nothing on the UI side at all. Written
        // here, on the render thread, before the post can be lost.
        _report($"MENU PUBLISHED seq={_menuRebuilds} cause={cause} {Tids()}");
        // Published FIRST, announced second. The UI thread reads `Menu`, so the
        // reference must already be the new one when the notification lands.
        PostToUi(() => MenuChanged?.Invoke());
    }

    /// <summary>
    /// The SHELL's half of the menu ctx (§4.1): nothing any more. The documents,
    /// the tabs, the panels on the screen and the saved workspaces are the
    /// engine's, which puts them in itself: a shell that could claim `can_undo`
    /// would be holding document state, which is BL1.
    /// </summary>
    private static byte[] ShellMenuCtx() => System.Text.Encoding.UTF8.GetBytes("{}");

    /// <summary>
    /// Serialize the document and write it. P3's receipt.
    ///
    /// ⛔ THE SHA IS ON THE ROW BECAUSE "the file is non-empty" IS NOT AN
    /// ORACLE. A serializer that wrote a constant would satisfy a byte count on
    /// every save; two saves either side of an edit must differ, and only a
    /// digest on the row lets a reader see that.
    /// </summary>
    private void ApplySave(string path, SaveThen then)
    {
        if (_engine == IntPtr.Zero) { return; }
        try
        {
            var svg = JasCore.TakeString(JasCore.jas_document_svg(_engine));
            if (svg.Length == 0)
            {
                _report($"RUSTFAIL SAVE REFUSED path={path} — the core returned the "
                      + $"EMPTY span; nothing was written {Tids()}");
                return;
            }
            System.IO.File.WriteAllText(path, svg);
            _report($"RUSTOK SAVE path={path} bytes={svg.Length} sha={Sha256Of(svg)} then={then} {Tids()}");
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL SAVE path={path} threw {ex.GetType().Name}: {ex.Message} {Tids()}");
            PostToUi(() => Told?.Invoke($"{System.IO.Path.GetFileName(path)} could not be saved. {ex.Message}"));
            return;
        }
        if (!TellFile(path, "save")) { return; }
        _frontMoved = true;   // its tab shows the name and no dot
        AfterSave(then);
    }

    /// <summary>
    /// Tell the engine the file of the document in front, which then counts as
    /// saved, and whose name its tab shows. ⛔ UTF-8 BYTES, NOT A STRING (BL5).
    /// </summary>
    private bool TellFile(string path, string cause)
    {
        var bytes = System.Text.Encoding.UTF8.GetBytes(path);
        var rc = JasCore.jas_document_saved_to(_engine, bytes, (nuint)bytes.Length);
        _report(rc == 1
            ? $"FILENAME SET cause={cause} name={System.IO.Path.GetFileName(path)} {Tids()}"
            : $"RUSTFAIL FILENAME REFUSED cause={cause} path={path} rc={rc} {Tids()}");
        return rc == 1;
    }

    /// <summary>
    /// Open a file a person chose, in a tab of its own (or bring forward the tab
    /// that has it). P1's receipt. <paramref name="atStart"/> is the launch's
    /// (`SB_OPEN_PATH`): it takes the place of the untitled document the app
    /// starts with, at the view the harness's goldens are drawn in.
    /// </summary>
    private bool ApplyOpen(string path, bool atStart = false)
    {
        if (_engine == IntPtr.Zero) { return false; }
        byte[] bytes;
        try
        {
            bytes = System.IO.File.ReadAllBytes(path);
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL OPEN path={path} unreadable: {ex.GetType().Name} {Tids()}");
            PostToUi(() => Told?.Invoke($"{System.IO.Path.GetFileName(path)} could not be opened. {ex.Message}"));
            return false;
        }

        var opened = atStart
            ? ApplyLoad(new LoadCmd { Svg = bytes, Label = System.IO.Path.GetFileName(path) })
            : OpenInTab(bytes, path);
        if (!opened)
        {
            // ⛔ THE REJECTION CLASS COMES FROM THE CORE, NOT FROM A GUESS HERE.
            var detail = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL OPEN REFUSED path={path} "
                  + $"detail={(detail.Length == 0 ? LastStatus : detail)} {Tids()}");
            ApplyDialogRefresh("open");   // the engine says which file is no drawing
            return false;
        }

        ApplyDialogRefresh("open");   // what the engine could not keep of it
        var elements = ElementCount();
        if (atStart) { TellFile(path, "open"); }
        DirtyFromModel();
        ApplyMenuRefresh("open");
        // ⭐ THE DUMP IS P1's SECOND READER, AND WITHOUT IT P1 IS `elements > 0`.
        // That is satisfied by a walk that returns a constant, by a walk that
        // counts the wrong nodes, and by a document nobody replaced. With the
        // dump the harness performs its OWN walk of the same bytes
        // (`Get-SbFlatElements`) and P1 asserts the two AGREE -- two
        // implementations of one rule, and a mutant in either is visible.
        // ⚠️ It is NOT a witness to the CORE: both readers read the same span,
        // so a core that serialised the wrong document satisfies both. Named
        // here so the agreement is not read as more than it is.
        ApplyDump("sb-doc-open.json");
        _report($"RUSTOK OPEN path={path} bytes={bytes.Length} elements={elements} {Tids()}");
        return true;
    }

    private bool OpenInTab(byte[] svg, string path)
    {
        var name = System.Text.Encoding.UTF8.GetBytes(path);
        var rc = JasCore.jas_document_open(_engine, svg, (nuint)svg.Length, name, (nuint)name.Length);
        LastStatus = rc switch
        {
            1 => $"OPENED '{path}' in a new tab",
            2 => $"OPENED '{path}' was open; its tab came forward",
            _ => $"OPEN FAILED '{path}' rc={rc}: no drawing",
        };
        _report($"{LastStatus} {Tids()}");
        return rc is 1 or 2;
    }

    /// <summary>
    /// One op envelope through the ABI. P2's receipt for undo/redo.
    ///
    /// ⚠️ `Ok` IS NOT "SOMETHING HAPPENED" — `undo`/`redo` return it
    /// unconditionally on an empty journal. So the row carries `can-undo` from
    /// the CORE either side of the call, and `applied` is derived from that
    /// transition rather than from the status code.
    /// </summary>
    private bool ApplyOp(OpCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var before = CanUndoRedo();
        var bytes = System.Text.Encoding.UTF8.GetBytes(cmd.OpJson);
        var st = JasCore.jas_dispatch_event(_engine, bytes, (nuint)bytes.Length);
        var after = CanUndoRedo();

        if (st != JasCore.StatusOk)
        {
            var detail = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL {cmd.Label.ToUpperInvariant()} status={st} "
                  + $"({JasCore.ExplainStatus(st)}) detail={detail} {Tids()}");
            return false;
        }

        var applied = before != after ? 1 : 0;
        DirtyFromModel();
        _report($"RUSTOK {cmd.Label.ToUpperInvariant()} applied={applied} "
              + $"can-undo={after.CanUndo} can-redo={after.CanRedo} {Tids()}");
        return true;
    }

    /// <summary>
    /// An op, then what a document mutation owes: the menu's enabled set is
    /// refreshed in the SAME drain, and an open panel's plan is marked stale.
    /// §7 stop 3 names the menu refresh as the remedy if the one-open staleness
    /// is ever visible to a person; it is cheap, so it is done here rather than
    /// waited for.
    ///
    /// Q6's replay only: a person's Undo is the menu item's action
    /// (<see cref="ApplyMenuAction"/>) or the key's, never a bare op.
    /// </summary>
    private bool ApplyOpAndRefresh(OpCmd cmd)
    {
        var ok = ApplyOp(cmd);
        ApplyMenuRefresh("mutation");
        _panelStale = true;
        return ok;
    }

    /// <summary>`(can_undo, can_redo)` read from the CORE's own menu evaluation.</summary>
    private (bool CanUndo, bool CanRedo) CanUndoRedo()
    {
        var ctx = ShellMenuCtx();
        var json = JasCore.TakeString(
            JasCore.jas_menu_state(_engine, ctx, (nuint)ctx.Length));
        if (json.Length == 0) { return (false, false); }
        using var doc = System.Text.Json.JsonDocument.Parse(json);
        if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array)
        {
            return (false, false);
        }
        bool u = false, r = false;
        foreach (var row in doc.RootElement.EnumerateArray())
        {
            if (!row.TryGetProperty("action", out var a)
                || a.ValueKind != System.Text.Json.JsonValueKind.String) { continue; }
            var on = row.TryGetProperty("enabled", out var e)
                     && e.ValueKind == System.Text.Json.JsonValueKind.True;
            if (a.GetString() == "undo") { u = on; }
            else if (a.GetString() == "redo") { r = on; }
        }
        return (u, r);
    }

    /// <summary>
    /// P1's reading: how many elements the core is holding.
    ///
    /// ⛔⛔ THIS READ THE KEY `elements`, AND THE CORE HAS NEVER WRITTEN ONE.
    /// Measured on kenai 2026-09-09 on a HEALTHY open of a real fixture:
    /// `RUSTOK OPEN path=... bytes=819 elements=-1`. Confirmed at the source
    /// rather than at the row -- `geometry::test_json::document_to_test_json`
    /// emits `layers`, `selected_layer` and `selection` (plus four optional
    /// keys), and no branch of it can produce `elements`.
    /// ⇒ EVERY SUCCESSFUL OPEN REPORTED ITSELF UNREADABLE, so P1's own receipt
    /// field could carry only one value and an assertion over it would be a
    /// permanent red or decorative.
    ///
    /// ⭐ THE RULE IS `Get-SbFlatElements`'s, DELIBERATELY AND EXACTLY: a node
    /// carrying a `type`, reached through `layers` and `children`. The harness
    /// already walks documents that way, so the two counts are two independent
    /// implementations of one rule over the same bytes -- which is what lets
    /// P1 assert they AGREE instead of asserting a number is positive. A
    /// walker that returned a constant satisfies `> 0` and fails that.
    ///
    /// ⚠️ Layer groups carry a `type` and are therefore COUNTED, as they are on
    /// the harness's side. The number is "typed nodes in the document", not
    /// "leaf shapes"; it is a witness that the document crossed, not a count
    /// anyone should read as artwork.
    /// </summary>
    private int ElementCount()
    {
        try
        {
            var json = JasCore.TakeString(JasCore.jas_document_json(_engine));
            if (json.Length == 0) { return -1; }
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            return CountTypedNodes(doc.RootElement);
        }
        catch (Exception)
        {
            // -1, never 0: "I could not read it" and "it is empty" are different
            // answers and a receipt must not collapse them. Now that the walk
            // is real, 0 is REACHABLE and means an empty document -- which is
            // exactly why the two must stay distinguishable.
            return -1;
        }
    }

    /// <summary>Typed nodes under `node`, through `layers` and `children`.</summary>
    private static int CountTypedNodes(System.Text.Json.JsonElement node)
    {
        if (node.ValueKind == System.Text.Json.JsonValueKind.Array)
        {
            var total = 0;
            foreach (var item in node.EnumerateArray()) { total += CountTypedNodes(item); }
            return total;
        }
        if (node.ValueKind != System.Text.Json.JsonValueKind.Object) { return 0; }
        var n = node.TryGetProperty("type", out _) ? 1 : 0;
        if (node.TryGetProperty("layers", out var layers)) { n += CountTypedNodes(layers); }
        if (node.TryGetProperty("children", out var children)) { n += CountTypedNodes(children); }
        return n;
    }

    /// <summary>
    /// #397: the dirty flag is the MODEL's answer, read after each act. Never a
    /// reply's `doc_changed`: that means repaint, and Select All sets it.
    /// </summary>
    private void DirtyFromModel()
    {
        if (_engine == IntPtr.Zero) { return; }
        // jas 1031: an act can open a document (New) or close the last one, so
        // the cover follows the engine's answer after each.
        if (DocumentWire.OpenOf(JasCore.jas_document_is_open(_engine)) is bool open) { SetDocumentOpen(open); }
        if (TitleVerdict.DirtyFromModel(JasCore.jas_document_modified(_engine)) is { } dirty) { SetDirty(dirty); }
        if (ForPerson) { ShowName(_documentOpen ? JasCore.TakeString(JasCore.jas_document_name(_engine)) : ""); }
    }

    private string _shownName = "";

    private void ShowName(string name)
    {
        if (name == _shownName) { return; }
        _shownName = name;
        PostToUi(() => DocumentNamed?.Invoke(name));
    }

    /// <summary>Another name stands in the title, empty for no document. Raised on the UI thread.</summary>
    internal Action<string>? DocumentNamed { get; set; }

    private void SetDirty(bool dirty)
    {
        if (_dirty == dirty) { return; }
        _dirty = dirty;
        PostToUi(() => DocumentDirtyChanged?.Invoke(dirty));
    }

    /// <summary>
    /// Row 528: read the engine's canonical canvas cursor and push to the UI
    /// thread only when it changed.
    /// </summary>
    private void RefreshCursor()
    {
        if (_engine == IntPtr.Zero) { return; }
        var cursor = JasCore.ReadCanvasCursor(_engine);
        if (cursor.Length == 0 || string.Equals(_lastCursor, cursor, StringComparison.Ordinal)) { return; }
        _lastCursor = cursor;
        PostToUi(() => CursorChanged?.Invoke(cursor));
    }

    private static string Sha256Of(string text)
    {
        var bytes = System.Security.Cryptography.SHA256.HashData(
            System.Text.Encoding.UTF8.GetBytes(text));
        return Convert.ToHexString(bytes).ToLowerInvariant()[..16];
    }

    /// <summary>
    /// ⭐ THE CONSUMER FOR WAVE 1's FOUR NEW BINDINGS (W3). One scene, one row,
    /// all four functions driven against the engine this shell is holding.
    ///
    /// ⛔ WHY THIS EXISTS AT ALL, AND IT IS THIS SEAT'S OWN CARD: A PRODUCER
    /// NEEDS A CONSUMER THAT CAN RED. Four `DllImport`s nobody calls compile,
    /// link and prove nothing -- a use proves an instrument RUNS, and only a
    /// reading that could have come out differently proves anyone would notice
    /// if it stopped.
    ///
    /// ⛔ IT IS NAMED `abi`, NOT `app`, AND THAT IS A DECISION AGAINST THE
    /// COMMISSION'S OWN WORDING. The design block asks for "the `app` scene's
    /// first slice", and the same block's §3.3 rules that `SB_SCENE=app` is THE
    /// APP ENTRY -- what a person double-clicks. A probe that creates an
    /// artboard at startup must not wear that name: W4 would have to gut it, and
    /// until then every `app` receipt on record would be a synthetic one wearing
    /// the product's name. That is the shape §7 stop 2 bans for the picker
    /// ("never a synthetic receipt wearing PICKER"), and the ban is on the
    /// shape. So `app` stays unclaimed for W4 and this says what it is.
    ///
    /// ⭐ THE EDIT IS REAL, AND THAT IS WHAT MAKES THE ROW CAPABLE OF REDDING.
    /// On an untouched engine `can_undo` is false before and after an undo, so a
    /// probe that only undid would read `false/false` -- identical to a
    /// `jas_menu_state` that had stopped answering, to a `jas_dispatch_event`
    /// that had stopped dispatching, and to a menubar whose `enabled_when` was
    /// never evaluated. Driving ONE real op first makes the middle reading
    /// `true`, so the row's own three-value shape is the assertion.
    ///
    /// ⛔ THE VERB IS FROM `op_apply`'s OWN MATCH, NOT FROM MEMORY. W1's Rust arm
    /// paid for this once: its first draft used `add_rect`, which does not exist,
    /// and failed with `UnknownVerb` -- a red that looked like a menu-state
    /// defect and was a fixture defect.
    ///
    /// BL2 throughout: every one of these is a call for this engine, and this
    /// method runs on the `jas-render` thread because the scene dispatch does.
    /// </summary>
    private bool RenderAbiProbe()
    {
        if (_engine == IntPtr.Zero) { LastStatus = "ABI FAILED: no engine"; return false; }

        // The SHELL's half of the merge (§4.1).
        var ctx = ShellMenuCtx();

        // ⛔ THE FIFTH BINDING, AND IT IS HERE FOR DIAGNOSTIC SEPARATION RATHER
        // THAN COVERAGE TIDINESS. `jas_menu_structure` already has a consumer —
        // the `app` scene materializes the menubar from it. But `app` is the
        // scene most likely to fail for reasons that have nothing to do with
        // marshalling: an unpackaged picker, a WinUI control, a window handle.
        // If it will not launch on the box, nothing would then say whether this
        // binding crosses correctly. The probe answers that on its own.
        var structure = JasCore.TakeString(JasCore.jas_menu_structure());
        var (nodes, labelled, kinds) = StructureReading(structure);

        var (items0, enabled0, undo0) = MenuReading(ctx);
        if (items0 < 0)
        {
            // A REFUSAL, NAMED BY ITS OWN REASON -- never "a menubar with no
            // items". `REFUSED` is the core's empty span (a ctx it would not
            // parse, or a workspace that would not load); `NOT-AN-ARRAY` is this
            // side's shape check. The two are different faults in different
            // files and the row must not collapse them into one zero.
            LastStatus = $"ABI FAILED: jas_menu_state gave {undo0} -- this is a REFUSAL, "
                       + "not a measurement of zero menu items";
            return false;
        }

        var svg0 = JasCore.TakeString(JasCore.jas_document_svg(_engine)).Length;

        // ONE real, undoable op. `create_artboard` is in `op_apply`'s vocabulary
        // and is what W1's own Rust arm drives, so a red here is this seam's and
        // not a fixture's.
        var edit = Dispatch("{\"op\":\"create_artboard\",\"id\":\"abi_probe_artboard\"}");
        var (_, _, undo1) = MenuReading(ctx);
        var svg1 = JasCore.TakeString(JasCore.jas_document_svg(_engine)).Length;

        var undo = Dispatch("{\"op\":\"undo\"}");
        var (items2, enabled2, undo2) = MenuReading(ctx);

        // Read LAST, and it is a reading in BOTH directions: `jas_dispatch_event`
        // CLEARS the slot on entry, so a non-empty detail after two Ok statuses
        // is itself a finding, and an empty one after a refusal would be too.
        var detail = JasCore.TakeString(JasCore.jas_last_error_json(_engine));

        // ⛔ THE COUNTS ARE ASSERTED TO BE STABLE ACROSS THE EDIT, and that is
        // the anti-collapse arm. `menu-items` is structural -- the menubar has
        // the same rows before and after an artboard exists -- so a differing
        // pair means the shell is being handed a different menubar per call,
        // which no oracle downstream would notice.
        var structural = items0 == items2 ? $"{items0}" : $"{items0}!={items2}";

        LastStatus =
            $"ABI menu-items={structural} menu-enabled={enabled0}/{enabled2} "
          + $"can-undo={undo0}/{undo1}/{undo2} edit={edit} undo={undo} "
          + $"detail={(detail.Length == 0 ? "none" : detail)} svg-bytes={svg0}/{svg1} "
          + $"struct-nodes={nodes} struct-labelled={labelled} struct-kinds={kinds}";

        // Every field must be capable of disagreeing with the shape wave 1
        // expects, and the ones that are NOT are named rather than assumed:
        //   * `menu-items` proves the menubar is materialized, not authored;
        //   * `menu-enabled` and `can-undo` prove `enabled_when` is EVALUATED by
        //     the core against the merged ctx -- the middle `true` is the whole
        //     point and it cannot appear without a real op having landed;
        //   * `edit`/`undo` prove `jas_dispatch_event` reaches `op_apply`;
        //   * `detail` proves `jas_last_error_json` is wired, in its empty
        //     direction -- ⛔ AND THAT IS THE WEAK FIELD ON THIS ROW. A binding
        //     that always returned the empty span would read `none` here and
        //     pass. Its loaded direction needs a REFUSED op, which is W5's
        //     negative arm and is stated here as a negative rather than implied;
        //   * `svg-bytes` proves `jas_document_svg` sees the document, and its
        //     two readings differ because the artboard is in the second.
        return true;
    }

    /// <summary>
    /// One `jas_menu_state` reading: (item count, enabled count, `can_undo`).
    ///
    /// Returns `(-1, -1, "REFUSED")` for the empty span, which the core returns
    /// BY NAME for a ctx it would not parse. ⛔ Never `(0, 0, ...)`: a zero that
    /// means "refused" is indistinguishable from a zero that means "measured",
    /// and this seat has paid for that shape before.
    /// </summary>
    private (int Items, int Enabled, string CanUndo) MenuReading(byte[] ctx)
    {
        var json = JasCore.TakeString(
            JasCore.jas_menu_state(_engine, ctx, (nuint)ctx.Length));
        if (json.Length == 0) { return (-1, -1, "REFUSED"); }

        using var doc = System.Text.Json.JsonDocument.Parse(json);
        // ⛔ THE SHAPE IS CHECKED, NOT ASSUMED. `EnumerateArray` on an object
        // THROWS, and a throw here surfaces as `RUSTFAIL scene 'abi' threw
        // InvalidOperationException` -- a probe defect wearing the seam's
        // clothes, which is the one red most likely to be "fixed" in the code
        // under test. A refusal names itself instead.
        if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array)
        {
            return (-1, -1, "NOT-AN-ARRAY");
        }

        var items = 0;
        var enabled = 0;
        var canUndo = "absent";
        foreach (var row in doc.RootElement.EnumerateArray())
        {
            items++;
            if (row.TryGetProperty("enabled", out var en) &&
                en.ValueKind == System.Text.Json.JsonValueKind.True)
            {
                enabled++;
            }
            // `GetString()` throws on a non-string kind, so the kind is tested
            // first -- a separator row carrying a null `action` must read as
            // "not the undo row", never as an exception.
            if (row.TryGetProperty("action", out var act)
                && act.ValueKind == System.Text.Json.JsonValueKind.String
                && act.GetString() == "undo")
            {
                // `absent` and `false` are DIFFERENT answers. A menubar that
                // stopped carrying an `undo` item would otherwise read exactly
                // like one whose Undo is correctly disabled.
                canUndo = row.TryGetProperty("enabled", out var ue)
                    ? (ue.ValueKind == System.Text.Json.JsonValueKind.True ? "true" : "false")
                    : "absent";
            }
        }
        return (items, enabled, canUndo);
    }

    /// <summary>
    /// One op envelope through <c>jas_dispatch_event</c>, rendered for the row.
    ///
    /// ⚠️ `Ok` IS NOT "SOMETHING HAPPENED" -- `undo`, `redo` and `snapshot`
    /// return it unconditionally. Anything asserting an edit LANDED reads a
    /// document fact around the call, which is why the row carries `can-undo`
    /// three times and not just two statuses.
    /// </summary>
    private string Dispatch(string opJson)
    {
        var bytes = System.Text.Encoding.UTF8.GetBytes(opJson);
        var st = JasCore.jas_dispatch_event(_engine, bytes, (nuint)bytes.Length);
        return st == JasCore.StatusOk ? "Ok" : $"{st}({JasCore.ExplainStatus(st)})";
    }

    /// <summary>
    /// How long to wait for a real hand. Returns false only if the knob is
    /// malformed; `0` is a LEGAL ANSWER and means DECLINE THE WAIT.
    ///
    /// ⛔ UNSET AND `0` ARE DIFFERENT ANSWERS, AND THEY USED TO BE THE SAME ONE.
    /// <see cref="ParseMs"/> returns 0 for both, and the old call site turned
    /// that 0 into the 30 s default -- so a harness that has no hand to offer
    /// had no way to say so and paid 30 s of dead time per run before a refusal
    /// it already knew was coming. The raw value is therefore read here rather
    /// than the parsed one: null is "you did not say" and "0" is "do not wait".
    /// </summary>
    private bool TryHandWaitMs(out int waitMs)
    {
        var raw = Environment.GetEnvironmentVariable("SB_POINTER_WAIT_MS");
        if (string.IsNullOrWhiteSpace(raw))
        {
            waitMs = DefaultHandWaitMs;
            return true;
        }
        waitMs = ParseMs(raw);
        if (waitMs < 0)
        {
            LastStatus = $"SB_POINTER_WAIT_MS='{raw}' must be a number of milliseconds "
                       + "(0 declines the wait)";
            return false;
        }
        return true;
    }

    /// <summary>Arm the wait for a real hand at an already-decided deadline.</summary>
    private void ArmHandWait(string scene, int waitMs)
    {
        _handWaitMs = waitMs;
        _handScene = scene;
        _handPressSeen = false;
        _handDeadlineMs = Environment.TickCount64 + waitMs;
        _scenePostsItsOwnCompletion = true;   // posted when the gesture closes, or on the refusal
    }

    /// <summary>
    /// ⭐ `retained` WITHOUT A HAND STILL COMPLETES ITS ROUND TRIP.
    ///
    /// ⛔ THE DEFECT THIS REPAIRS, MEASURED ON THE BOX: with no `SB_SYNTH_DRAG`
    /// and no gesture, the scene wrote its refusal and stopped. `A-MUT` was
    /// never written, so O1.4 (`A-MUT == A'`) and O1.5 (`H1 != A-MUT`) had no
    /// left-hand side, and the harness read a scene that had produced one hash
    /// row out of four as a scene that had failed. The RETENTION claim -- one
    /// engine, one document, across a surface that goes away and comes back --
    /// does not depend on a gesture at all, and it is the claim O1 exists for.
    ///
    /// So the mutation clause is NOT RUN, ON ITS OWN ROW, and everything that
    /// does not need it proceeds: `A-MUT` is hashed (equal to `A` BY
    /// CONSTRUCTION, which the row says in `mutation=NONE` rather than leaving a
    /// reader to infer it), the after-dump is written so the pair the harness
    /// diffs still exists, and the `SB_RESIZE` walk writes `H1` and `A'`.
    ///
    /// ⚠️ WHAT THIS IS NOT: a substitute for a gesture. `mutation=NONE` is the
    /// field a harness reads to mark O1.2 and O1.6 NOT RUN. A run that reported
    /// `A-MUT == A'` here has proven retention across the round trip and has
    /// proven NOTHING about the pointer seam.
    /// </summary>
    private void CompleteRetainedWithoutGesture(string why)
    {
        _mutation = "NONE";
        _report($"NOT RUN: no gesture ({why}) scene=retained mutation=NONE — the mutation "
              + $"clause is NOT RUN and A-MUT is hashed anyway, EQUAL TO A by construction; "
              + $"the SB_RESIZE round trip proceeds, so H1 and A' are still written "
              + $"surface={_width}x{_height} {Tids()}");
        PaintAndHash("A-MUT");
        ApplyDump("sb-doc-after.json");
    }

    /// <summary>
    /// ⭐ THE SEAM'S POSITIVE CONTROL: `SB_SYNTH_DRAG=x,y,dx,dy[,k]`, PHYSICAL
    /// PIXELS, HARNESS-SUPPLIED.
    ///
    /// ⛔ THE SHELL STAYS BLIND TO WHAT IT HITS, AND THAT IS WHAT MAKES THIS A
    /// CONTROL RATHER THAN A SECOND MARQUEE. The harness reads
    /// `sb-doc-before.json`, picks an element and a delta from it, and passes
    /// them in; this method replays them through `jas_pointer_event` and cannot
    /// know which element it moved (BL1). The old synthesised gesture chose its
    /// own coordinates as fractions of the surface, moved nothing, and reported
    /// `press=1 move=2 release=1` for its whole life -- it could not have failed.
    ///
    /// `k` (the number of intermediate moves, default 2) is the fifth field
    /// rather than a knob of its own: O4 asks for k VARIED, and a control that
    /// cannot follow a varied k is weaker than the hand it stands in for. A
    /// fifth field costs no row in the knob table and cannot be set without
    /// setting the drag.
    /// </summary>
    private bool SyntheticDrag(string spec, string scene)
    {
        var parts = spec.Split(',');
        if (parts.Length < 4 || parts.Length > 5)
        {
            LastStatus = $"SB_SYNTH_DRAG='{spec}' malformed: want x,y,dx,dy[,k] in PHYSICAL "
                       + "pixels, the point and the delta chosen by the harness from "
                       + "sb-doc-before.json";
            return false;
        }

        var culture = System.Globalization.CultureInfo.InvariantCulture;
        var style = System.Globalization.NumberStyles.Float;
        if (!double.TryParse(parts[0], style, culture, out var x)
            || !double.TryParse(parts[1], style, culture, out var y)
            || !double.TryParse(parts[2], style, culture, out var dx)
            || !double.TryParse(parts[3], style, culture, out var dy))
        {
            LastStatus = $"SB_SYNTH_DRAG='{spec}': one of x,y,dx,dy is not a number";
            return false;
        }

        var k = 2;
        if (parts.Length == 5 && !int.TryParse(parts[4], out k))
        {
            LastStatus = $"SB_SYNTH_DRAG='{spec}': k (the move count) is not a number";
            return false;
        }
        if (k < 1)
        {
            LastStatus = $"SB_SYNTH_DRAG='{spec}': k must be at least 1 -- a drag with no move "
                       + "is a click, and it is not what this control exists to replay";
            return false;
        }

        JasCore.jas_pointer_event(_engine, JasCore.PointerPress, x, y, 0);
        for (var i = 1; i <= k; i++)
        {
            var t = (double)i / k;
            JasCore.jas_pointer_event(_engine, JasCore.PointerMove,
                x + (dx * t), y + (dy * t), JasCore.ModDragging);
        }
        JasCore.jas_pointer_event(_engine, JasCore.PointerRelease, x + dx, y + dy, 0);

        // THE SAME RECEIPT WRITER AS THE HAND'S, with a Kind that can never read
        // REAL. One row shape, two provenances, and the provenance is a field.
        ApplyPointerReport(new PointerReportCmd
        {
            Kind = "SYNTHETIC",
            PointerId = 0,
            Device = "Synthetic",
            Hit = "NONE",
            Press = 1,
            Move = k,
            Release = 1,
            PressX = x,
            PressY = y,
            ReleaseX = x + dx,
            ReleaseY = y + dy,
        });
        _report($"SYNTH-DRAG scene={scene} spec='{spec}' k={k} press@=({x:F1},{y:F1}) "
              + $"release@=({x + dx:F1},{y + dy:F1}) surface={_width}x{_height} {Tids()}");
        return true;
    }

    /// <summary>
    /// A millisecond knob's VALUE. 0 when unset, -1 when it is set to something
    /// that is not a number -- so "unset" and "nonsense" reach DIFFERENT branches
    /// at the call site instead of both defaulting quietly.
    ///
    /// ⛔ IT TAKES THE VALUE, NOT THE KNOB'S NAME, and that is O7's requirement
    /// rather than a preference: `GetEnvironmentVariable(name)` with a variable
    /// is a read the knob census cannot attribute, and that census REFUSES to
    /// guess rather than reporting a complete table over knobs it cannot see. So
    /// every knob in this shell is read at its own call site, as a literal.
    /// </summary>
    private static int ParseMs(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) { return 0; }
        return int.TryParse(raw, out var ms) ? ms : -1;
    }

    /// <summary>
    /// One golden, painted into the back buffer and presented <c>hold</c> times.
    /// The back buffer is re-fetched and re-released around EVERY present.
    /// </summary>
    private int PaintOnce(IntPtr scene, nuint len, int hold, ref string? failure)
    {
        var rc = JasCore.PaintOk;
        for (var f = 0; f < hold; f++)
        {
            _swapChain!.GetBuffer<IDXGISurface>(0, out var back);
            var ptr = Marshal.GetComInterfaceForObject(back, typeof(IDXGISurface));
            try
            {
                _paintTid = Environment.CurrentManagedThreadId;
                rc = JasCore.jas_paint_scene(ptr, scene, len, _width, _height);
            }
            finally
            {
                Marshal.Release(ptr);
            }
            if (rc != JasCore.PaintOk) { return rc; }

            _presentTid = Environment.CurrentManagedThreadId;
            var hr = _swapChain!.Present(1, default);
            if (hr.Failed) { failure = $"Present 0x{hr.Value:X8}"; return rc; }
            // Occlusion is NOT fatal here, and that is a deliberate difference
            // from Benchmark. That method reports per-frame TIMINGS, which are
            // meaningless for frames nobody saw. This one reports which goldens
            // the core could draw -- a fact about the painter.
        }
        return rc;
    }

    /// <summary>
    /// How long each held scene stays on screen, in presents. At a sync interval
    /// of 1 that is ~16 ms apiece; the default holds each for ~200 ms, so a human
    /// sees a slideshow rather than a flicker.
    /// </summary>
    private static int SceneHold() =>
        int.TryParse(Environment.GetEnvironmentVariable("SB_SCENE_HOLD"), out var hv) ? hv : 12;

    // =======================================================================
    // THE HASH — O1's instrument
    // =======================================================================

    /// <summary>
    /// SHA-256 of the back buffer, read through a STAGING texture.
    ///
    /// ⛔ EXACTLY `w * 4` BYTES PER ROW, WALKING `RowPitch`, AND NEVER
    /// `RowPitch * h`. A mapped D3D11 resource is padded: `RowPitch` is at least
    /// `w * 4` and is usually more, and the padding is UNINITIALISED memory. A
    /// hash over the whole mapped extent would therefore be a hash of the
    /// padding as much as of the picture -- unstable between runs for a reason
    /// that has nothing to do with what was drawn, and the first instinct on
    /// seeing it wobble would be to add a tolerance to a comparison that needs
    /// none.
    ///
    /// NO TOLERANCE IS THE DESIGN (§D): `Clear` runs every frame
    /// (`ffi_paint.rs:745-746`), nothing in the paint path reads a clock or a
    /// random source, MSAA is impossible under the flip model, and at 96 DPI with
    /// integer geometry there is no anti-aliasing to vary. So the hash is exact
    /// or the run is refused.
    /// </summary>
    private string? BackBufferSha256(out string note)
    {
        note = "ok";
        if (_swapChain is null || _device is null || _immediate is null)
        {
            note = "hash: no device";
            return null;
        }

        try
        {
            _swapChain!.GetBuffer<ID3D11Texture2D>(0, out var backTex);
            var backRes = (ID3D11Resource)backTex;

            var desc = new D3D11_TEXTURE2D_DESC
            {
                Width = _width,
                Height = _height,
                MipLevels = 1,
                ArraySize = 1,
                Format = DXGI_FORMAT.DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc = new DXGI_SAMPLE_DESC { Count = 1, Quality = 0 },
                Usage = D3D11_USAGE.D3D11_USAGE_STAGING,
                BindFlags = 0,
                CPUAccessFlags = D3D11_CPU_ACCESS_FLAG.D3D11_CPU_ACCESS_READ,
                MiscFlags = 0,
            };
            _device!.CreateTexture2D(in desc, null, out var staging);
            var stagingRes = (ID3D11Resource)staging;

            _immediate!.CopyResource(stagingRes, backRes);

            D3D11_MAPPED_SUBRESOURCE mapped = default;
            _immediate!.Map(stagingRes, 0, D3D11_MAP.D3D11_MAP_READ, 0, &mapped);
            try
            {
                using var sha = SHA256.Create();
                var rowBytes = checked((int)(_width * 4));
                var row = new byte[rowBytes];
                var basePtr = (byte*)mapped.pData;
                for (uint y = 0; y < _height; y++)
                {
                    Marshal.Copy((IntPtr)(basePtr + (y * mapped.RowPitch)), row, 0, rowBytes);
                    sha.TransformBlock(row, 0, rowBytes, null, 0);
                }
                sha.TransformFinalBlock(Array.Empty<byte>(), 0, 0);
                return Convert.ToHexString(sha.Hash!).ToLowerInvariant();
            }
            finally
            {
                _immediate!.Unmap(stagingRes, 0);
            }
        }
        catch (Exception ex)
        {
            note = $"hash: {ex.GetType().Name}: {ex.Message}";
            return null;
        }
    }

    /// <summary>
    /// The surface, stated so it cannot be misread -- ONCE, in PHYSICAL pixels.
    ///
    /// ⛔ THIS LABEL APPLIED THE SCALE A SECOND TIME, AND THE READING WAS
    /// IMPOSSIBLE. Until the shell wave <see cref="_width"/> held the DIP size,
    /// so the label multiplied by the composition scale to name the screen. The
    /// wave made the swapchain PHYSICAL and this line was not re-read: on kenai
    /// 2026-09-04 the `BENCHMARK` row said
    /// `2858x1429DIP buffer @scale 1.5x1.5 -&gt; 4287x2144px on screen` for a
    /// 2858x1429 surface on a panel 3840 px wide. `4287x2144` is not a size this
    /// machine can display, and the harness's band source keyed on exactly that
    /// half. A number derived twice is worse than a number missing once: the
    /// missing one refuses, and this one was quoted.
    ///
    /// So the size is stated once, in the units the buffer is actually allocated
    /// in, and the DIP client is named BESIDE it as a derived convenience rather
    /// than as a second surface. `physical` is in the text so a row cannot be
    /// read under the old convention by accident.
    ///
    /// ⚠️ EVERY MEASUREMENT IN THIS DIRECTORY'S README TAKEN BEFORE
    /// 2026-09-04 WAS LABELLED THE OLD WAY, and those tables are not rewritten:
    /// a number keeps the label it was taken under. The README says so where the
    /// tables are.
    /// </summary>
    private string SurfaceLabel()
    {
        if ((Math.Abs(_scaleX - 1f) < 0.001f && Math.Abs(_scaleY - 1f) < 0.001f)
            || _scaleX <= 0.001f || _scaleY <= 0.001f)
        {
            return $"{_width}x{_height} physical";
        }
        var dw = (uint)Math.Round(_width / _scaleX);
        var dh = (uint)Math.Round(_height / _scaleY);
        return $"{_width}x{_height} physical @scale {_scaleX:0.##}x{_scaleY:0.##} "
             + $"(client {dw}x{dh} DIP)";
    }

    // =======================================================================
    // WAVE 2a — THE PANEL HALF OF THE RETAINED CANVAS (W2-5)
    //
    // Everything here runs on the render thread, because every call it makes is a
    // call for this engine (BL2). The UI thread asks with `OpenPanel`
    // and `PanelClick`, and draws from `Panel`.
    //
    // ⛔ THE SHELL EVALUATES NOTHING HERE EITHER. The plan arrives with every value
    // resolved (`values`) or literal (`static`); a click is a widget id; what the
    // click does, whether it is allowed, and what it changed are the core's
    // answers (`jas_panel_behavior`), read and reported, never decided.
    //
    // ⛔ AND THE PLAN IS RE-READ AFTER EVERY DOCUMENT MUTATION, NOT PATCHED. The
    // core pushes no row delta after a pointer gesture, an undo or an open, and a
    // selection change moves every Align button's `disabled`. So each drain that
    // could have moved the document marks the panel stale, and the drain re-reads
    // the plan ONCE at its end. A click's reply rows are not applied: they are
    // CHECKED against that re-read, so a delta the core got wrong is a named red
    // rather than a value this shell quietly trusted.
    // =======================================================================

    /// <summary>The panel the UI thread should draw, published by the render thread.</summary>
    internal volatile PanelSnapshot? Panel;

    /// <summary>A new <see cref="Panel"/> has been published. Raised on the UI thread.</summary>
    internal Action? PanelChanged { get; set; }

    /// <summary>The open panel's id, or null. Render thread only.</summary>
    private string? _panelId;

    /// <summary>The width the open panel is laid out at, in canonical panel units.</summary>
    private long _panelAvailW;

    private long _panelSeq;

    /// <summary>Something in this drain may have moved the document. Render thread only.</summary>
    private bool _panelStale;

    // =======================================================================
    // THE PANE REGISTRY (2026-10-10): every pane beside the legacy dock pane --
    // the toolbar, and under SB_DOCK the dock's tab groups -- keyed, each with
    // its own panel, width and sequence. Each is re-read with the dock, never
    // inside the dock's own refresh (Q6.2 counts the dock open's crossings).
    // =======================================================================

    /// <summary>The key the toolbar pane is registered under.</summary>
    internal const string ToolbarPaneKey = "toolbar";

    /// <summary>§255: the key the canvas pane's strip (its document tabs) is registered under.</summary>
    internal const string CanvasPaneKey = "canvas";

    private sealed class PaneChannel
    {
        internal string PanelId = "";
        internal long AvailW;
        internal long Seq;
    }

    /// <summary>The open panes, by key. Render thread only.</summary>
    private readonly Dictionary<string, PaneChannel> _panes = new(StringComparer.Ordinal);

    /// <summary>Each pane's newest plan, published by the render thread for the UI thread.</summary>
    internal readonly System.Collections.Concurrent.ConcurrentDictionary<string, PanelSnapshot> Panes =
        new(StringComparer.Ordinal);

    /// <summary>A new plan for the pane with this key was published. Raised on the UI thread.</summary>
    internal Action<string>? PaneChanged { get; set; }

    internal void OpenPane(string key, string panelId, long availW) =>
        _queue.Add(new PaneOpenCmd { Key = key, PanelId = panelId, AvailW = availW });

    /// <summary>The row prefix a pane reports under: the toolbar keeps its own name.</summary>
    private static string PaneNoun(string key) =>
        key == ToolbarPaneKey ? "TOOLBAR" : "PANE";

    private void ApplyPaneOpen(PaneOpenCmd open)
    {
        if (_engine == IntPtr.Zero)
        {
            _report($"RUSTFAIL {PaneNoun(open.Key)} REFUSED {PaneHead(open.Key)}panel={open.PanelId} cause=open "
                  + $"-- no engine {Tids()}");
            return;
        }
        // A dock group shows only its own tabs: a switch (SB_DOCK_SWITCH, or a
        // tab's click) to a panel that is not one of them is refused by name,
        // never opened into a group that does not hold it (#316's review, item 3).
        if (_dockTabs is { } tabs && open.Key.StartsWith("dock", StringComparison.Ordinal))
        {
            var g = int.TryParse(open.Key.AsSpan(4), out var gi) && gi >= 0 && gi < tabs.Count ? tabs[gi] : null;
            if (g is null || !g.Contains(open.PanelId))
            {
                _report($"RUSTFAIL DOCK SWITCH REFUSED key={open.Key} panel={open.PanelId} -- "
                      + (g is null ? $"the dock has {tabs.Count} group(s)" : $"not a tab of that group (tabs={string.Join(",", g)})")
                      + $" {Tids()}");
                return;
            }
        }
        var seq = _panes.TryGetValue(open.Key, out var old) ? old.Seq : 0;
        // Q-flask-2: an edge group's own width, once its rects have said it.
        // Row 313: a right-dock key with no width of its own takes the dock's.
        var availW = DockWire.OpenWidth(open.Key, _paneWidth.TryGetValue(open.Key, out var own) ? own : null, _rightDockAvailW, open.AvailW);
        _panes[open.Key] = new PaneChannel { PanelId = open.PanelId, AvailW = availW, Seq = seq };
        var plan = ApplyPaneRefresh(open.Key, "open");
        if (plan is null) { return; }
        _report($"{PaneNoun(open.Key)} OPEN {PaneHead(open.Key)}panel={open.PanelId} avail-w={availW} "
              + $"{PlanReading(plan)} seq={_panes[open.Key].Seq} {Tids()}");
    }

    /// <summary>`key=dock0 ` for a dock group; nothing for the toolbar, whose rows predate keys.</summary>
    private static string PaneHead(string key) => key == ToolbarPaneKey ? "" : $"key={key} ";

    /// <summary>Read one pane's plan and publish it; null when it is not open or the core refused.</summary>
    private string? ApplyPaneRefresh(string key, string cause)
    {
        if (_engine == IntPtr.Zero || !_panes.TryGetValue(key, out var ch)) { return null; }
        var id = System.Text.Encoding.UTF8.GetBytes(ch.PanelId);
        var plan = JasCore.TakeString(
            JasCore.jas_panel_plan(_engine, id, (nuint)id.Length, ch.AvailW, 0));
        if (plan.Length == 0)
        {
            _report($"RUSTFAIL {PaneNoun(key)} REFUSED {PaneHead(key)}panel={ch.PanelId} cause={cause} "
                  + $"-- jas_panel_plan returned the empty span {Tids()}");
            return null;
        }
        ch.Seq++;
        Panes[key] = new PanelSnapshot(ch.PanelId, plan, ch.Seq, cause,
            DockWire.SnapshotWidth(key, ch.AvailW));
        PostToUi(() => PaneChanged?.Invoke(key));
        return plan;
    }

    /// <summary>Re-read every open pane; returns each one's plan by key (null where refused).</summary>
    private Dictionary<string, string?> ApplyPanesRefresh(string cause)
    {
        var plans = new Dictionary<string, string?>(StringComparer.Ordinal);
        foreach (var key in _panes.Keys.ToList()) { plans[key] = ApplyPaneRefresh(key, cause); }
        // After the plans, which hold the row by then.
        if (_engine != IntPtr.Zero && RowWire.ReadShow(JasCore.TakeString(JasCore.jas_row_to_show(_engine))) is { } show)
        {
            PostToUi(() => RowToShow?.Invoke(show.Panel, show.Row));
        }
        return plans;
    }

    /// <summary>Each dock group's tabs (content ids), in group order, once a dock opened. Render thread only.</summary>
    private List<List<string>>? _dockTabs;

    /// <summary>The dock layout the UI builds its group frames from, published before any group's plan.</summary>
    internal volatile DockSnapshot? Dock;

    /// <summary>A <see cref="Dock"/> was published. Raised on the UI thread.</summary>
    internal Action? DockChanged { get; set; }

    internal void OpenDock(string name, long availW) =>
        _queue.Add(new DockOpenCmd { Name = name, AvailW = availW });

    /// <summary>The key a dock group's pane is registered under.</summary>
    internal static string DockPaneKey(int group) => $"dock{group}";

    private void ApplyDockOpen(DockOpenCmd open)
    {
        if (_engine == IntPtr.Zero)
        {
            _report($"RUSTFAIL DOCK REFUSED name={open.Name} -- no engine {Tids()}");
            return;
        }
        // FP-3: the ENGINE holds the dock layout (`jas_layout_load`, seeded from
        // the same `default_layouts.yaml` dock `jas_dock_layout` answers), so a
        // chevron or a tab changes it there and the shell draws what it answers.
        // What was kept is the arrangement to start with: not the spec's again.
        var name = System.Text.Encoding.UTF8.GetBytes(open.Name);
        var layout = JasCore.TakeString(_kept ? JasCore.jas_layout_state(_engine)
            : JasCore.jas_layout_load(_engine, name, (nuint)name.Length));
        if (layout.Length == 0)
        {
            var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL DOCK REFUSED name={open.Name} -- jas_layout_load returned the empty span channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
            return;
        }
        if (PanelList is null) { PanelList = JasCore.TakeString(JasCore.jas_panel_list()); }
        _dockName = open.Name;
        _dockAvailW = open.AvailW;
        _rightDockAvailW = open.AvailW;
        PublishLayout(layout, "open");
    }

    /// <summary>The engine keeps things in a folder (<see cref="KeepFolder"/>).</summary>
    private bool _kept;
    private System.Threading.Timer? _keepClock;

    /// <summary>
    /// Where the app keeps its arrangement and its open drawings: `SB_KEEP` when
    /// set, else the person's own application data in an installed app that was
    /// started by hand. Null, and nothing is kept, in a build tree and in a run
    /// that an `SB_` variable drives: such a run must find what the last one found.
    /// </summary>
    internal static string? KeepFolder()
    {
        var named = Environment.GetEnvironmentVariable("SB_KEEP");
        if (!string.IsNullOrWhiteSpace(named)) { return named; }
        return ForPerson ? System.IO.Path.Combine(LibraryRoot, "kept") : null;
    }

    /// <summary>
    /// A person uses this window: an installed app, and no `SB_` variable but
    /// `SB_KEEP`, which only says where. Then the title is the document's and the
    /// line of receipts at the foot is not shown; the harness reads both.
    /// </summary>
    internal static bool ForPerson { get; } = JasCore.IsInstalled
        && !Environment.GetEnvironmentVariables().Keys.Cast<string>()
            .Any(k => k.StartsWith("SB_", StringComparison.OrdinalIgnoreCase)
                   && !k.Equals("SB_KEEP", StringComparison.OrdinalIgnoreCase));

    private void KeepIn(string? folder)
    {
        if (folder is null) { return; }
        var dir = System.Text.Encoding.UTF8.GetBytes(folder);
        _kept = JasCore.jas_keep_in(_engine, dir, (nuint)dir.Length) == 1;
        _report($"{(_kept ? "" : "RUSTFAIL ")}KEEP IN kept={(_kept ? "true" : "false")} {Tids()}");
        if (!_kept) { return; }
        // Every 30 seconds, as the web page does (APP.md): a crash costs no more.
        var every = TimeSpan.FromSeconds(30);
        _keepClock = new System.Threading.Timer(_ =>
        {
            try { _queue.Add(new KeepCmd()); } catch (InvalidOperationException) { }
        }, null, every, every);
    }

    private string _dockName = "";
    private long _dockAvailW;

    /// <summary>Row 313: the right dock's current plan width, which a right-dock
    /// group with no width of its own opens at (DockWire.OpenWidth).</summary>
    private long _rightDockAvailW;

    /// <summary>
    /// Row 313: the right dock's plan width changed. Remember it for every later
    /// open of a right-dock key (a group that enters the dock after a widen), and
    /// re-plan each live right-dock key at it now.
    /// </summary>
    private void ApplyDockWidth(DockWidthCmd cmd)
    {
        _rightDockAvailW = cmd.AvailW;
        foreach (var key in _panes.Keys.Where(k => k.StartsWith("dock", StringComparison.Ordinal)).ToList())
        {
            ApplyPaneWidth(new PaneWidthCmd { Key = key, AvailW = cmd.AvailW });
        }
    }
    /// <summary>Every group's pane key and panels, anchored then floating, as last published.</summary>
    private List<(string Key, List<string> Panels)> _layoutGroups = new();

    /// <summary>
    /// Publish a layout the engine answered (FP-3 / FP-4a): the anchored groups
    /// as `dock{i}`, each floating group as `float{id}g{i}`, the snapshot the UI
    /// builds its frames from FIRST, then one pane per group on its active panel.
    /// A key no longer in the layout has its pane closed. `cause` is `open` for a
    /// load and `op` for a verb that changed the dock's structure.
    /// </summary>
    private void PublishLayout(string layout, string cause)
    {
        // The core refuses an empty group or an out-of-range `active`, so a reply
        // the strict reader refuses is a broken reply, refused by name.
        var read = LayoutWire.Dock(layout);
        var floating = LayoutWire.Floating(layout);
        var anchored = LayoutWire.AnchoredDocks(layout);
        if (read is null || floating is null || anchored is null)
        {
            _report($"RUSTFAIL DOCK UNREADABLE name={_dockName} cause={cause} -- the engine's layout {Tids()}");
            return;
        }
        var keyed = new List<(string Key, List<string> Panels, string Active)>();
        for (var i = 0; i < read.Groups.Count; i++)
        {
            var g = read.Groups[i];
            keyed.Add((DockPaneKey(i), g.Panels.ToList(), g.Panels[g.Active]));
        }
        foreach (var f in floating)
        {
            for (var i = 0; i < f.Groups.Count; i++)
            {
                var g = f.Groups[i];
                keyed.Add((LayoutWire.FloatKey(f.DockId, i), g.Panels.ToList(), g.Panels[g.Active]));
            }
        }
        // R1-4b S3: a Left or Bottom dock's groups are panes under their edge keys.
        keyed.AddRange(LayoutWire.EdgeKeyed(anchored));
        // Published FIRST, so the UI has built every group's frame before any
        // group's plan arrives (one thread, one dispatcher queue: in order).
        _dockTabs = read.Groups.Select(g => g.Panels.ToList()).ToList();
        _layoutGroups = keyed.Select(k => (k.Key, k.Panels)).ToList();
        Dock = new DockSnapshot(_dockName, layout, PanelList ?? "", cause);
        PostToUi(() => DockChanged?.Invoke());
        PublishPanes(layout, cause);
        var live = keyed.Select(k => k.Key).ToHashSet(StringComparer.Ordinal);
        foreach (var stale in _panes.Keys.Where(k => (k.StartsWith("dock", StringComparison.Ordinal)
                                                      || k.StartsWith("float", StringComparison.Ordinal)
                                                      || k.StartsWith("edge", StringComparison.Ordinal)) && !live.Contains(k)).ToList())
        {
            _panes.Remove(stale);
            _paneWidth.Remove(stale);
            Panes.TryRemove(stale, out _);
            _report($"PANE CLOSED key={stale} cause={cause} {Tids()}");
        }
        if (cause == "open")
        {
            _report($"DOCK OPEN name={_dockName} groups={read.Groups.Count} panels={read.Groups.Sum(g => g.Panels.Count)} {Tids()}");
        }
        else
        {
            _report($"DOCK LAYOUT name={_dockName} groups={read.Groups.Count} floating={floating.Count} "
                  + $"floating-groups={floating.Sum(f => f.Groups.Count)} cause={cause} {Tids()}");
        }
        foreach (var (key, _, active) in keyed)
        {
            ApplyPaneOpen(new PaneOpenCmd { Key = key, PanelId = active, AvailW = _dockAvailW });
        }
    }

    /// <summary>The key of the open pane showing this panel, or null.</summary>
    private string? PaneKeyOf(string panelId)
    {
        foreach (var (key, ch) in _panes)
        {
            if (string.Equals(ch.PanelId, panelId, StringComparison.Ordinal)) { return key; }
        }
        return null;
    }

    internal void OpenPanel(string panelId, long availW, string via) =>
        _queue.Add(new PanelOpenCmd { PanelId = panelId, AvailW = availW, Via = via });

    /// <summary>
    /// `jas_panel_list`'s bytes, read ONCE on the render thread at the first
    /// open and published before that open's plan (W2b-2). Null until then,
    /// and the empty string when the core refused.
    /// </summary>
    internal volatile string? PanelList;

    internal void PanelClick(PanelClickCmd click) => _queue.Add(click);

    internal void MenuAction(MenuActionCmd cmd) => _queue.Add(cmd);

    internal void PanelMenu(PanelMenuCmd cmd) => _queue.Add(cmd);

    internal void RowMenu(RowMenuCmd cmd) => _queue.Add(cmd);

    /// <summary>The field over an artboard's name has come, moved or gone: `jas_name_field`'s answer, on the UI thread.</summary>
    internal Action<string>? NameFieldChanged { get; set; }

    private string _nameFieldLast = "";

    private void TellNameField()
    {
        if (_engine == IntPtr.Zero) { return; }
        var now = JasCore.TakeString(JasCore.jas_name_field(_engine));
        if (now == _nameFieldLast) { return; }
        _nameFieldLast = now;
        PostToUi(() => NameFieldChanged?.Invoke(now));
    }

    /// <summary>A panel's row that should be scrolled to: the panel and the row's plan path, on the UI thread.</summary>
    internal Action<string, string>? RowToShow { get; set; }

    /// <summary>Queue what a hand does that drags rows of a panel.</summary>
    internal void RowDrag(RowDragCmd cmd) => _queue.Add(cmd);

    internal void LayoutOp(LayoutOpCmd cmd) => _queue.Add(cmd);

    internal void EdgeRects(EdgeRectsCmd cmd) => _queue.Add(cmd);

    internal void PaneWidth(PaneWidthCmd cmd) => _queue.Add(cmd);

    /// <summary>Row 313: queue the right dock's new plan width.</summary>
    internal void DockWidth(DockWidthCmd cmd) => _queue.Add(cmd);

    internal void McpAttach(bool attached) => _queue.Add(new McpAttachCmd { Attached = attached });

    internal void McpLine(byte[] line) => _queue.Add(new McpLineCmd { Line = line });

    internal void McpDecide(bool accept, string via) => _queue.Add(new McpDecideCmd { Accept = accept, Via = via });

    /// <summary>(A) W1b: the bytes owed to the agent client, raised on the RENDER thread; the pipe's outbox writes them.</summary>
    internal Action<byte[]>? McpOut { get; set; }

    /// <summary>(A) W1b: what the accept bar shows changed, on the UI thread.</summary>
    internal Action<McpWire.PendingRead>? McpPendingChanged { get; set; }

    private bool _mcpAttached;
    private (string Id, string Name)? _mcpShown;

    /// <summary>A client came or went. On arrival the engine starts a fresh session for it.</summary>
    private void ApplyMcpAttach(McpAttachCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        _mcpAttached = cmd.Attached;
        if (!cmd.Attached)
        {
            _report($"MCP DETACHED {Tids()}");
            return;
        }
        var rc = JasCore.jas_mcp_attach(_engine);
        _report(rc == 1 ? $"MCP ATTACHED {Tids()}" : $"RUSTFAIL MCP ATTACH REFUSED rc={rc} {Tids()}");
        ApplyMcpPending();
    }

    /// <summary>One client line: the engine's reply (and what changed outside the session) goes back as it is.</summary>
    private void ApplyMcpLine(McpLineCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        var answer = JasCore.jas_mcp_handle(_engine, cmd.Line, (nuint)cmd.Line.Length);
        McpWrite(answer, "line", cmd.Line.Length);
        ApplyMcpPending();
    }

    /// <summary>The artist's Accept or Reject: the client is told the proposal's fate.</summary>
    private void ApplyMcpDecide(McpDecideCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        var shown = _mcpShown;
        var answer = cmd.Accept ? JasCore.jas_mcp_accept(_engine) : JasCore.jas_mcp_reject(_engine);
        McpWrite(answer, cmd.Accept ? "accept" : "reject");
        // jas 861 Low: a decide with nothing pending decided nothing; it is
        // said so, never written as an ACCEPTED of no proposal.
        _report(shown is { } s
            ? $"PROPOSAL {(cmd.Accept ? "ACCEPTED" : "REJECTED")} id={s.Id} via={cmd.Via} {Tids()}"
            : $"PROPOSAL DECIDE IGNORED {(cmd.Accept ? "accept" : "reject")} via={cmd.Via} -- nothing pending {Tids()}");
        ApplyMcpPending();
    }

    /// <summary>Hand an engine answer to the pipe and say what crossed: `MCP OUT cause= in-bytes= lines= bytes=`.</summary>
    private void McpWrite(JasCore.JasBytes answer, string cause, int inBytes = 0)
    {
        var text = JasCore.TakeString(answer);
        var lines = 0;
        foreach (var c in text) { if (c == '\n') { lines++; } }
        if (text.Length > 0 && _mcpAttached) { McpOut?.Invoke(System.Text.Encoding.UTF8.GetBytes(text)); }
        // An observe that owed nothing is quiet: it runs on every editing drain.
        if (cause == "observe" && lines == 0) { return; }
        _report($"MCP OUT cause={cause} in-bytes={inBytes} lines={lines} bytes={System.Text.Encoding.UTF8.GetByteCount(text)} {Tids()}");
    }

    /// <summary>Re-read what the bar shows; a change writes its row and goes to the UI.</summary>
    private void ApplyMcpPending()
    {
        var json = JasCore.TakeString(JasCore.jas_mcp_pending(_engine));
        var read = McpWire.Pending(json);
        if (read.Why is not null)
        {
            _report($"RUSTFAIL MCP PENDING UNREADABLE -- {read.Why} {Tids()}");
            return;
        }
        (string Id, string Name)? now = read.Id is null ? null : (read.Id, read.Name!);
        if (McpWire.BarRow(_mcpShown, now) is { } row) { _report($"{row} {Tids()}"); }
        _mcpShown = now;
        PostToUi(() => McpPendingChanged?.Invoke(read));
    }

    /// <summary>Q-flask-2: each edge group's own plan width, by pane key; honoured by every open of that key.</summary>
    private readonly Dictionary<string, long> _paneWidth = new(StringComparer.Ordinal);

    /// <summary>Q-flask-2: remember the width, and re-plan the pane's current panel if it is open at another.</summary>
    private void ApplyPaneWidth(PaneWidthCmd cmd)
    {
        _paneWidth[cmd.Key] = cmd.AvailW;
        if (_panes.TryGetValue(cmd.Key, out var ch) && ch.AvailW != cmd.AvailW)
        {
            ApplyPaneOpen(new PaneOpenCmd { Key = cmd.Key, PanelId = ch.PanelId, AvailW = cmd.AvailW });
        }
    }

    /// <summary>Raised on the UI thread with the ask (its cell and cause) and `jas_layout_edge_rects`'s answer.</summary>
    internal Action<EdgeRectsCmd, string>? EdgeRectsChanged { get; set; }

    /// <summary>
    /// R1-4b S2 (jas 823): the engine's edge-dock rects over the cell, asked
    /// with the cell every time (never stored). A refusal is a row with the
    /// channel; an answer is written as `EDGE RECTS` and posted to the UI.
    /// </summary>
    private void ApplyEdgeRects(EdgeRectsCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        var cell = System.Text.Encoding.UTF8.GetBytes(LayoutWire.EdgeCell(0, 0, cmd.W, cmd.H, cmd.W, cmd.H));
        var answer = JasCore.TakeString(JasCore.jas_layout_edge_rects(_engine, cell, (nuint)cell.Length));
        var size = string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{cmd.W:0.##}x{cmd.H:0.##}");
        if (answer.Length == 0)
        {
            var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL EDGE RECTS REFUSED cell={size} cause={cmd.Cause} channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
            return;
        }
        var rects = LayoutWire.EdgeRects(answer);
        _report($"EDGE RECTS cell={size} {(rects is null ? "unreadable" : LayoutWire.EdgeRectsRow(rects))} cause={cmd.Cause} {Tids()}");
        PostToUi(() => EdgeRectsChanged?.Invoke(cmd, answer));
    }

    /// <summary>Queue the panes' room, or what a hand does to them.</summary>
    internal void LayPanes(PanesCmd cmd) => _queue.Add(cmd);

    /// <summary>The panes' room and the engine's answer for it, on the UI thread.</summary>
    internal Action<double, double, string>? PanesLaid { get; set; }

    /// <summary>The room last asked for; null while the window is three columns.</summary>
    private (double W, double H)? _roomAsked;
    private string _panesLast = "";

    /// <summary>Ask the engine for the panes, and hand the answer on: always, or when it is another than the last.</summary>
    private void LayPanes(PanesCmd cmd, bool always)
    {
        if (_engine == IntPtr.Zero) { return; }
        var req = System.Text.Encoding.UTF8.GetBytes(PanesWire.Ask(cmd.W, cmd.H, cmd.Hand, cmd.Pane, cmd.At, cmd.X, cmd.Y));
        var answer = JasCore.TakeString(JasCore.jas_panes(_engine, req, (nuint)req.Length));
        if (answer.Length == 0 || (!always && answer == _panesLast)) { return; }
        _panesLast = answer;
        PostToUi(() => PanesLaid?.Invoke(cmd.W, cmd.H, answer));
    }

    /// <summary>Raised on the UI thread with a verb's group key, via and the
    /// layout the engine answered (`jas_layout_state`'s JSON).</summary>
    internal Action<string, string, string>? LayoutChanged { get; set; }

    /// <summary>Finding 1 (#771): a reply's timer acts, on the UI thread:
    /// (panel, widget, plan path, acts).</summary>
    internal Action<string, string, string?, IReadOnlyList<TimerWire.Act>>? TimersRequested { get; set; }

    /// <summary>A tick's answer, on the UI thread: (panel, widget, opened).</summary>
    internal Action<string, string, bool>? TimerAnswered { get; set; }

    /// <summary>
    /// A layout verb, run in the engine (FP-3). Every outcome is a row: a refusal
    /// is `RUSTFAIL DOCK OP REFUSED` with the channel, never a silent no-op; an
    /// answer is posted to the UI to draw.
    /// </summary>
    private void ApplyLayoutOp(LayoutOpCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        var op = System.Text.Encoding.UTF8.GetBytes(cmd.Op);
        var answer = JasCore.TakeString(JasCore.jas_layout_apply(_engine, op, (nuint)op.Length));
        if (answer.Length == 0)
        {
            var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            _report($"RUSTFAIL DOCK OP REFUSED group={cmd.Group} via={cmd.Via} channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
            return;
        }
        // A verb that changed WHICH panels sit in WHICH group (a detach, a
        // redock) re-indexes `dock{i}`, so the dock is republished whole; a
        // collapse, a move or a raise keeps every key's panels and is drawn in
        // place (compared as a map: a raise reorders the z-sorted floating list).
        var before = _layoutGroups;
        var read = LayoutWire.Dock(answer);
        var floating = LayoutWire.Floating(answer);
        var anchored = LayoutWire.AnchoredDocks(answer);
        var after = read is null || floating is null || anchored is null ? null
            : read.Groups.Select((g, i) => (Key: DockPaneKey(i), Panels: g.Panels.ToList()))
                .Concat(floating.SelectMany(f => f.Groups.Select((g, i) => (Key: LayoutWire.FloatKey(f.DockId, i), Panels: g.Panels.ToList()))))
                .Concat(LayoutWire.EdgeKeyed(anchored).Select(k => (k.Key, k.Panels)))
                .ToList();
        var same = LayoutWire.SameStructure(before, after);
        if (!same)
        {
            PublishLayout(answer, "op");
            return;
        }
        var g = cmd.Group; var v = cmd.Via;
        PostToUi(() => LayoutChanged?.Invoke(g, v, answer));
    }

    /// <summary>Raised on the UI thread with a READ's group, panel, via and rows
    /// (`jas_panel_menu`'s JSON), for the window to draw the flyout.</summary>
    internal Action<string, string, string, string>? PanelMenuRead { get; set; }

    /// <summary>Row 257 D4: raised on the UI thread with a row menu READ's panel,
    /// row path and entries (`jas_panel_row_menu`'s JSON), for the pane to draw.</summary>
    internal Action<string, string, string>? RowMenuRead { get; set; }

    /// <summary>
    /// Row 257 D4: a row's context menu, READ in the engine. Every outcome is a
    /// row: `ROW MENU READ` names the counts and the disabled indices, `ROW MENU
    /// REFUSED` the channel; never a silent no-op. It reads only: a pick is a
    /// panel click (<see cref="PanelClickCmd.MenuIndex"/>).
    /// </summary>
    private void ApplyRowMenu(RowMenuCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return; }
        var head = $"panel={cmd.PanelId} path={cmd.Path} via={cmd.Via}";
        var pid = System.Text.Encoding.UTF8.GetBytes(cmd.PanelId);
        var path = System.Text.Encoding.UTF8.GetBytes(cmd.Path);
        var json = JasCore.TakeString(JasCore.jas_panel_row_menu(_engine, pid, (nuint)pid.Length, path, (nuint)path.Length));
        var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        if (json.Length == 0)
        {
            _report($"ROW MENU REFUSED {head} channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
            return;
        }
        var rows = RowMenuWire.Parse(json);
        var off = rows.Where(r => !r.Separator && !r.Enabled).Select(r => r.Index.ToString(System.Globalization.CultureInfo.InvariantCulture));
        _report($"ROW MENU READ {head} items={rows.Count(r => !r.Separator)} separators={rows.Count(r => r.Separator)} "
              + $"disabled=[{string.Join(",", off)}] {Tids()}");
        var p = cmd.PanelId; var at = cmd.Path;
        PostToUi(() => RowMenuRead?.Invoke(p, at, json));
    }

    /// <summary>One thing that a hand does with a panel's rows. True when the drawing changed.</summary>
    private bool ApplyRowDrag(RowDragCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var ask = System.Text.Encoding.UTF8.GetBytes(cmd.Ask);
        var answer = JasCore.TakeString(JasCore.jas_row_drag(_engine, ask, (nuint)ask.Length));
        if (!cmd.Over) { _report($"ROW DRAG {cmd.Ask} told={answer} {Tids()}"); }
        PostToUi(() => cmd.Told?.Invoke(answer));
        if (RowWire.Read(answer) is { DocChanged: true })
        {
            DirtyFromModel();
            ApplyMenuRefresh("panel");
        }
        // The canvas frames the artboard whose row a drag has just selected.
        return !cmd.Over;
    }

    /// <summary>
    /// A panel menu, READ or RUN in the engine. Every outcome is a row: `PANEL
    /// MENU READ` names the count and which rows the core checked; a run writes
    /// `PANEL MENU RAN` or `PANEL MENU REFUSED` with the channel, never a silent
    /// no-op; a run re-reads the menus and every pane, as a click does.
    /// </summary>
    private bool ApplyPanelMenu(PanelMenuCmd cmd)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var head = $"group={cmd.Group} panel={cmd.PanelId}";
        if (cmd.Index < 0)
        {
            var pid = System.Text.Encoding.UTF8.GetBytes(cmd.PanelId);
            var rowsJson = JasCore.TakeString(JasCore.jas_panel_menu(_engine, pid, (nuint)pid.Length));
            var ch = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
            if (rowsJson.Length == 0)
            {
                _report($"PANEL MENU REFUSED {head} read channel={(ch.Length == 0 ? "(clear)" : ch)} {Tids()}");
                return false;
            }
            var rows = PanelMenuWire.Parse(rowsJson);
            var on = rows.Where(r => r.Checked == true).Select(r => r.Index.ToString(System.Globalization.CultureInfo.InvariantCulture));
            _report($"PANEL MENU READ {head} via={cmd.Via} items={rows.Count(r => r.Kind == "item")} "
                  + $"separators={rows.Count(r => r.Kind == "separator")} checked=[{string.Join(",", on)}] {Tids()}");
            var g = cmd.Group; var p = cmd.PanelId; var v = cmd.Via;
            PostToUi(() => PanelMenuRead?.Invoke(g, p, v, rowsJson));
            return false;
        }
        var runHead = cmd.Row >= 0
            ? $"{head} index={cmd.Index} row={cmd.Row} via={cmd.Via}"
            : $"{head} index={cmd.Index} via={cmd.Via}";
        var json = System.Text.Encoding.UTF8.GetBytes(PanelMenuWire.RunJson(cmd.PanelId, cmd.Index, cmd.Row));
        var reply = JasCore.TakeString(JasCore.jas_dispatch_action(_engine, json, (nuint)json.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        if (reply.Length == 0)
        {
            _report(channel.Length == 0
                ? $"RUSTFAIL PANEL MENU SILENT {runHead} -- an empty reply and an empty error channel {Tids()}"
                : $"PANEL MENU REFUSED {runHead} channel={channel} {Tids()}");
            return false;
        }
        bool docChanged;
        int changedRows;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            docChanged = doc.RootElement.GetProperty("doc_changed").GetBoolean();
            changedRows = doc.RootElement.GetProperty("changed").GetArrayLength();
            OpenNamedDialog(doc.RootElement, runHead);
            ApplyRemoveTab(reply, runHead);
            ApplyCloseWindow(reply, runHead);
            ApplyClipboardWrite(reply, runHead);
            ApplyExportPdf(reply, runHead);
            ApplyLayoutReply(reply, runHead);
            ApplySaveThen(reply, runHead);
            ApplyLibraryWrites(reply, runHead);
            ApplyMenuPopup(reply, runHead, null);
            if (ActWire.PickScreenColor(reply)) { PostToUi(() => ScreenColorWanted?.Invoke()); }
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL PANEL MENU REPLY UNREADABLE {runHead} {ex.GetType().Name} {Tids()}");
            return false;
        }
        DirtyFromModel();
        ApplyMenuRefresh("panel-menu");
        ApplyPanelRefresh("panel-menu");
        ApplyPanesRefresh("panel-menu");
        _panelStale = false;
        _report($"PANEL MENU RAN {runHead} outcome={(channel.Length == 0 ? "changed" : "unchanged")} "
              + $"changed-rows={changedRows} doc-changed={(docChanged ? "true" : "false")} "
              + $"channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}");
        // Enter Isolation Mode fades the rest and leaves the document as it was.
        return PanelWire.PanelEventRepaints(docChanged, channel);
    }

    /// <summary>
    /// A menu item's action, run by the ENGINE (`jas_dispatch_action`). A refusal
    /// is written by its class (an action the spec gives only a `log:`, a dialog
    /// the shell does not build, an effect no engine runs), never as a silent
    /// no-op; a run re-reads the menus and every pane, as a click does. Returns
    /// true when the action ran, so the canvas repaints.
    /// </summary>
    private bool ApplyMenuAction(MenuActionCmd cmd)
    {
        _menuDeferred = false;
        if (_engine == IntPtr.Zero) { return false; }
        var head = $"item={cmd.ItemId} action={cmd.Action}{(cmd.Row is { } n ? $" row={n}" : "")}";
        var request = cmd.Whole ?? MenuWire.Request(cmd.ItemId, cmd.Row);
        if (cmd.ClipboardCarried) { request = ActWire.WithClipboard(request, cmd.Clipboard); }
        var json = System.Text.Encoding.UTF8.GetBytes(request);
        var reply = JasCore.TakeString(JasCore.jas_dispatch_action(_engine, json, (nuint)json.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));
        if (reply.Length == 0)
        {
            var itemId = cmd.ItemId; var action = cmd.Action;
            if (ClipboardAsked(channel, cmd.ClipboardCarried, head, text => _queue.Add(
                    new MenuActionCmd { ItemId = itemId, Action = action, ClipboardCarried = true, Clipboard = text })))
            {
                _menuDeferred = true;
                return false;
            }
            _report(channel.Length == 0
                ? $"RUSTFAIL MENU ACTION SILENT {head} -- an empty reply and an empty error channel {Tids()}"
                : $"MENU ACTION REFUSED {head} channel={channel} {Tids()}");
            return false;
        }
        bool docChanged;
        int changedRows;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            docChanged = doc.RootElement.GetProperty("doc_changed").GetBoolean();
            changedRows = doc.RootElement.GetProperty("changed").GetArrayLength();
            OpenNamedDialog(doc.RootElement, head);
            ApplyRemoveTab(reply, head);
            ApplyCloseWindow(reply, head);
            ApplyClipboardWrite(reply, head);
            ApplyExportPdf(reply, head);
            ApplyLayoutReply(reply, head);
            ApplySaveThen(reply, head);
            ApplyLibraryWrites(reply, head);
            ApplyMenuPopup(reply, head, null);
        }
        catch (Exception ex)
        {
            _report($"RUSTFAIL MENU ACTION REPLY UNREADABLE {head} {ex.GetType().Name} {Tids()}");
            return false;
        }
        DirtyFromModel();
        ApplyMenuRefresh("menu");
        ApplyPanelRefresh("menu");
        ApplyPanesRefresh("menu");
        _panelStale = false;
        _report($"MENU ACTION RAN {head} outcome={(channel.Length == 0 ? "changed" : "unchanged")} "
              + $"changed-rows={changedRows} doc-changed={(docChanged ? "true" : "false")} "
              + $"channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}");
        // TRUE WHEN IT RAN, not only when the document changed: View > Zoom In,
        // Zoom Out and the Fits change the view and nothing else, and returning
        // `docChanged` left them unpainted until the next pointer move (flask,
        // the 10-30 feel sitting's build, measured without SB_PROBE, whose own
        // read repainted and hid it). One frame per menu choice costs nothing.
        return true;
    }

    /// <summary>Queue Q6's replay on <paramref name="widget"/> (W2-6). See <see cref="ApplyPanelSynth"/>.</summary>
    internal void PanelSynth(string panelId, string widget) =>
        _queue.Add(new PanelSynthCmd { PanelId = panelId, Widget = widget });

    /// <summary>Queue W2b-3's value replay. See <see cref="ApplyPanelValueSynth"/>.</summary>
    internal void PanelValueSynth(string panelId, string commit, string text, string press) =>
        _queue.Add(new PanelValueSynthCmd { PanelId = panelId, Commit = commit, Text = text, Press = press });

    /// <summary>
    /// Read the plan and publish it. Returns the plan bytes, or null on a refusal
    /// (which is reported here, by name).
    ///
    /// ⛔ AN EMPTY SPAN IS A REFUSAL THE CORE MAKES BY NAME (a null handle, bad
    /// UTF-8, an unknown panel), never "a panel with nothing in it".
    /// </summary>
    private string? ApplyPanelRefresh(string cause)
    {
        if (_engine == IntPtr.Zero || _panelId is null) { return null; }
        var id = System.Text.Encoding.UTF8.GetBytes(_panelId);
        var plan = JasCore.TakeString(
            JasCore.jas_panel_plan(_engine, id, (nuint)id.Length, _panelAvailW, 0));
        if (plan.Length == 0)
        {
            _report($"RUSTFAIL PANEL REFUSED panel={_panelId} cause={cause} -- jas_panel_plan "
                  + $"returned the empty span {Tids()}");
            return null;
        }
        _panelSeq++;
        Panel = new PanelSnapshot(_panelId, plan, _panelSeq, cause);
        // Published FIRST, announced second, exactly as the menu is.
        PostToUi(() => PanelChanged?.Invoke());
        return plan;
    }

    /// <summary>
    /// Open a panel. The receipt row carries what the plan holds and what the
    /// open cost at the boundary.
    ///
    /// `crossings` is the core's own count across the open, read from the
    /// counter dump on either side. The dump itself is not a counted crossing,
    /// but releasing its span IS (`jas_free`), so the first dump's release is
    /// subtracted: what remains is the plan call and its release, which is 2 on
    /// a healthy open. `bytes` is `jas_panel_plan`'s own outbound total.
    /// </summary>
    private void ApplyPanelOpen(PanelOpenCmd open)
    {
        if (_engine == IntPtr.Zero)
        {
            // NAMED: an open queued before the engine exists would otherwise
            // leave an empty pane over a healthy status line.
            _report($"RUSTFAIL PANEL REFUSED panel={open.PanelId} cause=open -- no engine {Tids()}");
            return;
        }
        _panelId = open.PanelId;
        _panelAvailW = open.AvailW;

        // ⛔ READ BEFORE THE COUNTER WINDOW, NOT INSIDE IT. The open row's
        // `crossings=` is the plan call and its release, and Q6.2 requires 2;
        // the list's call and release inside the window would read 4 on the
        // first open and 2 on every later one.
        if (PanelList is null)
        {
            var list = JasCore.TakeString(JasCore.jas_panel_list());
            if (list.Length == 0)
            {
                _report($"RUSTFAIL PANEL LIST REFUSED -- jas_panel_list returned the empty span, "
                      + $"so the pane offers no other panel {Tids()}");
            }
            PanelList = list;
        }

        var before = BoundaryTotals();
        var plan = ApplyPanelRefresh("open");
        var after = BoundaryTotals();
        if (plan is null) { return; }

        var crossings = before.Crossings < 0 || after.Crossings < 0
            ? "UNREADABLE"
            : (after.Crossings - before.Crossings - 1).ToString();
        var bytes = before.PlanBytesOut < 0 || after.PlanBytesOut < 0
            ? "UNREADABLE"
            : (after.PlanBytesOut - before.PlanBytesOut).ToString();
        _report($"PANEL OPEN panel={open.PanelId} via={open.Via} avail-w={open.AvailW} {PlanReading(plan)} "
              + $"crossings={crossings} bytes={bytes} plan-bytes={System.Text.Encoding.UTF8.GetByteCount(plan)} "
              + $"seq={_panelSeq} {Tids()}");
    }

    /// <summary>
    /// `leaves=… chrome=… containers=… unjoined=… withheld=… icons=… icons-missing=… height=…`
    /// from a plan, or `plan=UNPARSEABLE`. Counted, never assumed: a plan that
    /// crossed with an empty list must read as zero, not as absent.
    /// </summary>
    private static string PlanReading(string plan)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(plan);
            var root = doc.RootElement;
            int Count(string list) =>
                root.TryGetProperty(list, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.Array
                    ? v.GetArrayLength()
                    : -1;
            var icons = root.TryGetProperty("icons", out var ic)
                        && ic.ValueKind == System.Text.Json.JsonValueKind.Object
                ? ic.EnumerateObject().Count()
                : -1;
            var height = root.TryGetProperty("height", out var h)
                         && h.ValueKind == System.Text.Json.JsonValueKind.Number
                ? h.GetInt64().ToString()
                : "?";
            return $"leaves={Count("leaves")} chrome={Count("chrome")} containers={Count("containers")} "
                 + $"unjoined={Count("unjoined")} withheld={Count("withheld")} icons={icons} "
                 + $"icons-missing={Count("icons_missing")} height={height}";
        }
        catch (Exception ex)
        {
            return $"plan=UNPARSEABLE({ex.GetType().Name})";
        }
    }

    /// <summary>`(crossings, jas_panel_plan bytes_out)` from the counter dump, or -1s.</summary>
    private static (long Crossings, long PlanBytesOut) BoundaryTotals()
    {
        try
        {
            var json = JasCore.TakeString(JasCore.jas_instr_counters_json());
            if (json.Length == 0) { return (-1, -1); }
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var crossings = doc.RootElement.GetProperty("crossings").GetInt64();
            long planOut = -1;
            foreach (var row in doc.RootElement.GetProperty("per_fn").EnumerateArray())
            {
                if (row.GetProperty("fn").GetString() == "jas_panel_plan")
                {
                    planOut = row.GetProperty("bytes_out").GetInt64();
                }
            }
            return (crossings, planOut);
        }
        catch (Exception)
        {
            return (-1, -1);
        }
    }

    /// <summary>
    /// Run one click through the engine and report what the CORE said.
    ///
    /// Four outcomes, each its own row:
    ///   * a REFUSAL -- the empty span, with the class and detail from
    ///     `jas_last_error_json` (`Disabled`, `PlatformEffect`, ...). Nothing ran.
    ///   * `Unchanged` -- a normal reply AND the class in the error channel.
    ///   * a CHANGE -- a normal reply and a clear channel.
    ///   * ⛔ SILENCE -- the empty span and an empty channel. The core promises
    ///     never to do this, so it is a RUSTFAIL, never read as any of the above.
    ///
    /// Returns true when the canvas must repaint (<see cref="PanelWire.PanelEventRepaints"/>):
    /// the document moved, or the engine answered changed (row 185, mask isolation).
    /// </summary>
    private bool ApplyPanelClick(PanelClickCmd click)
    {
        if (_engine == IntPtr.Zero) { return false; }
        var head = ClickHead(click);
        var paneKey = PaneKeyOf(click.PanelId);
        if (paneKey is null && !string.Equals(click.PanelId, _panelId, StringComparison.Ordinal))
        {
            // A person used a control of the pane they were LOOKING AT, and the
            // selector's open ran first. Its reply rows could not be checked
            // against the plan now open, and the panel it names is no longer
            // shown, so it is dropped and said so, never run.
            _report($"PANEL CLICK DROPPED {head} -- the pane opened '{_panelId ?? "(none)"}' "
                  + $"before this ran {Tids()}");
            return false;
        }
        var id = System.Text.Encoding.UTF8.GetBytes(click.PanelId);
        var ev = PanelEventJson(click);
        var reply = JasCore.TakeString(
            JasCore.jas_panel_behavior(_engine, id, (nuint)id.Length, ev, (nuint)ev.Length));
        var channel = JasCore.TakeString(JasCore.jas_last_error_json(_engine));

        if (reply.Length == 0)
        {
            // Finding 1 (#771): an empty answer to a tick (StaleTimer: cancelled,
            // or raced by the release) leaves the slot's click alone. A failed
            // tick answers the same, so a held click is never held forever.
            if (click.Event == "timer") { AnswerTick(click, opened: false); }
            if (channel.Length == 0)
            {
                _report($"RUSTFAIL PANEL CLICK SILENT {head} -- "
                      + $"an empty reply and an empty error channel {Tids()}");
                return false;
            }
            // Row 257 D3: a secondary press on a row that is already selected
            // runs nothing by design (layers.yaml), so it is INERT, never a refusal.
            if (click.Event == "secondary_press" && channel.Contains("\"EmptyBehavior\"", StringComparison.Ordinal))
            {
                _report($"PANEL CLICK INERT {head} -- the row is already selected; the menu acts on the selection {Tids()}");
                return false;
            }
            _report($"PANEL CLICK REFUSED {head} channel={channel} {Tids()}");
            return false;
        }

        bool docChanged;
        int changedRows;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            docChanged = doc.RootElement.GetProperty("doc_changed").GetBoolean();
            changedRows = doc.RootElement.GetProperty("changed").GetArrayLength();
            OpenNamedDialog(doc.RootElement, head, new DialogOpener(click.PanelId, click.Widget, click.Path));
            ApplyRemoveTab(reply, head);
            ApplyCloseWindow(reply, head);
            ApplyClipboardWrite(reply, head);
            ApplyExportPdf(reply, head);
            ApplyLayoutReply(reply, head);
            ApplySaveThen(reply, head);
            ApplyLibraryWrites(reply, head);
            ApplyMenuPopup(reply, head, new DialogOpener(click.PanelId, click.Widget, click.Path));
            ApplyTimers(reply, click, head);
            // A non-empty answer to a tick: the engine ran the timer's effects
            // (the flyout opened), so this press's click is dropped.
            if (click.Event == "timer") { AnswerTick(click, opened: true); }
        }
        catch (Exception ex)
        {
            if (click.Event == "timer") { AnswerTick(click, opened: false); }
            _report($"RUSTFAIL PANEL CLICK REPLY UNREADABLE {head} {ex.GetType().Name} {Tids()}");
            return false;
        }

        DirtyFromModel();
        ApplyMenuRefresh("panel");
        // The plan is re-read NOW, not at the end of the drain, because the
        // reply's rows are checked against it and a later command in the same
        // drain could move the values first.
        // Both panes are re-read: a toolbar click moves the toolbar's checks, and
        // a dock click can move what the toolbar shows (and the reverse). The
        // reply's rows are checked against the plan of the pane that was clicked.
        var dockPlan = ApplyPanelRefresh(click.Event);
        var panePlans = ApplyPanesRefresh(click.Event);
        _panelStale = false;
        var plan = paneKey is null ? dockPlan : panePlans.GetValueOrDefault(paneKey);
        var (mismatch, hiddenRows) = plan is null ? ("UNCHECKED", 0) : PanelWire.CheckDelta(reply, plan, click.PanelId);
        var outcome = channel.Length == 0 ? "changed" : "unchanged";
        var row = $"PANEL CLICK {head} outcome={outcome} "
                + $"changed-rows={changedRows} doc-changed={(docChanged ? "true" : "false")} "
                + $"delta-mismatch={mismatch} delta-hidden={hiddenRows} channel={(channel.Length == 0 ? "(clear)" : channel)} {Tids()}";
        _report(mismatch == "0" ? row : $"RUSTFAIL {row}");
        return PanelWire.PanelEventRepaints(docChanged, channel);
    }

    /// <summary>
    /// ⭐ Q6's SYNTHETIC ARM (W2-6): the whole click sequence, replayed here on
    /// the render thread, with a hash of the canvas between every step.
    ///
    ///   SYNTH-H0   the document as opened; nothing is selected
    ///   click      `via=synth:no-selection` -- the core refuses it (Disabled)
    ///   SYNTH-H0B
    ///   op         `select_all` (selection-only, never an undo step)
    ///   SYNTH-HS
    ///   click      `via=synth:click` -- the behavior runs
    ///   SYNTH-H1
    ///   click      `via=synth:again` -- the selection is already aligned
    ///   SYNTH-H1B
    ///   op         `undo`
    ///   SYNTH-H2
    ///
    /// then ONE `PANEL SYNTH DONE` row carrying `selected=` and the core's
    /// document digest at each hash, as `doc-sha=h0/h0b/hs/h1/h1b/h2`.
    ///
    /// ⛔ IT DECIDES NOTHING. Every click goes through <see cref="ApplyPanelClick"/>
    /// and every op through <see cref="ApplyOpAndRefresh"/> -- the methods a
    /// person's click and Ctrl+Z reach -- and each writes its own row. Whether
    /// the hashes SHOULD move is the harness's question
    /// (`Get-SbPaneVerdicts`), never this method's. The two op envelopes are
    /// literals from the shell's action table, as the abi probe's are.
    ///
    /// ⛔ AND THE DIGEST IS A SECOND METHOD, NOT DECORATION. A pixel hash can
    /// agree for a reason that has nothing to do with the document (a paint
    /// that drew nothing twice); the core's own serialization cannot.
    ///
    /// ⚠️ WHAT IT DOES NOT DRIVE: the Ctrl+Z KEY and a real mouse. The undo
    /// here reaches the same method the key's command does, and the key itself
    /// is the hands row's (P5′).
    /// </summary>
    private void ApplyPanelSynth(PanelSynthCmd cmd)
    {
        var head = $"panel={cmd.PanelId} widget={cmd.Widget}";
        var refusal = SynthRefusal(cmd.PanelId, cmd.Widget);
        if (refusal is not null)
        {
            _report($"RUSTFAIL PANEL SYNTH REFUSED {head} -- {refusal} {Tids()}");
            return;
        }

        try
        {
            var docs = new List<string>();
            void Step(string label)
            {
                PaintAndHash(label);
                var json = JasCore.TakeString(JasCore.jas_document_json(_engine));
                docs.Add(json.Length == 0 ? "EMPTY" : Sha256Of(json));
            }
            PanelClickCmd Click(string via) =>
                new() { PanelId = cmd.PanelId, Widget = cmd.Widget, Via = via };

            Step("SYNTH-H0");
            ApplyPanelClick(Click("synth:no-selection"));
            Step("SYNTH-H0B");
            ApplyOpAndRefresh(new OpCmd { OpJson = "{\"op\":\"select_all\"}", Label = "synth-select-all" });
            var selected = JasCore.jas_selection_len(_engine);
            // The plan a person would see now: the op marked it stale.
            if (_panelStale) { _panelStale = false; ApplyPanelRefresh("synth"); }
            Step("SYNTH-HS");
            ApplyPanelClick(Click("synth:click"));
            Step("SYNTH-H1");
            ApplyPanelClick(Click("synth:again"));
            Step("SYNTH-H1B");
            ApplyOpAndRefresh(new OpCmd { OpJson = "{\"op\":\"undo\"}", Label = "synth-undo" });
            if (_panelStale) { _panelStale = false; ApplyPanelRefresh("synth"); }
            Step("SYNTH-H2");

            _report($"PANEL SYNTH DONE {head} selected={selected} "
                  + $"doc-sha={string.Join("/", docs)} {Tids()}");
        }
        catch (Exception ex)
        {
            // NAMED: a sequence that died half way must not leave the harness
            // waiting on a row that is never coming.
            _report($"RUSTFAIL PANEL SYNTH THREW {head} {ex.GetType().Name}: {ex.Message} {Tids()}");
        }
    }

    /// <summary>
    /// Why a replay cannot run on <paramref name="panelId"/> with these widget
    /// ids, or null when it can. Shared by Q6's replay and W2b-3's, so both
    /// refuse the same things in the same words.
    ///
    /// ⛔ AN ID THE OPEN PLAN DOES NOT HOLD IS NAMED, WITH THE IDS IT DOES
    /// HOLD: a typo in a knob must not read as a click the core refused. With
    /// more than one widget, the refusal says which one.
    /// </summary>
    private string? SynthRefusal(string panelId, params string[] widgets)
    {
        if (_engine == IntPtr.Zero) { return "no engine"; }
        if (!string.Equals(_panelId, panelId, StringComparison.Ordinal))
        {
            return $"the open panel is '{_panelId ?? "(none)"}'";
        }
        if (Panel is not { } snap) { return "no plan has been published"; }
        var ids = PlanWidgetIds(snap.PlanJson);
        if (ids is null) { return "the published plan does not parse"; }
        foreach (var widget in widgets)
        {
            if (ids.Contains(widget)) { continue; }
            var which = widgets.Length > 1 ? $"'{widget}': " : "";
            return $"{which}no leaf of the open plan has that id; it has {ids.Count}: "
                 + string.Join(",", ids.OrderBy(i => i, StringComparer.Ordinal));
        }
        return null;
    }

    /// <summary>
    /// ⭐ W2b-3's VALUE REPLAY: two commits and two presses on the open panel,
    /// replayed here on the render thread through <see cref="ApplyPanelClick"/>
    /// -- the method a person's commit and press reach -- with the plan read
    /// after every step.
    ///
    ///   read     v0 d0 c0
    ///   commit   `abc` into Commit     `via=synth:bad`
    ///   read     vb db cb
    ///   commit   Text into Commit      `via=synth:commit`
    ///   read     v1 d1 c1
    ///   press    Press                 `via=synth:press`
    ///   read     v2 d2 c2
    ///   press    Press again           `via=synth:press-again`
    ///   read     v3 d3 c3
    ///
    /// then ONE `PANEL VALUE SYNTH DONE` row. `value=` is Commit's
    /// `bind.value`, `disabled=` its `bind.disabled` and `checked=` Press's
    /// `bind.checked`, each as `r0/rb/r1/r2/r3`, read by
    /// <see cref="PanelWire.LeafValue"/>: a leaf or key the plan does not
    /// carry is `ABSENT`, a plan that did not parse is `UNREADABLE`.
    ///
    /// ⛔ EACH READING IS THE PLAN PUBLISHED AFTER ITS STEP. A step that ran
    /// published one (the click re-reads the plan to check its rows); a step
    /// that was refused, dropped or silent published nothing, so the plan is
    /// read again here. The reading before it is never copied forward: that
    /// would make "a refusal moved nothing" true by construction.
    ///
    /// ⛔ IT DECIDES NOTHING. Whether `abc` is refused, whether the value
    /// reads the text, whether the press flips anything: all of it is the
    /// harness's (`Get-SbValueVerdicts`, V1-V6). `abc` is a literal because
    /// the sequence is fixed, and the harness reads only its refusal's class.
    ///
    /// Returns true when a step needs a repaint (PanelWire.PanelEventRepaints), so the drain paints.
    /// </summary>
    private bool ApplyPanelValueSynth(PanelValueSynthCmd cmd)
    {
        var head = $"panel={cmd.PanelId} commit={cmd.Commit} text={PanelWire.RowValue(cmd.Text)} "
                 + $"press={cmd.Press}";
        var refusal = SynthRefusal(cmd.PanelId, cmd.Commit, cmd.Press);
        if (refusal is not null)
        {
            _report($"RUSTFAIL PANEL VALUE SYNTH REFUSED {head} -- {refusal} {Tids()}");
            return false;
        }

        var moved = false;
        try
        {
            var value = new List<string>();
            var disabled = new List<string>();
            var pressed = new List<string>();
            void Read(string plan)
            {
                value.Add(PanelWire.LeafValue(plan, cmd.Commit, "bind.value"));
                disabled.Add(PanelWire.LeafValue(plan, cmd.Commit, "bind.disabled"));
                pressed.Add(PanelWire.LeafValue(plan, cmd.Press, "bind.checked"));
            }
            void Step(string widget, string eventName, string? text, string via)
            {
                var seq = _panelSeq;
                var click = new PanelClickCmd
                {
                    PanelId = cmd.PanelId,
                    Widget = widget,
                    Event = eventName,
                    Value = text,
                    Via = via,
                };
                if (ApplyPanelClick(click)) { moved = true; }
                var plan = _panelSeq != seq && Panel is { } published
                    ? published.PlanJson
                    : ApplyPanelRefresh("synth") ?? "";
                Read(plan);
            }

            Read(Panel?.PlanJson ?? "");
            Step(cmd.Commit, "commit", "abc", "synth:bad");
            Step(cmd.Commit, "commit", cmd.Text, "synth:commit");
            Step(cmd.Press, "click", null, "synth:press");
            Step(cmd.Press, "click", null, "synth:press-again");

            _report($"PANEL VALUE SYNTH DONE {head} value={string.Join("/", value)} "
                  + $"disabled={string.Join("/", disabled)} checked={string.Join("/", pressed)} {Tids()}");
        }
        catch (Exception ex)
        {
            // NAMED: a sequence that died half way must not leave the harness
            // waiting on a row that is never coming.
            _report($"RUSTFAIL PANEL VALUE SYNTH THREW {head} {ex.GetType().Name}: {ex.Message} {Tids()}");
        }
        return moved;
    }

    /// <summary>Every non-empty leaf `id` in a plan, or null if it does not parse.</summary>
    private static HashSet<string>? PlanWidgetIds(string plan)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(plan);
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var leaf in doc.RootElement.GetProperty("leaves").EnumerateArray())
            {
                if (leaf.TryGetProperty("id", out var id)
                    && id.ValueKind == System.Text.Json.JsonValueKind.String
                    && id.GetString() is { Length: > 0 } s)
                {
                    ids.Add(s);
                }
            }
            return ids;
        }
        catch (Exception)
        {
            return null;
        }
    }

    /// <summary>
    /// The click's event JSON (<see cref="PanelWire.EventJson"/>). `widget` is
    /// an id the PLAN supplied; the modifiers reach the behavior's `condition`
    /// as `event.*`, which the core evaluates; a commit's text is the core's to
    /// parse.
    /// </summary>
    private static byte[] PanelEventJson(PanelClickCmd click) =>
        click.MenuIndex is { } menuIndex
            ? RowMenuWire.PickJson(menuIndex, click.Path, click.Alt, click.Shift, click.Ctrl, click.Meta) ?? Array.Empty<byte>()
        : click.Gesture is { } gesture
            ? PanelWire.GestureJson(click.Widget, click.Event, gesture,
                                    click.Alt, click.Shift, click.Ctrl, click.Meta, click.Path)
            : PanelWire.EventJson(click.Widget, click.Event, click.Value,
                                  click.Alt, click.Shift, click.Ctrl, click.Meta, click.Path, click.Key, click.Seq);

    /// <summary>
    /// The fields every click row opens with. `event=` and `value=` come AFTER
    /// `via=`, so the replay's reader (`Select-SbSynthClick`, which keys on
    /// `widget=\S+ via=`) reads these rows exactly as it read them before.
    /// </summary>
    private static string ClickHead(PanelClickCmd click) =>
        $"panel={click.PanelId} widget={click.Widget} via={click.Via} "
        + $"event={click.Event} value={ClickValue(click)}";

    /// <summary>The row's `value=`: a gesture's parameters, else the commit's text.</summary>
    private static string ClickValue(PanelClickCmd click) =>
        click.Gesture is { } g ? PanelWire.GestureRowValue(g) : PanelWire.RowValue(click.Value);

}
