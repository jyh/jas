# S-B — the C#/WinUI-3 materializer shell

**This is the Windows app now, in progress:** CI builds a zip of it on every push
to `main` ([`installer.yml`](../../.github/workflows/installer.yml)), and no release
carries it yet. It began as a spike, and the text below is that spike's record.

Spike for D1's port-six variant: a **materializer shell, not a third
interpreter**, over the Rust core with `Direct2DPainter` behind the ratified
`Painter` trait. This directory is the C# half. It was a SPIKE: it decided the
variant, and was not a product.

Scope boundary inherited from S-A, stated in `../ffi_spike/README.md`:

> No swapchain, no rendering. That is S-B, and its seam should be designed
> against a real `SwapChainPanel` rather than in advance.

**What changed, and it is the shape of this whole document.** Through
checkpoint 3 the shell was a PAINTER: one-shot methods that created an engine,
drew, freed it and returned — all of them on the XAML thread, with a 60-frame
benchmark loop sitting on the resize path. It is now a CANVAS: `Canvas.cs`
holds ONE engine for the life of the window, on ONE render thread; the UI
thread only enqueues; a resize costs one frame; and the pointer is real. The
measurement history below is kept in full and **every table in it says which
shell it was taken on** — the benchmark loop was moved verbatim into
`Benchmark()`, so the old numbers still mean what they meant.

## The canvas — one engine, one render thread, one frame per drain

`Canvas` (`Canvas.cs:205`) owns the D3D11 device, the composition swapchain,
the offscreen target, the **engine handle** (the retained document), the
surface size and the selected tool. It runs a dedicated `Thread` named
`jas-render` (`Canvas.cs:527-530`) pumping a `BlockingCollection<Cmd>`. The UI
thread's entire relationship with it is to enqueue.

```
UI thread (XAML)                        render thread (owns engine + device + swapchain)
────────────────                        ────────────────────────────────────────────────
SizeChanged ─► SurfacePolicy ─► enqueue  loop:
PointerPressed/Moved/Released ─► enqueue   Take() ONE (blocking), then TryTake() to EMPTY
CaptureLost/Canceled ─► synth Release      apply the batch IN ENQUEUE ORDER:
scene dispatch ─► enqueue Scene(...)         consecutive Resizes → latest wins
                                             Repaints → collapse to one
BindPanel (SetSwapChain) ◄─ TryEnqueue ◄─    Pointer events → IN ORDER, never coalesced
Title / StatusLine ◄─ TryEnqueue ◄─          engine calls, dumps, counters: here only
                                           if dirty: ONE jas_paint_frame → ONE Present(1)
                                           write the receipt row (tids on it)
```

**The drain shape is a correctness clause, not a style.**
`GetConsumingEnumerable()` takes one item per pass, which is one repaint per
pointer event — the old 60-frame problem at a new scale. So the loop takes one
item blocking and then drains to exhaustion, applies the batch in enqueue
order, and latches only *consecutive* resizes: a Move is never applied after
its Release.

**Thread ownership (BL2, `ffi.rs:16-17`: every call for an engine must happen
on the thread that created it, and the core is `Rc`-based, so not `Send`).**

| owns | thread |
|---|---|
| the engine and every `JasCore` call for it, the device, the swapchain, the back buffer, `ResizeBuffers`, `GC.Collect`, the staging-texture hash, the `sb-runs.log` append | the `jas-render` thread |
| the panel, `SetSwapChain`, `AppWindow.Resize`, `Title`, `StatusLine`, the pointer handlers, `SurfacePolicy.Decide` at the event | the XAML thread |

A dedicated thread, not the pool: BL2 needs one stable identity for the
engine's whole life, and a pool continuation is a different thread each time.
The `DispatcherQueue` is captured on the UI thread **before** the render thread
starts. `SetSwapChain` is posted **fire-and-forget** at handoff and after every
successful `ResizeBuffers`; a blocking wait there would be a deadlock by a
second door. Every receipt row carries
`ui-tid=… render-tid=… paint-tid=… present-tid=… render-has-dispatcher=false`,
each captured at its own site, so residency is proven by ids rather than by the
window merely staying responsive. <!-- claim-check: not-a-claim: describes how the receipt rows identify threads (a design property of the prototype's log), not a verification claim -->

**`Repaint()` is split from `Benchmark()`** (`Canvas.cs:1403` / `:1557`).
`Repaint(cause)` draws the current scene ONCE and reads no frame count; the
resize path is `Resize → Repaint`, and its row says `frames=1` because there is
no other value it can say. `Benchmark()` is the old loop, moved verbatim: first
frame excluded from the mean, occlusion counted and fatal, both routes
preserved. `SB_FRAMES` is read in exactly one place outside the receipt
line — inside `Benchmark`.

**`SurfacePolicy.Decide(w, h, hasSurface)` is three-valued** (`Canvas.cs:69`)
and is the shell's only answer to a zero dimension: `Refuse` once a surface
exists (the last good surface is kept and the row says
`RESIZE REFUSED 1184x0 — surface stays 1184x726`), `Defer` before the first
attach (refusing there would brick startup), `Accept` otherwise. There is no
`Math.Max(…, 1)` anywhere in the shell; the swapchain is never resized to a
size nobody asked for.

**The app is DPI-AWARE, and the surface is sized in PHYSICAL PIXELS.**
`app.manifest` declares `PerMonitorV2` (with the `true/pm` fallback for the
pre-1703 key) and the csproj names it in `<ApplicationManifest>`. Without it an
unpackaged WinUI 3 app is DPI-unaware and Windows bitmap-virtualises it: on the
box, a 1904×941 logical client stretched to 2856×1464 physical, `GetDpiForWindow`
answering 96, and every injected gesture landing at exactly two thirds of its
asked point. `Canvas.SizeChanged` gives DIPs, so the swapchain size is now
`DIP × CompositionScaleX/Y` — the same scale the pointer path multiplies by, so
the two halves of the chain cannot disagree — and a composition-scale change
re-derives the surface rather than leaving one sized for the old rasterisation.
The startup receipt carries `dpi-awareness=` and `dpi-for-window=` read from the
OS, so the manifest can be ASSERTED rather than inferred from a ratio: the app's
own `scale=1` was TRUE from inside its virtualised view, which is why nothing in
its log could contradict it.

**Input is real.** `PointerPressed` captures the pointer and enqueues a press;
`PointerMoved` enqueues a move ONLY while captured (a hover is not a drag);
`PointerReleased` enqueues a release and drops the capture; `PointerCaptureLost`
and `PointerCanceled` close an open gesture with a synthetic release and are
idempotent. Coordinates are sent in PHYSICAL pixels (`Position` in DIPs ×
`CompositionScaleX/Y`) with the scale reported through `jas_set_dpi_scale`, so
the divide never lives in C#. Modifiers mirror the ABI's bits and are never
renumbered.

## The scenes

One knob selects the workload. An empty value resolves to `benchmark` in a build
tree, so every invocation written before the scenes existed keeps its meaning (and
to `app` in an INSTALLED layout, `MainWindow.EffectiveScene`); an unrecognised
value is refused by name on the render thread (`Canvas.cs:1711-1758`).

| scene | what it runs | needs |
|---|---|---|
| `benchmark` | the frame loop, verbatim from the one-shot shell: N frames, first excluded from the mean, both routes | — |
| `goldens` | every scene in the core's corpus, each held for a number of presents, ending on a chosen frame | — |
| `document` | the ONE-SHOT path kept BY NAME as a control: its own engine, created and freed per call, painting one document. Its `engines-created` reads 2 (the retained one plus this) and `engines-freed` reads 1 | a document |
| `retained` | the identity walk: load, mutate, resize away and back, hashing the back buffer at every stop through a staging texture before `Present` | the calibrated document |
| `stall` | a deliberate sleep inside ONE repaint on the render thread, or on the XAML thread, or both — the residency and liveness controls | a stall length |
| `pointer` | load, dump the document, and wait for a REAL gesture; a timeout is `NOT RUN`, never a synthetic receipt wearing `REAL` | a document |
| `stay` | paint once and do not complete and do not exit; the row carries the PID | optional document |
| `abi` | wave 1's bindings driven once each against the held engine; one `ABI` row | — |
| `app` | the application: an optional preload (`SB_OPEN_PATH`, else `SB_SVG`), the materialized menubar, and the panel pane, which opens on Align (below). It does not complete and does not exit | optional document |
| `selection-marquee` | the synthesised marquee as it stood at checkpoint 3, renamed and kept as a CONTROL. It moves nothing and selects N; it proves nothing about the pointer seam. The old spelling `selection` is REFUSED by name pointing here, so no invocation written before the rename can silently run the wrong arm | a document |

Every scene's row ends with the tid tail, and every row is appended to
`sb-runs.log` under one lock and mirrored into the window title — the title is
how a measurement reaches a session-1 observer, the file is how it reaches
session 0.

## The panel pane (wave 2a, W2-5; wave 2b, W2b-2)

Under `app` only, a fixed right-hand pane shows one panel, Align first. It is a
MATERIALIZER like the menubar: `jas_panel_plan("align_panel_content", 228, 0)`
supplies every control's canonical rect, its resolved `values`, its literal
`static` display strings and the workspace definition of every icon it names;
each control is a native WinUI control placed at its rect on a `Canvas`. A
click sends `{"widget", "event": "click", modifiers}` through
`jas_panel_behavior`, and the core decides what it does. The shell evaluates
nothing (`check_shell_no_interpreter.py`, clause (c) included).

The pane is made visible BEFORE the first layout, so the surface is born at its
final size and opening the pane costs no resize (stop 5). Every measurement
scene leaves it collapsed and keeps the surface it always had.

| row | written | carries |
|---|---|---|
| `PANEL OPEN` | render thread, per open | `via` (`app` for the first open, `hand` for the selector), the plan's list counts, `crossings` (the core's own count across the open, 2 when healthy) and `bytes` |
| `PANEL LIST` | UI thread, once | `panels`, `skipped` (a row with no string id, never offered), `bytes`, and `first` (the first panel's id, or `ABSENT` if the list does not hold it) |
| `PANEL SWITCH REQUESTED` | UI thread, per choice | `from` and `to`; the `PANEL OPEN via=hand` row that follows is the answer |
| `PANEL BUILT` | UI thread, per rebuild | controls by kind (`texts`, `buttons`, `inputs` (text and list inputs), `toggles`, `glyphs`); `options-refused` (option rows the shell could not read, never offered); `menus` (dropdowns drawn as a menu button) and `items-refused` (item rows the shell could not read, never offered); `unmaterialized` (a leaf type with no control, drawn as `[type]`) and `unaddressable` (a control with no id, never enabled; a `color_swatch` counts only when it has neither an id nor a plan path, which is the predicate its tap uses) |
| `PANEL ICONS` | UI thread, when every icon load has settled | `svg` / `text` / `failed`, and `icon=SVG` only when every face is an icon; otherwise `icon=TEXT` (stop 4) |
| `PANEL DRAWN` | UI thread, per published plan | `seq`, `cause` (`open`, `click`, `commit`, ...), `missed`, `rebuilt`, `disabled` / `checked` / `hidden` counts, `editing` (a focused number box holding an uncommitted edit, whose text was left alone), pane and canvas sizes |
| `PANEL CLICK` | render thread, per press or commit | `via` (`hand`, or `synth:<step>` under `SB_PANEL_SYNTH` or the value replay), `event` (`click` or `commit`), `value` (a commit's text as one JSON-string token with each space written `\u0020`, or `-` for a press), `outcome`, `changed-rows`, `doc-changed`, `delta-mismatch`, and the error channel |
| `PANEL CLICK REFUSED` | render thread | `via`, `event`, `value`, and the core's refusal class and detail (`Disabled`, `BadValue`, `MissingValue`, ...); nothing ran |
| `PANEL CLICK DROPPED` | render thread | a press or commit on the pane a person was looking at, which reached the render thread after the selector opened another panel. It is not sent: the panel it names is no longer shown |
| `PANEL SYNTH DONE` | render thread, once, under `SB_PANEL_SYNTH` | `selected` (after the replay's `select_all`) and `doc-sha=h0/h0b/hs/h1/h1b/h2`, the core's document digest at each of the six `SYNTH-*` hash rows |
| `PANEL VALUE SYNTH DONE` | render thread, once, under `SB_PANEL_COMMIT` + `SB_PANEL_PRESS` | `panel`, `commit`, `text` (the knob's text as one JSON-string token, as `PANEL CLICK`'s `value`), `press`, and three readings at each of five points, as `r0/rb/r1/r2/r3`: `value` (the commit widget's `bind.value`), `disabled` (its `bind.disabled`), `checked` (the press widget's `bind.checked`). A reading is the plan's own string, `ABSENT`, or `UNREADABLE` |

`RUSTFAIL` is written for a plan refusal, a draw that threw, a click answered
by an empty reply AND an empty channel (`SILENT`), and a click whose reply rows
disagree with the plan read after it (`delta-mismatch` other than `0`). The plan
is re-read after every drain that could have moved the document (a pointer
release, an op, an open) and after every click; the click's rows are CHECKED
against it rather than applied.

### Choosing a panel, and changing a value (W2b-2)

The selector above the plan lists `jas_panel_list`'s rows: each panel's
`summary` (or its content id when the core sends none), in the core's order.
It is read ONCE, on the render thread, before the first open's counter window,
so Q6.2's `crossings=2` is unchanged. Choosing a panel queues an open; the pane
redraws from that panel's plan, and its width does not change.

A row's `keys` says whether the panel binds keys of its own (Layers, Artboards).
Tab stops once in such a panel, at a place with the panel's name where the arrows
and F2 work, and nowhere but at the controls in any other.

- **`number_input`** is a text box showing the core's value ALONE, as both
  active ports show it; a declared `unit`/`suffix` is its tooltip. Enter
  commits; losing focus commits only a text that differs from the core's
  value. A commit sends `{"widget", "event": "commit", "value": "<the text>"}`,
  always a JSON string, and the core parses it by the widget's kind
  (`WIDGET_EVENTS.md`). A box whose leaf has no id is read-only.
- **`toggle`** is a check box labelled with the plan's `label`. A press sends
  `{"widget", "event": "click"}`.
- **Every control is put back to the core's last value as it sends.** A
  refused commit therefore leaves the core's value on screen, and an accepted
  one appears when the plan is re-read after the reply.

The event bytes, the row token, the focus-loss rule and the list reader are
`PanelWire.cs`, which `sb_winui_tests` drives on a desktop-less runner.

**Not built, stated as negatives:** the spacing input is disabled by the core
(the engine cannot designate a key object);
`chrome` and `containers` entries are counted and not drawn (align has none); a
`bind.icon` that a tick moves outside the plan's `icons` map shows its text
face; whether WinUI's SVG reader honours `currentColor` is read, not measured,
which is why the pane is light and the ink is substituted. From W2b-2, narrowed by
W2b-9: `length_input` is now materialized (it is `number_input`'s control
showing the core's formatted `display` string) and so is `checkbox` (the
spec puts it and `toggle` in one contract, `BOOLEAN_KINDS`, and the plan
carries the same keys for each). From W-b, `select`, `combo_box` and
`icon_select` are materialized as one `ComboBox` over the plan's `options`
channel: the items are the VALUES (the core marks dividers as `separator`
rows, and they are never items, since a ComboBox item is selectable), the
core's `selected` flag sets the index, and a pick sends the row's `value` as a
`commit` (never its label: `100%` is labelled, `100` is committed). A
`combo_box` is editable; an `icon_select` item shows its glyph beside its
label. A `select` with no list stays a counted `[select]` placeholder. Not
shown: the grouping the dividers express, and an option's `status`.
A `dropdown` (`lp_filter_button`, a menu button wearing a selector's kind
name) is its icon button with a `MenuFlyout`, built at every open from the
newest plan's `items` channel: an `action` row, a `toggle` row showing the
core's `checked`, and a separator. A row sends a pick of its `value` as
`toggle`, or `alt_toggle` with Alt held; the button itself sends nothing. With
no `items` channel it stays `[dropdown]`. Whether Alt held over an open
flyout reaches `IsKeyDown` as held, rather than moving focus, is read, not
measured. Whether an editable `ComboBox` raises `TextSubmitted` on
focus loss, and whether putting its index back raises `SelectionChanged`
re-entrantly, are read, not measured.
`icon` is now materialized too: it reuses `LoadIcon` (widened from `Button` to
`ContentControl`) and, when the SVG does not load, shows the icon's own `name`
as text and counts an `icon-text`, exactly as `icon_button` does -- an `icon`
node carries no label, summary or id, so that name is the only text there is,
and a blank space would be the ambiguous failure this shell refuses. Its count
is the row's new `glyphs=` field; a panel that was
switched away from stays ENROLLED, since the ABI has no close, so later ticks
still evaluate it; whether a WinUI `TextBox` raises `KeyDown` for Enter, and
whether a `CheckBox`'s `Click` arrives after its own toggle, are read, not
measured.

### Q6's synthetic arm (W2-6)

`SB_PANEL_SYNTH=<widget id>` replays one click sequence on the render thread
once the pane is open, hashing the canvas between steps: `SYNTH-H0` · a click
with nothing selected (`via=synth:no-selection`) · `SYNTH-H0B` · the op
`select_all` · `SYNTH-HS` · a click (`via=synth:click`) · `SYNTH-H1` · the same
click again (`via=synth:again`) · `SYNTH-H1B` · the op `undo` · `SYNTH-H2` ·
`PANEL SYNTH DONE`. Clicks go through the method a person's click reaches and
ops through the method Ctrl+Z's command reaches, and each writes its own row
(`RUSTOK SYNTH-SELECT-ALL`, `RUSTOK SYNTH-UNDO`). The shell judges none of it:
the harness reads the rows (`Get-SbPaneVerdicts`, Q6). A widget id the open plan
does not hold is `RUSTFAIL PANEL SYNTH REFUSED`, naming the ids it does hold;
the knob on any scene but `app` is refused the same way, never ignored.
`sitting.ps1 -Scenes q6` is the route. **What it does not drive:** the Ctrl+Z
key and a real mouse — those are the hands row's: `send_hand.ps1`, which
`prove_e2e.ps1` drives with real `SendInput` and UI Automation for every input
script (docs/TESTING.md §6). This sentence is about Q6's synthetic arm only.

### The magic_wand value replay (W2b-3)

`SB_PANEL=<content id>` chooses the pane's first panel, and
`SB_PANEL_COMMIT=<widget>:<text>` with `SB_PANEL_PRESS=<widget>` replays one
VALUE sequence on it, on the render thread, once the pane is open. Each step
goes through the method a person's commit or press reaches, and the plan is
read after each step (re-read when the step was refused, since a refused step
publishes nothing):

| step | sends | `via=` |
|---|---|---|
| read `v0 d0 c0` | — | — |
| commit `abc` | `{"widget":<commit>,"event":"commit","value":"abc"}` | `synth:bad` |
| commit the text | `{"widget":<commit>,"event":"commit","value":<text>}` | `synth:commit` |
| press | `{"widget":<press>,"event":"click"}` | `synth:press` |
| press again | the same | `synth:press-again` |

Then ONE `PANEL VALUE SYNTH DONE` row carries `value=` (the commit widget's
`bind.value`), `disabled=` (its `bind.disabled`) and `checked=` (the press
widget's `bind.checked`), each as five readings `r0/rb/r1/r2/r3`
(`PanelWire.LeafValue`). The shell judges none of it: the harness reads the
rows (`Get-SbValueVerdicts`):

| clause | passes when |
|---|---|
| V1 open | the `PANEL OPEN via=app` row names `SB_PANEL` (any panel when it is unset), with `leaves > 0` and `unjoined=0` |
| V2 bad | the `synth:bad` row, on the commit widget, is `PANEL CLICK REFUSED` with class `BadValue`, and `vb == v0`, `db == d0`, `cb == c0` |
| V3 commit | the `synth:commit` row, on the commit widget, is `outcome=changed` with `delta-mismatch=0` and no `RUSTFAIL`, and `v1` is the knob's text byte for byte. NOT RUN when `v0` already equals the text, or when the text is not a canonical number (outside the grammar, a leading zero, a trailing zero after the point, `-0`) |
| V4 press | the `synth:press` row, on the press widget, is a clean change; `c2 != c1`, `d2 != d1`, `v2 == v1` |
| V5 restore | the `synth:press-again` row is a clean change; `c3 == c1`, `d3 == d1`, `v3 == v1` |
| V6 done | exactly one done row, naming the knobs' widgets and `SB_PANEL` (or, unset, the panel the app opened), with five readings per field and none `ABSENT` or `UNREADABLE` |

The knobs set on any scene but `app` are FAIL, never a quiet NOT RUN; unset,
every clause is NOT RUN by name. A pair the shell must refuse (one knob alone,
no `:`) is a V2 FAIL even beside a done row. **An equality needs its
instrument to have read two different values in the run**: a reading that
never varied leaves V2 and V5, and V4's value half, NOT RUN, since a constant
satisfies every equality. `Get-SbValueWaits` is the wait, and it ends only on
the done row or on the replay's own refusal or throw. `sitting.ps1 -Scenes mw` is the route
(`magic_wand_panel_content`, `mwp_fill_tolerance:40`, `mwp_fill_color`), and
the Rust arm `panel_behavior_the_value_replay_on_the_sittings_panel` reads
those three values out of `sitting.ps1` and drives the same sequence through
the same exports: `value=32/32/40/40/40 disabled=false/false/false/true/false
checked=true/true/true/false/true`. The replay's accepted steps republish the
menu, so P4.4 reads NOT RUN on such a run, as it does under Q6.

**What it does not drive, stated as negatives:** a real keyboard (Enter, focus
loss) and a real mouse on the check box; `abc` is the only refused text; a
value whose text holds whitespace or `/` cannot ride the slash field, and the
harness refuses such a field by its part count rather than reading it; V3 does
not know the widget's `min`/`max`, so a text the core clamps reads FAIL. The
clauses assume what the route satisfies: V2 that the commit widget refuses
`abc` (a text input would accept it), and V4/V5 that the pressed toggle governs
the commit widget's `disabled`.

## Knobs

Every environment variable this shell reads, and nothing else. F-1 was closed as
"working as intended" because `SB_SCENE_FINAL` **is** refused by name when it
names a golden the corpus does not hold — but a reader could not find that out,
because the README documented none of `SB_FRAMES`, `SB_SCENE_HOLD` or
`SB_SCENE_FINAL`. A close by documentation that nothing gates rots on the first
knob added after it, so `scripts/check_shell_knobs.py` censuses every
`GetEnvironmentVariable("...")` in `*.cs` and reds in BOTH directions: a knob
read and not listed here, and a row here naming a knob nothing reads.

**The gate checks the table's SHAPE; a reader checks its TRUTH.** A row that
says the wrong thing in the right columns passes, so every `meaning`, `default`,
`scene` and `kind` below was read back against its `GetEnvironmentVariable` site
and its fallback — not against the row above it. Where a knob is read at several
sites, the row says what each does.

`kind` is a closed vocabulary. `benchmark` inputs decide what is measured;
`interaction` inputs decide how the canvas behaves under a resize or a pointer;
`provenance` is the one input that decides WHICH BINARY RAN, which is a
different question from either.

| knob | meaning | default | scene | kind |
|---|---|---|---|---|
| `JAS_CORE_DLL` | path to the `jas_dioxus` cdylib to load, and the only input that decides WHICH BINARY the numbers below describe. Unset, the loader walks up from the exe for a directory holding `jas_dioxus/Cargo.toml` and takes `jas_dioxus/target/debug/jas_dioxus.dll` from it. A path that does not exist throws BY NAME at bind time, naming the cargo command that builds it — a resolver that returned nothing would surface later as a missing *function* instead of a missing *file* (`JasCore.cs:408`, `FindCoreDll` below it) | *(search upward from the exe)* | all | provenance |
| `SB_DOCK` | a layout name of `default_layouts.yaml` (e.g. `Default`; unset in an INSTALLED layout means `Default`, `MainWindow.EffectiveDock`), under `SB_SCENE=app`: the dock column holds that layout's TAB GROUPS (the engine's layout, `jas_layout_load`, since FP-3), each a `PaneView` with a tab strip labelled by the core's panel summaries, instead of the one pane (`DOCK OPEN` / `PANE OPEN key=dock<i>` / `DOCK DRAWN` rows). A layout the core does not hold is refused by name (`RUSTFAIL DOCK REFUSED`). Under it the one-pane Q6 clauses read NOT RUN, and a replay asked for is a FAIL. | unset (the one pane) | app | interaction |
| `SB_DOCK_SWITCH` | `<key>:<content id>` (e.g. `dock1:boolean_panel_content`): one tab switch, queued after the dock opens, exactly as a tab's click queues it. A value without a `:` is refused by name (`RUSTFAIL DOCK SWITCH REFUSED`). | unset (no switch) | app | interaction |
| `SB_DOCK_COLLAPSE` | a dock group key, under `SB_DOCK`: a Right dock group's `dock<i>` (e.g. `dock1`), or a Left or Bottom dock group's `edgeL<d>g<i>` / `edgeB<d>g<i>` (e.g. `edgeL1g0`, R1-4b S5), whose toggle is addressed by that dock's own id. An edge key exists only once `SB_DOCK_SNAP`'s answer is drawn, so it waits for that draw when a snap was SENT; with no snap sent it is refused like any unknown key. Once the dock is drawn, the group's collapse chevron is replayed through the method a click reaches -- collapse, then expand -- and each `DOCK GROUP key= collapsed= body= via=synth` row READS the body's visibility after the toggle (`MainWindow.xaml.cs`, `SetDockCollapsed`). Q6.DC (`Get-SbDockCollapseVerdict`) reads them. **A key the dock does not hold is REFUSED by name** (`RUSTFAIL DOCK COLLAPSE REFUSED`), and so is a key that `SB_DOCK_FLOAT_TOUR` also names: the tour reads answers by group, so that collapse would race its steps (Q-flask-4). | unset (no replay) | app | interaction |
| `SB_DOCK_FLOAT` | `<dock key>:<x>,<y>` (e.g. `dock1:300,40`), under `SB_DOCK`: once the dock is drawn, that anchored group is detached to a floating dock at (x, y) through the engine's `detach_group` (`jas_layout_apply`), once; the dock is republished (`DOCK LAYOUT … cause=op`, `DOCK REDRAWN`) and the floating dock drawn on the overlay (`FLOAT DOCK PLACED`). A malformed value or an unknown key is refused by name (`RUSTFAIL DOCK FLOAT REFUSED`). Floating panels, FP-4a. | unset (no float) | app | interaction |
| `SB_PANES` | `1`, with the dock and the toolbar on: the toolbar, the canvas and the dock are panes that a hand moves, as in the app that a person starts (`jas_panes`, WORKSPACE.md). Unset, a run that an `SB_` variable drives keeps its three columns, which its pictures and its clicks are measured against. | *(three columns; panes in an installed app started by hand)* | `app` | interaction |
| `SB_KEEP` | a directory: where the engine keeps the arrangement of the window, the saved workspaces, the preferences and the open drawings between two starts (`jas_keep_in`, `jas_keep_documents`), and takes up what an earlier start left there. Writes `KEEP IN kept=`. Unset, an installed app that no `SB_` variable drives keeps them in `kept` beside the saved libraries (`%LOCALAPPDATA%\Jas\kept`); a build tree, and every run that any `SB_` variable drives, keeps nothing, so that no run finds what the last one left. An installed app's run with no `SB_` variable but this one is a person's (`Canvas.ForPerson`): its title names the document in front, and the status line is hidden; both are the harness's in every other run. | *(none: kept only by an installed app started by hand)* | `app` | interaction |
| `SB_LIBRARY_ROOT` | a directory: the shell's data root for saved libraries, in place of `%LOCALAPPDATA%\Jas`. Saved brush, swatch and gradient libraries are written under it (`brushes/<slug>/library.json`, `swatches/<slug>.json`, `gradients/<slug>.json`), and the launch merges the ones under it into the bundle's (`jas_engine_load_user_libraries`, row 149), writing `USER LIBRARIES brush= swatch= gradient= root=`. `prove_e2e.ps1` sets it to a fresh, empty `sb-libroot-<hex>` under the temp folder for each run, requires that row to read 0/0/0 at that root, and removes the root afterwards (jas §932), so no saved library on the box is an input to a certificate. A blank value is unset. | unset (`%LOCALAPPDATA%\Jas`) | any | interaction |
| `SB_MCP_PIPE` | `1`: serve the agent pipe `\\.\pipe\jas-mcp-<pid>` ((A) W1b, A6 F2 (a)), one client at a time and only to the user who runs the shell (`PipeOptions.CurrentUserOnly`), writing `MCP LISTENING pipe=` at start. A client's arrival writes `MCP ATTACHED` and starts it a fresh session (`jas_mcp_attach`); each whole line goes to the render queue and the engine's answer back to the client as it is (`MCP OUT cause=line in-bytes= lines= bytes=`); EVERY drain pulls `jas_mcp_observe` for the client while it is attached (a pull that owes nothing is quiet), so a withdrawal an artist's act causes -- a load, an open and a panel-menu run included -- reaches it in that drain. What the accept bar shows is re-read after every agent crossing and written when it changes (`PROPOSAL SHOWN id= name=`, `PROPOSAL GONE id=`). **A line longer than 1 MiB is REFUSED by name** (`RUSTFAIL MCP LINE REFUSED`) and the next line still reads. Any other value is ignored. | unset (no pipe) | app | interaction |
| `SB_EDGE_ASK_TWICE` | `1`, under `SB_DOCK` with an edge dock (`SB_DOCK_SNAP`): every draw that holds a Left or Bottom dock asks `jas_layout_edge_rects` twice in a row, so the first answer lands behind a newer ask and is dropped, writing `EDGE RECTS STALE seq= newest= cause=`, and only the second places the docks (`EDGE DOCK DRAWN`). It drives the stale-answer drop that no ordinary run reaches (R1-4b S6). Any other value is ignored. | unset (one ask) | app | interaction |
| `SB_DOCK_SNAP` | `<dock key>:<edge>`, the edge `left` or `bottom` (e.g. `dock1:left`), under `SB_DOCK`: once the dock is drawn, that anchored group is dropped ON that edge of the canvas cell through the engine's own drop-snap (`detach_group` with the cell as `viewport_w`/`viewport_h`, `LayoutWire.DetachGroupToEdge`), once, and `DOCK SNAP SENT group= edge= cell=WxH via=synth` is written. Every draw that finds a Left or Bottom anchored dock writes `EDGE DOCKS left=dock<id>:<groups> bottom=…` (an edge with no dock reads `-`), then `cause=`; a draw with none writes nothing, so the `SB_DOCK` baselines are unchanged. **A malformed value, `right`, an unknown key, or a cell not yet laid out is REFUSED by name** (`RUSTFAIL DOCK SNAP REFUSED`). R1-4b S1 (STATUS-flask 829); the drawing is S3. | unset (no snap) | app | interaction |
| `SB_DOCK_FLOAT_TOUR` | two anchored dock keys, `<key>,<key>` (e.g. `dock1,dock3`), under `SB_DOCK`: once the dock is drawn, the higher-index group is detached to (300, 40) and the other to (520, 40) (`detach_group`), the first float is moved to (300, 260) (`set_floating_position`), raised over the second (`bring_to_front`), and then both are redocked (`redock`), the first and then the second. Each op is sent only once the previous answer is placed, through the same `LayoutOp` the gestures send (`FloatTour` in `PanelWire.cs` decides every op). Each step writes `FLOAT TOUR STEP n=` and then `FLOAT TOUR READ n= docks= at=[id@x,yzZ;…]`, the engine's floating docks as drawn, and the run ends with `FLOAT TOUR DONE steps=6 groups= tabs=`. Q6.FL (`Get-SbDockFloatTourVerdict`) judges each READ against its step and the redocked dock against the open's. **A malformed knob, or a step with no dock to address, is REFUSED by name** (`RUSTFAIL FLOAT TOUR REFUSED`). Floating panels, FP-6. | unset (no tour) | app | interaction |
| `SB_PANEL_MENU_SYNTH` | `<group key>:<index>` (e.g. `dock1:0`), under `SB_DOCK`: once the dock is drawn, the group's panel menu (the ≡ button, the owner's note 3) is READ through the command the button sends (`jas_panel_menu` for the group's current panel; `PANEL MENU READ group= panel= via=synth items= separators= checked=[]`), and item `<index>` is then RUN through the command a flyout click sends (`jas_dispatch_action` with `{"panel","menu_index"}`, the panel active; `PANEL MENU RAN ... outcome=` or `PANEL MENU REFUSED ... channel=`). Q6.PM (`Get-SbPanelMenuVerdict`) reads them, and a run the engine answers `Unchanged` FAILS: it moved nothing. **A knob that is not `<key>:<index>`, or a group the dock does not hold, is REFUSED by name** (`RUSTFAIL PANEL MENU SYNTH REFUSED`). | unset (no replay) | app | interaction |
| `SB_FRAMES` | how many frames `Benchmark()` runs; the first is excluded from every mean and reported separately (`Canvas.cs:1561`). It is read in exactly one other place — the receipt line, which echoes the RAW value into every row of every scene (`MainWindow.xaml.cs:786`), so a row from a `retained` or `pointer` run carries an `SB_FRAMES=` field that nothing in that run read | `60` | `benchmark` | benchmark |
| `SB_FULLSCREEN` | `1` puts the window on the full-screen presenter BEFORE first layout, so the FIRST `SizeChanged` — the one that starts the run — is already the display's size rather than WinUI's default (`MainWindow.xaml.cs:121`). Set after layout it would label a run 4K while measuring a small window | *(unset: windowed)* | all | benchmark |
| `SB_HIT` | which element carries the pointer handlers: `panel` (the `SwapChainPanel` itself) or `sibling` (a transparent `Border` in the same grid cell, made visible only on this arm); any other value is REFUSED by name rather than falling back, because a run asked for the sibling that quietly used the panel would report the wrong arm in the one field the branch exists to answer (`MainWindow.xaml.cs:182-201`). The receipt says `hit=PANEL` or `hit=SIBLING`. **DECIDED on kenai 2026-09-03, one box: both arms fired and reported identical coordinates, so the answer is `panel`.** The `sibling` arm is KEPT as a switch because the docs do not settle hit-testability of a `Background`-less `SwapChainPanel`, and one box is one box | `panel` | all | interaction |
| `SB_MODE` | `direct` lets the core paint the back buffer; anything else uses an offscreen target plus one full-surface GPU copy (`Canvas.cs:484`). **It changes what `Benchmark()` measures and nothing else** (`Canvas.cs:1562`): the offscreen target is created on every attach and every resize whatever the scene (`Canvas.cs:1050`, `:1196`), but `Repaint()` always paints the back buffer directly through `jas_paint_frame`, so a `retained`, `pointer` or `stall` row is a DIRECT-route row however this is set | *(unset: offscreen)* | `benchmark` | benchmark |
| `SB_PAINT_ON_UI` | `1` marshals the paint AND the present through the `DispatcherQueue`, so `paint-tid == present-tid == ui-tid` on every row. O3's DESIGN-RED control: it exists to make the residency assertion fail by construction, so a green one is known to have been capable of red. Read ONCE into a static (`Canvas.cs:279`) — a run cannot change its answer half way through — and it switches the thread INSIDE the one paint step rather than forking a second paint path, because two paths would drift and the control would then measure the drift | *(unset: paint and present on the render thread)* | all | interaction |
| `SB_PANEL` | the content id of the panel the pane opens with (`sitting.ps1 -Scenes mw` uses `magic_wand_panel_content`), read once in `MainWindow.StartFirstLayout`. The shell does not check the id: one the core does not hold is the core's refusal, `RUSTFAIL PANEL REFUSED` from the empty plan. Set on any scene but `app` it is refused BY NAME (`RUSTFAIL PANEL FIRST REFUSED`), never ignored. Whitespace is unset. `SB_PANEL_SYNTH` and the value replay both run on this panel, and `PANEL LIST`'s `first=` names it | *(unset: `align_panel_content`)* | `app` | interaction |
| `SB_PANEL_COMMIT` | `<widget>:<text>`, split at the FIRST `:` (`PanelWire.SplitCommitKnob`; the text is kept verbatim). With `SB_PANEL_PRESS`, under `app`, after the pane opens, the render thread replays W2b-3's value sequence on the first panel and writes `PANEL VALUE SYNTH DONE` (`Canvas.ApplyPanelValueSynth`; the steps are in "The magic_wand value replay" above). REFUSED BY NAME, never half-run (`RUSTFAIL PANEL VALUE SYNTH REFUSED`): without `SB_PANEL_PRESS`, with no `:` or an empty widget, on any scene but `app` (`MainWindow.QueueValueSynth`), and for a widget the open plan does not hold, naming the ids it does hold (the render thread). Whitespace is unset | *(unset: no value replay)* | `app` | interaction |
| `SB_PANEL_PRESS` | the widget id of a toggle or checkbox on the first panel; the value replay presses it twice. Refused exactly as `SB_PANEL_COMMIT` is, and without it | *(unset: no value replay)* | `app` | interaction |
| `SB_PANEL_SYNTH` | a widget id of the pane's first panel's plan (Align unless `SB_PANEL` says otherwise; Q6 uses `align_left_button`). Under `app`, after the pane opens, the render thread replays Q6's click sequence on that widget with a canvas hash between steps and writes `PANEL SYNTH DONE` (`Canvas.ApplyPanelSynth`; the steps are in "Q6's synthetic arm" above). An id the plan does not hold is refused BY NAME with the ids it does hold, and the knob set on any other scene is refused rather than ignored (`MainWindow.StartFirstLayout`). Whitespace is unset. The clicks and ops move the menubar's answer, so P4.4 reads NOT RUN on such a run | *(unset: no replay)* | `app` | interaction |
| `SB_PLAN_OUT` | a file name (relative to the exe) the pane writes the plan bytes it DREW to at every draw, overwritten, with a `PLAN OUT panel=… seq=… bytes=…` row (`MainWindow.DrawPane`; a failed write is `RUSTFAIL PLAN OUT`). #323: it lets `rendered_tree.ps1` compare a UI Automation read of the live window against the SAME plan, so plan and tree share one selection state (`Compare-SbRenderedTree`). It changes nothing the pane draws. **A dialog writes it too, but only when `SB_PANEL` names that dialog** (`PanelWire.DialogWritesPlanOut`; unset never lets a dialog overwrite the dock's file): `rendered_tree.ps1 -Panel <dialog id> -Opener <menubar item id>` opens the dialog by `SB_MENU_SYNTH` under `SB_DOCK=Default` (so the dialog id is never opened as a panel) and reads the tree under `DialogScroll`. Measured 11-09: `document_setup` 13/0, `print` 20/0, `appearance_save_as` 1/0, `workspace_save_as` 1/0 (compared/mismatches); `save_changes_window` by `menu_quit` is NOT RUN on a clean document (Quit quits) | *(unset: no file)* | `app` | interaction |
| `SB_POINTER_WAIT_MS` | how long a scene waits for a REAL gesture before writing `NOT RUN: hand refused`; a timeout is never a synthetic receipt wearing `REAL`. The wait is a deadline, not a sleep — the thread that would sleep is the one that drains the gesture's own events (`ArmHandWait`). **`0` DECLINES the wait, and that is a different answer from unset** (`TryHandWaitMs` reads the raw value, because `ParseMs` cannot tell the two apart): the scene goes straight to its no-gesture path instead of paying a refusal it already knew was coming. On `retained` that path is NOT the end of the scene — the mutation clause is `NOT RUN: no gesture (…)` on its own row, `A-MUT` is hashed anyway carrying `mutation=NONE` because it equals `A` by construction, and the `SB_RESIZE` round trip still writes `H1` and `A'`. A non-numeric value is refused by name | `30000` | `pointer`, `retained` | interaction |
| `SB_PROBE` | a file name (beside the exe; `prove_e2e.ps1` uses `sb-probe.json`): after each pointer RELEASE, once the plan is re-read and the frame repainted, the render thread writes ONE JSON with what the gesture produced at every level a harness can judge unattended -- the core's document and `selection`, the open panel's resolved plan (`plan_sha`), the canvas strip's document tabs, each one's name and active state (`tab`, hashed as `tab_sha`; `NONE` when the strip is not open), and the hash of the frame on screen (`frame_hash`, the back buffer) -- plus a `PROBE` row. The core's document bytes are ALSO written alone beside it (`sb-probe.doc.json` for `sb-probe.json`), so an input script's read-back is compared byte for byte with its expected document, never re-serialized. It decides nothing: `prove_e2e.ps1` compares it with frozen baselines and writes an `E2E-CERT` line. | unset (no probe) | app | provenance |
| `SB_RENDER_STALL_MS` | milliseconds the RENDER thread sleeps inside ONE repaint (`Canvas.cs:2251`, applied at `Canvas.cs:1421-1428`). The sleep is latched to that single repaint — the field is zeroed before it starts — so a stalled scene does not stall every later frame. A resize posted during the sleep appears as exactly one row after it, at the latest size; `Responding` stays `True`, because the thread that sleeps is not the one that pumps. Unset it and `SB_UI_STALL_MS` together and the `stall` scene REFUSES: a stall that stalls for zero measures nothing | *(unset: no render-thread stall)* | `stall` | interaction |
| `SB_RESIZE` | a comma-separated LIST of window sizes to drive after the scene, e.g. `1000x600,original`; `original` is the `AppWindow` size recorded at first layout, and it is a sentinel because this knob sets a WINDOW size while a hash is of the SURFACE, so a window size fed back returns a smaller surface. Each step is posted when the previous one has LANDED on the render thread, never after a sleep; a malformed token refuses by name rather than falling back to no resize (`MainWindow.xaml.cs:625-656`) | *(unset: no driven resize)* | all | interaction |
| `SB_SCENE` | which workload runs (unset: `app` in an INSTALLED layout, where `jas-install.json` sits beside the exe; `benchmark` in a build tree): `benchmark`, `goldens`, `document`, `retained`, `stall`, `pointer`, `stay`, `abi`, `app`, `selection-marquee` (`Canvas.ApplySceneInner`). `abi` is wave 1's PROBE over the four new ABI bindings and says so on its own `ABI` row; it is deliberately NOT named `app`. **`app` is THE APP ENTRY (W4)** — the materialized menubar, the picker, save, Ctrl+Z/Y and the dirty mark; it is run-and-stay and does NOT complete. An empty value resolves to `benchmark` in a build tree (`MainWindow.EffectiveScene`), so every historical invocation keeps its meaning, and to `app` in an INSTALLED layout, so the zip a person unzips opens the editor; an unrecognised value is refused by name; and the old spelling `selection` is REFUSED pointing at `selection-marquee` rather than silently running it, because that scene is a control and a receipt must never be ambiguous about which arm produced it | `benchmark` | all | benchmark |
| `SB_SCENE_FINAL` | which golden is painted LAST, so the photograph is of a chosen frame rather than of whatever the loop ended on (`Canvas.cs:1808`). A name the corpus does not hold fails the scene BY NAME after the sweep, listing every golden the corpus does hold | `ref_shapes.json` | `goldens` | benchmark |
| `SB_SCENE_HOLD` | how many presents each held frame stays on screen (`Canvas.cs:2573`); at a sync interval of 1 that is ~16 ms apiece, so the default holds each for roughly 200 ms and a human sees a slideshow rather than a flicker | `12` | `goldens`, `document`, `selection-marquee` | benchmark |
| `SB_SIZE` | pin the swapchain at an explicit `WxH` in PHYSICAL pixels, so a copy can be priced at a stated surface (`StartFirstLayout`). It is no longer the ONLY way to reach physical pixels — the surface is now derived as the panel's DIP size × `CompositionScaleX/Y` — but it is still the way to state one, and a run pinned here is comparable to every S-B number already on record. A malformed value refuses loudly rather than falling back to the laid-out size, which would label a run 4K and measure it at 3.6 Mpx. Mutually exclusive with `SB_RESIZE`, and with a composition-scale change: a later resize from either is refused by name | *(unset: the laid-out size, in physical pixels)* | all | benchmark |
| `SB_SQUEEZE` | `1` sets `PreferredMinimumHeight = 1` and squeezes the window to the status row, so the panel's `SizeChanged` fires with height 0 through the real window manager rather than through a probe (`MaybeSqueeze`). It needs an `OverlappedPresenter` and REFUSES by name on any other kind — a squeeze that did not happen must not read as a squeeze that was accepted. **It now writes a row in EVERY outcome.** The request row carries the presenter's own `min-height policy=` read back after the write, and the answer arrives as `SQUEEZE delivered <W>x<H> (requested height <n>; min-height policy=<m>) policy=<the decision>` (`Refuse`, `Defer` or `Accept`) on the next `SizeChanged` — or `delivered NONE` after a bounded 2000 ms if the window manager never delivers one. On the box this knob produced NO row at all, and from the log a squeeze the manager ignored and a zero the policy accepted were indistinguishable | *(unset: no squeeze)* | all | interaction |
| `SB_SURFACE_PROBE` | a `WxH` fed straight to `SurfacePolicy.Decide` — including `0x0` — so the policy function can be exercised without a window manager (`MainWindow.xaml.cs:534`). The receipt says `policy=PROBE`, and the ACCEPT arm lives here too (`1000x600` accepts and resizes), because a refusal arm alone is satisfied by a function that refuses everything | *(unset: no probe)* | all | interaction |
| `SB_SVG` | path to the `.svg` a document-bearing scene opens; required by `document`, `retained`, `pointer` and `selection-marquee`, optional for `stall` and `stay`, and refused by name when a scene that needs it has none. `retained` additionally refuses any file but the CALIBRATED `complex_document.svg` (`Canvas.cs:2126`, `:2171-2178`), because O1 compares hashes with no tolerance | *(none: the scene refuses)* | `document`, `retained`, `pointer`, `selection-marquee`, `stall`, `stay` | benchmark |
| `SB_MENU_SYNTH` | a menu item id of `menubar.yaml` (e.g. `menu_toolbar`): ONE choice of that item, after the first menubar is built, through the method a person's click reaches (`Invoke`). An item the shell does not run itself goes to the engine by its id (`jas_dispatch_action`), which writes `MENU ACTION RAN` or `MENU ACTION REFUSED` with the class (`MainWindow.xaml.cs`, `Canvas.ApplyMenuAction`). **An id the menubar does not hold is REFUSED by name** (`RUSTFAIL MENU SYNTH REFUSED`). | unset (no choice) | any | interaction |
| `SB_DIALOG_OPEN` | a dialog id (`[a-z0-9_]+`, e.g. `color_picker`): the ENGINE OPENER (piece 2). Once, at the moment `SB_MENU_SYNTH` fires, the shell opens that dialog in the engine by its id through `jas_dialog_open`, for a dialog no menubar item opens, and shows it through the same refresh a menu-opened dialog takes (`DIALOG OPENED engine dialog=… params=…`; `Canvas.ApplyDialogOpen`). Any status but `Ok` is `RUSTFAIL DIALOG OPEN REFUSED` with the engine's `last_error`; a malformed id is refused by name (`PanelWire.DialogOpenKnob`). `rendered_tree.ps1 -Panel <dialog id> -EngineOpen` sets it under `SB_DOCK=Default`. Measured 11-10: `document_setup` 13/0, as by its menubar item; all 29 dialogs no menubar item opens open with `{}` params (flask STATUS 795) | unset (no dialog) | `app` | interaction |
| `SB_DIALOG_PARAMS` | the literal params `SB_DIALOG_OPEN` opens its dialog with: a JSON object, `{}` when unset. Anything but an object is refused by name; JSON inside the braces is the engine's to refuse (`BadJson`, `UnliteralParam`). `rendered_tree.ps1 -Params` sets it | `{}` | `app` | interaction |
| `SB_PANEL_SEED` | a script's `app_state` in its RULED form, `{"panels": {<content id>: {<key>: <value>}}}`, as JSON or as `b64:<base64 UTF-8>` (the form `prove_e2e.ps1` sends: a scheduled task's command line strips a JSON's double quotes). Once, right after the launch's open, the shell seeds each key through `jas_script_seed_panel`, the engine's script seam (row 284), so the panels read it back as a person's own selection: `SEED panel=… key=… ok` per seed, then `SEED DONE seeds=N`. Any other shape (`SeedWire.Seeds`), or a key the panel's `state:` does not declare (the engine's `UndeclaredPanelKey`), is `RUSTFAIL SEED REFUSED` with the reason | unset (no seed) | `app` | interaction |
| `SB_OPEN_PATH` | path the `app` scene opens at startup INSTEAD OF the file picker, driving the SAME code path (`Canvas.ApplyOpen`). ⛔ It exists because the picker is the freeze's stop 2 — WinAppSDK pickers need a window handle and, unpackaged, an initialisation call, and that is unmeasured on the box. When the picker throws, the receipt says `open=PICKER-FAILED` and this knob is how P1 is measured anyway, with the picker recorded NOT RUN. **Never a synthetic receipt wearing `PICKER`.** Falls back to `SB_SVG` when unset | *(none: the app starts empty)* | `app` | interaction |
| `SB_SAVE_PATH` | path the `app` scene's Save writes to WITHOUT opening the save picker, driving the SAME code path (`Canvas.ApplySave`). Same argument as `SB_OPEN_PATH`: the picker is a platform unknown and a harness must be able to measure the save round trip without one. Save As always asks | *(none: Save opens the picker)* | `app` | interaction |
| `SB_EXPORT_PDF_DIR` | folder a Print reply's PDF (`export_pdf`, jas §637) is written into WITHOUT opening the save picker, under the engine's suggested file name, driving the SAME path (`Canvas.ApplyExportPdf` → `MainWindow.SaveExportedPdf`). Same argument as `SB_SAVE_PATH`: the picker is a platform unknown, and a harness must be able to measure the PDF save. A suggested name with a directory part is refused (`ActWire.PdfFileName`), so the write never leaves this folder. | *(none: a Print's PDF opens the save picker)* | `app` | interaction |
| `SB_SYNTH_DRAG` | `x,y,dx,dy[,k]` in PHYSICAL pixels, replayed through `jas_pointer_event` on the render thread as press, `k` moves (default 2) and release (`Canvas.cs:2197`, `:2349`, replayed at `:2452`). The seam's positive control: the harness picks the point and the delta from `sb-doc-before.json`, so the shell cannot know what it hit. `k` is the fifth field rather than a knob of its own because a control that cannot follow a varied `k` is weaker than the hand it stands in for. The receipt says `pointer=SYNTHETIC` and can never say `REAL` | *(unset: the scene waits for a real hand)* | `retained`, `pointer` | interaction |
| `SB_TRACE_POINTER` | any non-empty value writes ONE receipt row per pointer event — `POINTER-TRACE kind=<PRESS / MOVE / MOVE-DUP / IDLE / IDLE-DUP> id= ts= frame= pos= contact= update= intermediates= move-count=` (`MainWindow.xaml.cs`, `TracePointer`). Read ONCE at construction, so a gesture cannot change its own instrumentation half way through. **It is what IDENTIFIED `move != k`**: the extras carry the SAME `FrameId` AND `Timestamp` AND position as an event already applied, so they are XAML RE-DELIVERING a frame rather than new input, and they multiply with the idle gap after each move (settle 10 ms: none; 800 ms: five). The shell now suppresses a repeated frame and reports `dup-frames=` on its `POINTER` row; this knob is how the finding is re-driven. Off by default because a drag writes one row per event into the file that is also the oracle — and it is safe to leave on during a real sitting only because the title carries the RUN's verdict rather than the last row's (`TitleVerdict`) | *(unset: no trace)* | `pointer`, `retained` | interaction |
| `SB_TOOL` | which tool the pointer drives, as an INDEX into the core's list (`TOOL_IDS` in `ffi_pointer.rs`, 27 since W5-1), checked at first layout against `jas_tool_count` before any scene is enqueued (`MainWindow.xaml.cs`, `StartFirstLayout`). **A value that is not an index below the count is refused BY NAME and the run stops**: a run that asked for a tool and silently got selection would report a gesture the tool never saw. Since W5-2 every index is answered: unpressed moves are forwarded with `MOD_DRAGGING` clear (the pen draws its rubber band from them), and the core proves an unpressed move changes no tool's document. ⚠️ Keys and double-click are NOT forwarded yet (W5-3), so a tool that commits on Enter or a double-click cannot commit that way | `0` | all | interaction |
| `SB_TOOLBAR` | **ON BY DEFAULT under `SB_SCENE=app`** since step 3 (2026-10-11); `0` turns it off (`PaneKnobs.Toolbar`). Shows the TOOLBAR pane, `layout.yaml`'s `toolbar_pane`, in a left 72-unit column, planned by the core (`jas_panel_plan`) and drawn by a second `PaneView` exactly as the dock is (`MainWindow.xaml.cs`; `TOOLBAR OPEN` / `PANEL DRAWN panel=toolbar_pane` rows). **A value that asks for it on any other scene is REFUSED by name** (`RUSTFAIL TOOLBAR REFUSED`), never ignored; `0` asks for nothing and is never refused. It went default-on once the pane verdicts were shown to read their own pane beside it (#343), with `selection.drag` re-frozen for the narrower canvas. | unset (the toolbar, under `app`) | app | interaction |
| `SB_CANVAS_TABS` | **ON BY DEFAULT under `SB_SCENE=app`** (STATUS-flask §255); `0` turns it off (the same `PaneKnobs.Toolbar` rule). Shows the CANVAS STRIP above the drawing surface: `layout.yaml`'s `canvas_pane`, planned by the core and drawn by a third `PaneView`, which holds the document tabs (#403). The strip's height, and the surface's top margin, are the y the plan places `drawing_surface` at, so the surface is resized ONCE when that plan arrives (`CANVAS STRIP height=… was=none` row; `PANE OPEN key=canvas` / `PANEL DRAWN panel=canvas_pane`). A tab row is a chrome container carrying `bind.active`, drawn as a box behind its leaves (`boxes=` / `boxes-active=` on `PANEL BUILT`). The close button is drawn but not wired: its row has no id. **A value that asks for it on any other scene is REFUSED by name** (`RUSTFAIL CANVAS TABS REFUSED`); `0` asks for nothing. | unset (the strip, under `app`) | app | interaction |
| `SB_TOOLBAR_SYNTH` | a widget id of the toolbar's plan (e.g. `btn_shape_slot`): one click on it, queued after the toolbar opens, through the method a person's click reaches (`via=synth:toolbar`) -- the toolbar's twin of `SB_PANEL_SYNTH`. The P4.4 predictor counts it as a replay (its click republishes the menu). **With the toolbar off (`SB_TOOLBAR=0`, or a scene other than `app`) it is REFUSED by name** (`RUSTFAIL TOOLBAR SYNTH REFUSED`). | unset (no click) | app | interaction |
| `SB_TOPMOST` | `1` keeps the window at the top of the z-order, so a console that appears later cannot cover the canvas in a capture — Windows Terminal ignores `-WindowStyle Hidden`, measured across three consecutive runs. It needs an `OverlappedPresenter` and is SILENTLY SKIPPED on any other kind (`MainWindow.xaml.cs:136-140`), so a full-screen run is never topmost. Opt-in, so every timing already on record keeps meaning what it meant | *(unset: normal z-order)* | all | benchmark |
| `SB_UI_STALL_MS` | milliseconds the XAML thread sleeps, posted to it from the scene. O3's ORACLE-LIVENESS control: `Responding` must read `False`, because an oracle that cannot say `False` says nothing when it says `True`. **Set ALONE it now writes O3's `STALL` row too** — the sleep's own continuation posts a `UiStallDoneCmd`, which arms the same latch the render arm arms, so the post-stall drain writes `STALL render-stall=0ms ui-stall=<n>ms` with `stall-tid` naming the XAML thread and a `UI-STALL DONE` row before it. Before this repair the row came only from the render arm's drain, so this knob alone wrote nothing and the harness timed out at 140 s. With `SB_RENDER_STALL_MS` also set the RENDER arm owns the single row and this one is named on it. Unset it and `SB_RENDER_STALL_MS` together and the `stall` scene refuses. Combining it with `SB_PAINT_ON_UI=1` cannot hang: the paint step's hand-over to the sleeping thread refuses by name after 5 s | *(unset: no UI-thread stall)* | `stall` | interaction |

## How the harness runs a scene

Two entry points, and the division between them is the point. `verify_window.ps1`
launches ONE app in session 1 and asserts a window; `sitting.ps1` drives a LIST
of scenes through it and closes its own totals. (Three more files sit behind
them — the assertion bodies, the shared launch/wait/stop, and the session-1
gesture; see the harness section below.)

```powershell
powershell -File prototypes\sb_winui\sitting.ps1 `
    -Scenes goldens,document `
    -Svg    test_fixtures\svg\complex_document.svg
```

What `sitting.ps1` does, in order, and every step of it is a trap already paid
for:

1. **It refuses if the shell is not built**, printing the real SDK path — the
   `dotnet` on PATH is runtime-only and shadows the SDK, so a bare
   `dotnet build` prints the same error as a machine with no SDK at all.
2. **It rebuilds the cdylib first, every time** (`cargo build
   --no-default-features --features d2d,ffi --lib`) and refuses to launch if
   that fails. THE LAST LANE TO TOUCH `target/` DECIDES WHAT THE SHELL LOADS: a
   `--features ffi` test lane overwrites `jas_dioxus.dll` with a library that
   compiles the painter out entirely, and the shell then dies with
   `EntryPointNotFoundException` on a symbol that exists in the source.
   Measured 2026-09-03: 7,351,296 bytes fails every scene, 7,766,528 bytes
   paints 21/21. `-NoRebuild` skips it and is only for someone who has just
   built it.
3. **It resolves the document to an absolute path** and refuses if it is
   missing — but only when the scene list contains a scene that opens one.
4. **It sets the scene and the document per iteration** (`SB_SCENE`, `SB_SVG`)
   and calls `verify_window.ps1` once per scene, requiring
   `JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK` in the title. Requiring
   `| RUSTOK` is what turns a window-existence oracle into one that asserts the
   Rust half: the title is matched as a substring, so a bare title passes a
   window whose title says `RUSTFAIL`, and passes a capture taken before
   anything was drawn — its pixel arm measures the whole desktop, where the
   WALLPAPER supplies every colour it counts.
5. **It reads the receipt out of the title** — `RUSTOK (.+)$` — and survives
   its own absence: a failing scene has no `RUSTOK` line at all, and the
   obvious `.Matches.Groups[1]` throws on the exact path where the summary
   matters most.
6. **It closes its totals.** A scene attempted and landed in neither column is
   a lost row, and the runner declares its own verdict void rather than let a
   headline imply the rest.

`verify_window.ps1 -Title <substring> -Exe <absolute path> [-Seconds n]
[-ExpectColor r,g,b]` launches the exe through an interactive scheduled task in
session 1, captures the desktop, asserts the title and the pixel statistics, and
tears down. **`-Exe` must be absolute** — the task's working directory is not the
caller's, so a relative path resolves against `C:\Windows\system32`, the app
never starts, and the whole run reads as an ORACLE failure rather than a bad
argument. It refuses by name instead. **The teardown is now PID-scoped and
`-Stay` / `-Stop` exist** — see "The harness — run and stay, dry runs, and the
assertions" below; this section describes the shape, that one describes what it
gained.

A scene not in `sitting.ps1`'s list is run by setting its knobs and calling
`verify_window.ps1` directly. The knob table above is the complete list of what
can be set, which is the whole reason it is gated.

## Measured — and which shell each number came from

**The benchmark loop was moved into `Benchmark()` verbatim**, so the one-shot
shell's numbers are still comparable with a `benchmark` run today: same frame
count, same first-frame exclusion, same two routes. What is NOT comparable is
anything taken through a resize — on the one-shot shell a `SizeChanged` ran the
whole loop, and on the retained canvas it costs one frame.

⚠️ **AND EVERY SURFACE LABEL BELOW WAS TAKEN UNDER A CONVENTION THAT NO LONGER
HOLDS. THE TABLES ARE NOT REWRITTEN.** Until the shell wave the swapchain was
sized in DIPs and the row's label multiplied by the composition scale to name
the screen; since it, the surface IS physical, and on 2026-09-04 the
`BENCHMARK` row was measured applying the scale a SECOND time —
`2858x1429DIP buffer @scale 1.5x1.5 -> 4287x2144px on screen`, on a panel
3840 px wide. `4287x2144` is not a size this machine can display. The label is
repaired (`surface=<W>x<H> physical @scale <sx>x<sy> (client <W>x<H> DIP)`,
named ONCE) and the harness refuses the old shape by name rather than reading
its DIP half. **A number keeps the label it was taken under**: `1904x941` below
is a DIP surface written by a DIP-unaware shell, and it is not the same
measurement as a `1904x941` written today would be.

### The ONE-SHOT shell, 1904x941, hardware, 300 frames each (2026-08-24)

| route | steady-mean | min | max |
|---|---|---|---|
| DIRECT paint (zero-copy) | **0.92 ms** | 0.48 | 1.38 |
| OFFSCREEN paint + GPU copy | **1.07 ms** | 0.63 | 1.73 |

**The full-surface GPU copy costs ~0.15 ms, about 16% on top of the paint.**
That is the figure S-C exists to weigh, and it is now measured rather than
assumed. `Present` is ~5.2-5.5 ms on both routes: vsync-bound at
`SyncInterval 1`, identical either way, so it does not separate them.

**The first frame is excluded from every mean and reported separately** — it runs
2.3-4.3 ms against a 0.5 ms steady state, and an earlier version of this harness
folded a 1092 ms first frame into a "mean" of 19.20 ms that described nothing.

### The ONE-SHOT shell, re-measured at a second surface size — and the area model is dead

Four runs, one session, one binary: `{direct, offscreen}` x `{default,
fullscreen}`, 300 frames each. The default pair is the CONTROL, so the comparison
never has to cross sessions.

| run | surface | Mpx | paint mean | present mean | **present max** | paint+present |
|---|---|---|---|---|---|---|
| DIRECT | 1904x941 | 1.79 | 1.14 | 5.09 | **11.95** | 6.23 |
| OFFSCREEN | 1904x941 | 1.79 | 1.26 | 4.92 | **6.25** | 6.18 |
| DIRECT | 2560x1405 | 3.60 | 1.14 | 5.30 | **12.20** | 6.44 |
| OFFSCREEN | 2560x1405 | 3.60 | 1.27 | 4.92 | **6.50** | 6.19 |

**The copy is 0.12 ms at 1.79 Mpx and 0.13 ms at 3.60 Mpx. Area doubled; the copy
grew 8%.** A linear-in-area model predicted 0.24 ms. **It is dominated by fixed
cost, not bandwidth**, across this range — so "16% on the paint" is a ratio that
falls as documents get real AND does not climb as windows get bigger.

**Per frame the routes are indistinguishable**: totals 6.18-6.44 ms all bracket
the 6.25 ms vsync interval at this display's 160 Hz. ⚠️ **But the tail reverses
the mean** — `present max` hit 11.95 and 12.20 ms on both DIRECT runs (nearly two
intervals: a dropped frame) against 6.25 and 6.50 ms on both OFFSCREEN runs.
2 of 2 versus 0 of 2.

⚠️ **The control did not reproduce its own banked figure**: paint was 0.92 ms on
08-24 morning and 1.14 ms in this session, +24%. **The cross-session drift is
larger than the effect being measured**, which is why the copy is only ever
quoted as a within-session delta.

⚠️ **`present max` is a MAX and reads like a typical cost.** The 12.20 ms cell
is a tail; the mean beside it is 5.30 ms. Quoting the max as the present cost
overstates it by 2.3x, and the two live in adjacent columns of one row.

### ⛔ DEFECT FOUND BY THIS RUN: the swapchain is sized in DIPs, not pixels

`SB_FULLSCREEN=1` reports **2560x1405, not 3840x2160**. The desktop is at 150%
scaling: 3840x2160 physical is 2560x1440 in DIPs, less 35 DIPs for the status
row. `Canvas.SizeChanged` gives DIPs and that value goes straight into swapchain
creation.

**So the core renders 3.60 Mpx and the compositor upscales 1.5x to fill 8.29 Mpx**
— on a Vector Illustration Application, a fidelity defect rather than a tuning
detail. It is invisible in every timing above because it makes the work smaller
for both routes equally. **Not fixed here**: it is real work with consequences
for the pen pipeline, and it belongs on a backlog rather than inside a
measurement run. It also means the true physical-4K copy cost remains unmeasured.
The pointer path is written to be right on both sides of that fix: it multiplies
by the composition scale and the core divides back, which is an identity today
and stays correct once the buffer is sized in pixels.

⭐ **ADDRESSED IN THE SHELL, NOT YET MEASURED (the first-run repairs).** Two
things were wrong at once and only one of them was named here. The swapchain
took the DIP size (this row), and the process was DPI-UNAWARE, so
`CompositionScaleX` read **1** and the multiply above was an identity for the
wrong reason — the numbers in this row were taken through a virtualised window.
Both are changed: `app.manifest` declares `PerMonitorV2`, and the surface is
`DIP × CompositionScale`. **Nothing below is a measurement of the repair.**
On a 150 % display the reported surface should move from `1904x941` to
`2856x1464`, the pointer rows' `scale=` from `1` to `1.5`, and
`dpi-for-window=` from `96` to `144`; the physical-4K copy cost becomes
measurable for the first time. Every one of those is the box's to read.

### The RETAINED CANVAS, measured on kenai 2026-09-03

These rows are the new shell's, taken on the box; nothing here is inferred from
the tables above.

| what | reading |
|---|---|
| a repaint caused by a pointer event | **~1.9 ms**, `frames=1` on every `REPAINT` row |
| the same event on the ONE-SHOT shell | **373 ms** per `SizeChanged`, because the resize path ran the whole 60-frame loop |
| `Present` on the DIRECT route | **4.8–5.06 ms regardless of surface** — vsync-bound, the same flatness the offscreen route showed |
| `hit=PANEL` vs `hit=SIBLING` | both arms fired, **identical coordinates**; the decision is `panel` |
| the `document` control's engine counters | `engines-created=2 engines-freed=1` — the retained engine plus the control's own, freed before the count is read |
| the `retained` walk's engine counters | `engines-created=1 engines-freed=0` at every stop, which is the claim those rows carry |

⚠️ **`engines-freed` read `0` on the first measurement of the merged shell and
nothing had leaked.** The counters were read inside the `try` while the control's
`jas_engine_free` ran in the `finally` — after the row was composed. The row was
a true statement about a moment one call too early. It is repaired in the code
(free, then count) rather than annotated, because an ordering fact reported as a
count is exactly the shape a reader cannot tell from a leak.

## RESOLVED — and both defects had ONE cause

**S-B checkpoint 3 works. Both routes run 300 frames on hardware with no
failure.** `Present` succeeds every frame, the heap corruption is gone, and the
`E_NOINTERFACE` never returns.

### The cause: the wrong interface pointer

The host handed Rust `Marshal.GetIUnknownForObject(...)` — the object's
**IUnknown** pointer — and Rust called through it as an `IDXGISurface*`. For a
COM object exposing several interfaces those are **different pointers**, so every
call landed on a wrong vtable slot. The fix is one call per site:

```csharp
Marshal.GetComInterfaceForObject(surface, typeof(IDXGISurface))
```

**One bug, two very different symptoms, and that is why it took so long.** On the
direct route the back buffer's IUnknown happens to coincide with its
IDXGISurface, so the paint "worked" and only the later `Present` failed —
`E_NOINTERFACE`, from a call that never names an interface. On the offscreen
route the target is an `ID3D11Texture2D`, whose IUnknown is **not** its
IDXGISurface, so the same code corrupted the heap (`0xC0000374`). A latent defect
that one of two callers could not expose.

Every hypothesis in the table below was **correctly excluded** — none of them was
the cause. The table is kept because the exclusions are what made the remaining
space small enough to see the real one, and because re-running reproduces them.

**The direct route is the one the variant wants** and it works, so the Graphics
Tools install docketed for the Captain is no longer blocking: it was wanted to
explain the `E_NOINTERFACE`, and the `E_NOINTERFACE` is explained.

---

## Historical: the defect as it stood before the cause was found

Kept because the exclusion method is the transferable part.

The chain ran end to end and the last step failed. **Rust's paint returned 0**;
`Present` then returned `0x80004002`.

**The reproduction is exact.** `SB_SKIP_PAINT=1` acquired the back buffer and
did everything else identically, without calling Rust:

    SB_SKIP_PAINT=1 -> "RUSTOK presented 1904x941 on hardware"     Present SUCCEEDS
    (default)       -> "Present 0x80004002 [paint rc=ok]"          Present FAILS

⛔ **`SB_SKIP_PAINT` is REMOVED; both lines above are retained as NARRATIVE.**
No line of the shell has read it since the cause was found, it has no row in the
knob table — which is the complete list — and setting it today does nothing at
all. It is kept here because the two-line contrast is what named the variable,
and a reader who tries to reproduce it deserves to know that before the run
rather than after.

So the variable is the Direct2D paint, not `GetBuffer`, and not the shell.

**Ruled out by experiment, each one run rather than reasoned away:**

| hypothesis | result |
|---|---|
| interface dispatch is broken | NO — `GetDesc1` returns a healthy 1904x941, buffers=2 |
| `Present` specifically | NO — `Present1` fails identically |
| the derived-interface `new` redeclaration | NO — presenting via base `IDXGISwapChain` fails identically |
| the D3D device was removed or reset | NO — `GetDeviceRemovedReason` reports device ok |
| `ISwapChainPanelNative` release | NO — omitting the release changes nothing |
| back-buffer RCW still referenced | NO — releasing it changes nothing (`FinalReleaseComObject` crashes the app: over-release) |
| a second `Present` in one frame | NO — the bisect probe was removed; a single post-paint `Present` still fails |
| D2D still holding the target | NO — `SetTarget(None)` now runs in `SurfaceTarget::Drop` and does not clear it |
| back buffer still bound to the D3D pipeline | NO — `OMSetRenderTargets(0,null,null)` + `Flush()` does not clear it |
| D2D objects destroyed before `Present` | NO — a device cache was tried, did not fix it, and hung the tests (see `surface.rs`) |

**The instrument that would answer it is unavailable.** The D3D11 debug layer
would state the reason outright, and `D3D11_CREATE_DEVICE_DEBUG` fails here
(`dbg=unavailable`) because the **Graphics Tools optional Windows feature is not
installed**. Installing it is a machine change and is the Captain's call, not
this spike's. That is the recommended next step and it is cheap and reversible.

Everything above is instrumented in the code, so re-running reproduces the whole
table rather than requiring it to be trusted.

## Status

**Checkpoints 1, 2 and 3 PASS (2026-08-24).** The shell builds, puts a window on
the desktop, creates a D3D11 device and composition swapchain, binds it to a
SwapChainPanel, and the Rust core paints it through Direct2D for 300 consecutive
frames on both the direct and offscreen routes.

**The canvas landed 2026-09-03.** The engine is held for the life of the window
on a dedicated render thread, the repaint is split from the benchmark, the zero
surface is refused by a three-valued policy instead of clamped, and the pointer
is real. The scenes above are how each of those is observed; the receipt rows
carry the thread ids that prove where the paint ran.

Checkpoint 1's original evidence, kept because the harness is the point:

```
ok  : capture ran in session 1, bounds 2560x1440 at (0,0)
ok  : window present -- SbWinUi: JAS S-B MATERIALIZER CHECKPOINT 1
ok  : real desktop pixels (mean luma 58.4, 1832 colours)
VERIFY: PASS
```

**No D3D, no SwapChainPanel, no Rust yet — deliberately.** The seat breadcrumb
records what it cost to move two variables at once here: a launch-mechanism
fault was briefly believed to be the Dioxus CLI. The chain under test in
checkpoint 1 is exactly *dotnet SDK → WinUI 3 → interactive scheduled task → a
window a session-1 observer can see*.

## Build and verify

```powershell
%LOCALAPPDATA%\Microsoft\dotnet\dotnet.exe build prototypes\sb_winui\SbWinUi.csproj
powershell -File prototypes\sb_winui\verify_window.ps1 `
    -Title "JAS S-B MATERIALIZER CHECKPOINT 1" `
    -Exe   prototypes\sb_winui\bin\Debug\net10.0-windows10.0.22621.0\win-x64\SbWinUi.exe
```

Measured: build 66s cold (57s of it NuGet restore), resolving
`Microsoft.WindowsAppSDK 1.8.260804001`. **No Visual Studio is installed on this
box** — `vswhere` reports zero instances. WinUI 3 is reachable here purely
through the NuGet package plus the already-installed `WindowsAppRuntime` Appx
packages, unpackaged (`WindowsPackageType=None`).

Three toolchain traps apply and are documented in the seat breadcrumb; all
three report a present thing as absent:

1. the `dotnet` on PATH is **runtime-only** and shadows the real SDK in
   `%LOCALAPPDATA%` — a bare `dotnet build` prints the same error as a machine
   with no SDK at all;
2. the same shadowing bites again at **app runtime** (`DOTNET_ROOT` must point at
   the LOCALAPPDATA install, or the app dies with "You must install or update
   .NET");
3. **Smart App Control is at Enforce** and blocks freshly built exes on first
   run; a rebuild clears it.

## Why `verify_window.ps1` exists, and why it does not check `MainWindowHandle`

The agent shell runs in **session 0**; the desktop is **session 1**. Measured
2026-08-23: a session-0 process enumerates **zero** visible top-level windows
while session 1 is running a full desktop, and `MainWindowHandle` reads `0` for a
session-1 process whose window is perfectly fine.

So `MainWindowHandle` reads 0 for a rendering app **and** for a blank one —
identical in both states. That is the same vacuity class
`scripts/check_native_backend_lane.py` was built against, and it fails in the
direction that looks like an application bug. The verifier therefore asserts a
**window title observed from inside session 1**, which only this app can produce,
plus pixel statistics proving the capture is of a real desktop rather than an
empty window station.

## How checkpoint 2 was settled — the ownership question, and what it cost

The recon said the existing `Direct2DPainter` could not feed a `SwapChainPanel`,
and it was right. `HeadlessTarget`
(`jas_dioxus/src/painter/direct2d/device.rs:46`) renders into an **`IWICBitmap`**
via `ID2D1Factory::CreateWicBitmapRenderTarget`, chosen deliberately so the
painter could run headless in CI; pixels left only as a CPU `Vec<u8>`. There was
no D3D11 device, no `ID2D1Factory1`, no `ID2D1DeviceContext` and no swapchain
anywhere in the crate.

**Two facts made the gap much cheaper than it looked, and both held:**

* **`Direct2DPainter` itself needed ZERO changes.** It borrows
  `&'a ID2D1RenderTarget` and reaches the factory through `self.rt.GetFactory()`
  rather than storing one. In windows-rs 0.62 `ID2D1DeviceContext` derefs to
  `ID2D1RenderTarget`, so `Direct2DPainter::new(&*device_context)` compiles
  unchanged. All 14 trait methods, `geometry.rs`, `convert.rs` and `text.rs`
  were already target-agnostic. The gap was entirely in the *device*.
* **DXGI was already compiled in.** `Win32_Graphics_Dxgi_Common` transitively
  enables `Win32_Graphics_Dxgi`, so `IDXGIFactory2::CreateSwapChainForComposition`
  and friends were present; only `Win32_Graphics_Direct3D11` had to be added to
  the `windows` crate features.

**`ISwapChainPanelNative` still has zero hits in windows-rs** — it lives in
Windows App SDK metadata, so it is hand-declared on the C# side, which calls it.

**The ownership question is DECIDED, and the decision is C#.** The shell owns
the D3D11 device, the composition swapchain and the back buffer; the core is
handed a surface pointer per frame and paints into it. What made the choice was
not the graphics but the threading rule: BL2 says every call for an engine must
happen on the thread that created it, so the thread that paints must be the
thread that owns the retained document — and that thread also has to own the
device it paints through. The alternative (Rust owns the swapchain, the host
passes a panel) would have put the engine's thread affinity on the far side of
the seam.

The FFI surface is no longer silent about painting either: `jas_paint_frame`,
`jas_paint_document`, `jas_paint_scene`, `jas_load_svg`, `jas_pointer_event`,
`jas_set_dpi_scale`, `jas_set_tool`, `jas_selection_len`, `jas_document_json`,
`jas_instr_counters_json` and `jas_free` are all bound in `JasCore.cs`, and each
carries its ownership and threading rule (BL1–BL6) in the doc comment above its
`DllImport` rather than in a document beside it.

S-B has no ruled kill-gate; if a point is reached where one is needed to judge
whether the variant is dying, that goes back to the Captain rather than being
invented here.

## The harness — run and stay, dry runs, and the assertions

*(The section "How the harness runs a scene" above is the shape; this is what the
harness gained in the node that added the assertions. Five files now, not two.)*

Seven PowerShell files (the eighth in this directory, `run_4k_sweep.ps1`, is
the standalone 4K re-measurement and is referenced by nothing here):

| file | what it is |
|---|---|
| `sitting.ps1` | drives a whole sitting; also `-Stay` / `-Stop` |
| `verify_window.ps1` | drives ONE scene, waits on its completion row, asserts the observables |
| `verify_assertions.ps1` | the assertion bodies, dot-sourced by the one above |
| `harness_common.ps1` | launch / wait / stop / row-reading / cross-run receipts, shared by both entry points |
| `send_hand.ps1` | the session-1 `SendInput` gesture the real-input observable needs |
| `screen_saver.ps1` | whether a screen saver is up, which would take every press; ends one that asks for no password |
| `sample_liveness.ps1` | the session-1 `Responding` sampler O3 needs — see below, the session-0 reading was measured VACUOUS |
| `harness_selftest.ps1` | the row and document readers, driven with no app, no window and no session — **the only part of this harness CI can exercise**, and the part the box has twice measured wrong |

**Run and stay (F-2), PID-scoped throughout:**

```powershell
powershell -File prototypes\sb_winui\sitting.ps1 -Stay          # prints STAY pid=<n>, does NOT kill
powershell -File prototypes\sb_winui\sitting.ps1 -Stop <pid>    # kills BY PID ONLY, drops the task
```

`-Stay` waits — bounded, with a named refusal on timeout — for the app's own
`RUSTOK STAY pid=<n>` row before printing anything, and refuses by name while a
recorded stay pid is still alive (`-Force` for a deliberate second instance).
`-Stop` refuses if that pid is not an `SbWinUi`, and refuses if it is already
gone rather than reporting a clean teardown.

**A sitting, and a dry run of one:**

```powershell
powershell -File prototypes\sb_winui\sitting.ps1 -DryRun        # resolve every knob, launch nothing
powershell -File prototypes\sb_winui\sitting.ps1                # benchmark x2, document, retained, stall, pointer x3, goldens
powershell -File prototypes\sb_winui\sitting.ps1 -Scenes o6    # the two O6 runs: the squeeze, then the probe
powershell -File prototypes\sb_winui\sitting.ps1 -Scenes q6    # one app run with the Align pane's synthetic replay (Q6)
powershell -File prototypes\sb_winui\sitting.ps1 -Scenes mw    # one app run with the Magic Wand pane's value replay (V1-V6)
```

`-DryRun` (alias `-WhatIf`) exists on both entry points: it prints the resolved
plan — scene, completion row, derived timeout, forwarded environment, teardown,
the gesture's chosen point — and launches nothing. The box is expensive; a plan
that can be read before it is spent is cheaper than a run that measured the
wrong thing.

**What `verify_window.ps1` now does that it did not:**

* **The teardown is PID-scoped.** It kills the process it launched and no other,
  and refuses if that pid is already gone. The old name sweep killed every
  instance on the desktop, including a `-Stay` somebody was looking at.
* **Every wait is on a row, not a clock.** Each scene has a completion row and a
  derived bound (the stall's bound is derived from its own knobs, so a 20 s
  stall is never torn down mid-stall). A timeout prints
  `NOT RUN: timed out waiting for <row>` by name.
* **It asserts.** Every observable is checked against the rows the run wrote and
  reported `PASS` / `FAIL` / `NOT RUN` **by name, with the row it read**. An
  assertion that cannot be evaluated is `NOT RUN` — never a pass — and the run
  exits 6 (`VERIFY: INCOMPLETE`) rather than 0.
* **The gesture is real and aimed from outside.** `-Hand` dispatches
  `send_hand.ps1` as a session-1 scheduled task after the shell writes its
  before-dump; the element and the delta are chosen from that dump, which the
  shell wrote and never reads back. `-HandMoves` varies k; `-HandEmpty` aims at
  empty canvas as the negative control; `-SynthFromDump` drives the same chosen
  point through the synthetic-drag knob as the seam's positive control.
* **The camera is timed on a row.** The DXGI capture in the `retained` scene is
  taken on the shell's own `FIRST-PRESENT` row. Everywhere else it is a
  demonstration, and the harness says which it is.

Exit codes: `0` pass · `1` fail · `2` window ok / pixels inconclusive · `3`
totals did not close · `6` incomplete (assertions `NOT RUN`, none failed).

### The assertion table — every assertion, and its exact expected reading

Each one prints `PASS` / `FAIL` / `NOT RUN` **by name, followed by the row it
read**. `NOT RUN` is a third verdict, never folded into either other: an
assertion that could not be evaluated has not held, and it has not failed.

**⛔ THE TABLE BELOW IS THE ONE THE RUNS ON THE BOX RE-CUT — TWICE.** Nine rows
changed after the first sitting and six more after the second, because the
harness was executed and the rows it produced said so — not because anyone
re-read it. Where a row differs from the node that introduced it, the reason is
the measurement, and it is named.

✅ **CLOSED 2026-09-06, and this paragraph says so where it used to say the
opposite: `move` exceeding `k` is IDENTIFIED and fixed at the source.** It was
carried here as a named open finding for two waves — characterised across 13
configurations on kenai 2026-09-04 by varying the injector's per-step pause
(k=7 over 70 ms reads 7, the same k=7 over 280 ms reads 8, k=1 over 300 ms reads
2, k=2 over 800 ms reads 4), so a function of the DRAG'S DURATION and not of k,
with the source called "a periodic system arrival … characterised, not
identified".

**It was not an arrival at all.** `SB_TRACE_POINTER` showed XAML RE-DELIVERING a
pointer frame the shell had already applied — same `FrameId`, same `Timestamp`,
same position — while the contact sat still, so the repeats multiply with the
idle gap after each move (settle 10 ms: none; 800 ms: five) and every one of
them had been driving the core with a point it already had. Everything below the
app was excluded FIRST by measurement: `probe_hold.ps1` drives a bare Win32
window with this harness's own injector construction and reads arrivals == k
exactly, in both input stacks, held and repainting. `MainWindow.OnPointerMoved`
suppresses a repeated frame and reports the count as `dup-frames=`.

⛔ **AND THE RULING THAT WAS WRITTEN AGAINST THE BEHAVIOUR IS RE-CUT.** O4.4's
budget existed because the source was an open finding; that premise is refuted,
so `move == k` is now asserted at EVERY duration and the 160 ms boundary is
history rather than code. A budget whose stated reason has been withdrawn would
absorb a new duplicate shape in silence — the exact failure the suppression
exists to prevent.

#### O1 — the retained document (`-Scene retained`)

| name | expected reading |
|---|---|
| `O1.0 surface(A) == surface(A')` | **PASS**, both at the same `surface=WxH`. A mismatch is `NOT RUN: surface mismatch` and every hash clause inherits it — a hash comparison across two surfaces is not a comparison |
| `O1.1 engines-created == 1 && engines-freed == 0` | **PASS** on all four hash rows |
| `O1.1b all four hash rows present` | **PASS**; fewer than four is `NOT RUN` |
| `O1.2a the SELECTED element CHANGED between the dumps` | **PASS**, printing the path it read and where that path came from. **RE-AIMED:** it reads the element at the after-dump's `selection[0].path` — **the app's own answer to which element the gesture took** — and no longer the harness's own choice. The second sitting FAILED it on a run in which the gesture was perfect: the chooser aimed at the largest filled shape (`$.layers[0].children[0]`) and the app selected the topmost one over that point (`$.layers[0].children[2]`), which had moved by exactly the asked delta. With `mutation=NONE` it is `NOT RUN: no gesture`, never a FAIL; with no `selection[0].path` in the dump it reads the harness-chosen path and SAYS SO |
| `O1.2b the SELECTED element moved by the asked delta` | **PASS**, printing `moved (dx,dy) against the asked (37,23), tolerance +-0.667 DIP (1/scale, scale=1.5), reading <rule> at <path>`. **RE-CUT TWICE:** the subject is the selected element (above), and the tolerance is `1/scale` DIP — the same one O4.6 passes on — rather than a fixed document unit. The position is read by ONE RULE on both dumps and **the rule is printed**: `the x/y pair`, `the cx/cy pair`, or `the origin of its bounding box (min over this element and its descendants)` for a container, a line, or anything else. Two readings taken by different rules are `NOT RUN`, not a delta. `NOT RUN: no gesture` under `mutation=NONE`; `NOT RUN` naming the transform if the tool moved by transform |
| `O1.2c the app's selected path == the harness-chosen target path` | **NEW, and it is the clause that would have named the defect in one line.** **PASS**, both `$.layers[0].children[2]`, printing the aim point, the shape whose centre it is, and the rule that resolved the target. ⛔ **A mismatch is a FINDING ABOUT THE CHOOSER, NOT ABOUT THE APP** — the app's hit test is the authority on which element a press takes, and O1.2a/b are read against its answer either way. **Since #355 the law is PAINTED GEOMETRY** (`transcripts/SELECTION_TOOL.md` § Hit test: painted geometry; the reference's `doc_primitives.hit_test` scans layers and their children in REVERSE document order and returns the first `[li, ci]` whose painted geometry is under the point, not the deepest leaf). The harness does not port that law. It aims only at **the centre of the largest FILLED shape that nothing later in the scan may paint over** (`Test-SbMayPaint`, an over-approximation: a line within stroke width + 3, a text within two em per character, anything transformed or unreadable anywhere), so at the aim **the box rule and the painted rule give the same answer by construction**: the shape's own top-level child. `harness_selftest.ps1` replays the law's shared corpus (`test_fixtures/algorithms/painted_hit.json`) and fails if the mirror would call any expected hit impossible. No shape qualifies: the chooser returns nothing and the run refuses by name. `NOT RUN` when the dump carries no selection |
| `O1.3 hash(A) == hash(D)` | **PASS**, both the same 64-hex at the same surface |
| `O1.4 A-MUT == A'` | **PASS** — RETENTION across the round trip. **This clause still asserts under `mutation=NONE`**, and it is the one that carries the claim |
| `O1.5 H1 != A-MUT` | **PASS** |
| `O1.6 A != A-MUT` | **PASS** — but `NOT RUN` under `mutation=NONE`: with no gesture `A == A-MUT` is a CONSTRUCTION, and a red there would convict the pointer seam of a run that never drove it. `mutation=REAL` or `mutation=SYNTHETIC` is what licenses asserting it |
| `O1.7 probe colours` | **PASS** only with `-ProbeCapture`; otherwise `NOT RUN` with the three counts printed anyway |

#### O2 — the resize drain, priced against ONE FRAME

| name | expected reading |
|---|---|
| `O2.1 one cause=resize row per drain, frames=1` | **PASS** — every `cause=resize` row reads `frames=1` |
| `O2.2 event_total <= 2 x one benchmark frame (same sitting, same route, same surface)` | **PASS**, printing `event_total(paint P + present Q) = R ms at surface S, against 2 x one benchmark frame (F ms) = B ms band`. **RE-CUT:** the old band was `2 x present-mean`, which asserted that paint costs no more than present and redded in all four runs of the first sitting while its subject improved 110–275×. The band is now ONE FRAME from the SAME sitting's `benchmark` run, and it is `NOT RUN` **by name** when that run is missing, when it was measured on another route (`Repaint` is always DIRECT), or when it was measured at another surface. **RE-POINTED:** the band's surface is read from the `BENCHMARK` row's `surface=` FIELD, and the pre-repair label is REFUSED by name rather than half-read. The second sitting refused O2.2 on a surface mismatch that was a LABEL and not a geometry — the row said `-> 4287x2144px on screen` for a 2858x1429 surface on a 3840-wide panel, because the label applied the composition scale a second time after the surface became physical. The numbers it printed anyway would have passed, 2.50 ms against an 11.94 ms band |
| `O2.3 event_total < before / 10` | **PASS**, printing the measured factor. `before` comes from `-Before <ms\|path>` and from nowhere else; unsupplied it is `NOT RUN`. Both sides name their route — the "before" was taken on OFFSCREEN+copy and every `REPAINT` row is DIRECT |

#### O3 — residency by tids, liveness in SESSION 1

| name | expected reading |
|---|---|
| `O3.1 paint-tid == present-tid == render-tid != ui-tid (rows that PAINTED)` | **PASS** over the rows that PAINTED, with the count printed. **NARROWED TWICE:** `DUMP` rows carry the tid tail with `paint-tid=0`, so a residency claim over them prices a frame that does not exist; and the pool it narrows is now the rows the RENDER THREAD wrote (below). Zero painting rows is `NOT RUN` |
| `O3.2 render-has-dispatcher=false (rows the RENDER THREAD wrote)` | **PASS** over the rows whose `render-tid` is a non-zero integer, **with the count printed and zero examined rows `NOT RUN`**. **RE-POINTED, AND THIS WAS 8 OF THE SECOND SITTING'S 11 FAILS** — one row, once per run. `STARTUP` is written at first layout ON THE UI THREAD, before the render thread exists: its whole tid tail was zeros and its `render-has-dispatcher=true` described the XAML thread, so the clause convicted a thread that had not started. The shell now prints `render-tid=n/a paint-tid=n/a present-tid=n/a render-has-dispatcher=n/a` on such a row — **a row must not carry a field it cannot mean** — and keeps `ui-tid`, which the writing thread does know. `n/a` and the pre-repair `0` are excluded by the same predicate, so a bisected build reads correctly. ⛔ A REPAINT row reporting a dispatcher **still reds**; the arm that proves it is in `harness_selftest.ps1` |
| `O3.3 Responding at t=2,5,10 (session 1)` | **PASS** with `True x3` **and a non-zero `MainWindowHandle` at every sample**. **MOVED INTO SESSION 1:** the session-0 reading was measured VACUOUS — `MainWindowHandle` is 0 across the session boundary and `Responding` returns True whenever it is, proved by a positive control (a shell with no window at all also read True). A sample with a zero handle is `NOT RUN: no window handle in session 1`. The session-0 readings are still printed, as a NOTE, beside the session-1 ones <!-- claim-check: not-a-claim: a measurement in this prototype's dated results record, not a verification claim about the shipped app --> |
| `O3.4 exactly ONE cause=resize row after the stall` | **PASS**, at the LATEST size, matching `painted-after-stall=` |
| `O3.C1 SB_UI_STALL_MS oracle-liveness control` | **PASS** iff `Responding` reads **False** at ≥ 1 session-1 sample. A control that never says False makes every True uninterpretable. **If it reads `True x3` with non-zero handles AND the shell's `UI-STALL DONE` row witnesses the sleep, that is a finding about the run** — the instrument has been repaired and the stimulus is proved, so the reading convicts. With no `UI-STALL DONE` row it is `NOT RUN` instead: an oracle that will not convict and a sleep that never happened are different findings, and the FAIL direction is the one that needs the witness <!-- claim-check: not-a-claim: a measurement in this prototype's dated results record, not a verification claim about the shipped app --> |
| `O3.C2 SB_PAINT_ON_UI=1 design-red control` | **PASS iff the tid assertion FAILS**, counted over the PAINTING rows |

#### O4 — real input (`-Scene pointer`, and the gesture inside `retained`)

| name | expected reading |
|---|---|
| `O4.1 pointer=REAL` · `O4.2 doc=HELD` · `O4.3 loads(shell) >= 1` · `O4.5 selected == 1` | **PASS** |
| `O4.4 move == k (the extras are identified and suppressed)` | **PASS**, printing `move=<n> k=<k> extras=<e> post-press=<ms>ms`. **RE-CUT 2026-09-06 BY ITS OWN AUTHOR, BECAUSE ITS PREMISE WAS REFUTED.** It read `move >= k` with the extras priced at `0 ≤ extras ≤ ceil(post_press_ms / 160)`, and that budget existed for exactly one stated reason: the source was an open finding and could not be charged to the app's counting. It can now — the extras were re-delivered pointer frames and the shell suppresses them — so the budget is withdrawn rather than left loose. A budget whose reason has gone is not a lenient assertion but an assertion about nothing: it would absorb a NEW duplicate shape, one the `FrameId`/`Timestamp`/position triple does not catch, in perfect silence. `move < k` still FAILS by name — coalescence, a UIPI discard, or a normalized-grid collision, and the receipt counts them. ⭐ **A run whose receipt carries no `post-press-ms=` is now ASSERTED rather than `NOT RUN`**: the duration is printed and never consulted, so the old arms' abstention has no subject. Post-repair readings, all exact: k=1@300, k=2@800, k=4@100, k=7@10, k=7@40 |
| `O4.4x dup-frames= is reported by the shell` | **RE-CUT, NOT DELETED, AND ONTO THE JOB NO ARM HELD.** It used to assert `move == k` under the 160 ms boundary and was "the arm that keeps teeth"; O4.4 now does that at every duration, so that job is not vacated but promoted. Its new job: **the duplicates did not stop, and `dup-frames=` is the only surface that still says so.** Before the repair, the proof the phenomenon existed WAS O4.4's extras count; after it the extras are zero by construction, and nothing asserted this field's value — only a lexical case proving `frames=` cannot match inside `dup-frames=`. **PASS**, printing `dup-frames=<n>`. ⚠️ **It asserts the count is REPORTED and well-formed, not that it is correct** — a shell that kept suppressing but stopped incrementing would read `dup-frames=0` with `move == k` and pass; that residual hole is diagnostic only, because a shell that stopped SUPPRESSING is caught by O4.4 when the repeats reach the core. `sitting.ps1`'s third `pointer` run at `-HandSettleMs 10` is kept on a new reason too: at 70 ms `dup-frames` is 0 and at the default 280 ms it is 1, so the two hand runs bracket the suppression and show the verdict does not DEPEND on it |
| `O4.6 (release@ - press@)/scale == the asked delta` | **PASS** — but **only when the `STARTUP` row reads `dpi-awareness=DPI_AWARENESS_PER_MONITOR_AWARE` AND its `dpi-for-window`/96 agrees with its `composition-scale`**. The awareness alone is not enough: `GetAwarenessFromDpiAwarenessContext` cannot separate PerMonitorV2 from v1, so the pair (`PER_MONITOR_AWARE`, `dpi-for-window=144` on a 150 % panel) is the assertion. Otherwise `NOT RUN` by name with the observed numbers printed anyway — on a virtualised window a coordinate verdict prices the manifest instead of the seam |
| `O4.7 the press point is within 2 px of the asked one` | as O4.6, same gate, offset printed either way |
| `O4.8 the injector's client rect and the shell's surface are the same measurement` | **NEW, and it is the arm that keeps teeth while O4.6/O4.7 are refused.** The expected ratio depends on which shell wrote the rows, and the `STARTUP` row says which — it is never guessed. **With `STARTUP`** (the surface is derived in physical pixels): `client / surface` must be **1.0**. **Without it** (the surface was sized in DIPs): the ratio IS the scale. The first run's `client=2856x1464` against `surface=1904x941` was exactly 1.5 while the shell reported `scale=1`, and that disagreement was sitting in the harness's own receipt as a note nobody could fail |
| `O4.C1` / `O4.C2` | the same oracles read through the empty-canvas and the `SB_SYNTH_DRAG` provenances |
| any of the above with counters at 0 | `NOT RUN: hand refused` — UIPI failure is undetectable at the injector, so a zero is never a pass |

**`-Scale` no longer exists.** It was measured to reach nothing: `send_hand.ps1`
has no such parameter and derives the factor from `GetDpiForWindow`, so a run
driven with `-Scale 1.5` produced readings identical to one without it, down to
the digit. The scale is READ — this run's rows, else the log's history, else 1.0
— and every detail says which of the three.

#### O5 — run and stay

| name | expected reading |
|---|---|
| `O5.1 the STAY pid row names this run's process` | **PASS** — two independent identifications agreeing |
| `O5.5 pre-existing instances survive the teardown` | **PASS** — `N of N` |
| `O5.6 a refusal touched nothing` | **NEW.** `-Stop` VALIDATES BEFORE IT ACTS, and a refused `-Stop` prints `ok  : [O5.6] the refusal touched nothing` naming the task that is still registered and the stay pid that is still alive. The first run measured the opposite: both refusals still dropped a live stay's scheduled task. With no task and no record to observe, it is `NOT RUN` rather than a free pass. A SUCCESSFUL `-Stop` on a pid the record does not name leaves the task and the record alone for the same reason |

#### O6 — the three-valued surface policy, in TWO runs

| name | expected reading |
|---|---|
| `O6.1 RESIZE REFUSED WxH through the REAL link (policy=EVENT)` | Driven by the `SQUEEZE delivered` receipt, which the shell writes **exactly once per squeeze in every outcome**. `delivered <W>x0` with `policy=Refuse` **and** the accompanying `RESIZE REFUSED … policy=EVENT` row ⇒ **PASS**. `policy=Accept` at a zero height ⇒ **FAIL**, a real defect in `SurfacePolicy`. A non-zero delivered height ⇒ `NOT RUN`, and **the height is the evidence**: the manager clamped and the zero never arrived, which a silence would have made look like a bug in the panel. `delivered NONE` ⇒ `NOT RUN: not reachable on this window manager`, **quoting the row**, and `delivered THREW` ⇒ `NOT RUN` naming the throw — two more findings now distinguishable. No delivered row at all ⇒ **FAIL** — since the shell wave its absence is a shell defect, not an ambiguity. ⛔ Its `policy=` is read with an anchored pattern: the row carries `min-height policy=<m>` first, and a first-occurrence reader would return that number and call it the decision |
| `O6.2 no ResizeBuffers and no cause=resize repaint for the refused size` | **PASS**, with the named weakness printed: the shell writes no `ResizeBuffers` row, so that half can only read zero |
| **⛔ THE MEASURED FACT ABOUT O6.1** | **A zero client height is NOT REACHABLE by `AppWindow.Resize(w, 35)` on this window manager** (kenai, Windows 11 26200). Two readings carry it: `PreferredMinimumHeight = 1` was ACCEPTED (`min-height policy=1`), so the presenter is not the floor; and the manager delivered **no `SizeChanged` at all** within the 2 s deadline (`SQUEEZE delivered NONE`). The accept arm proves the machinery works, so `SurfacePolicy`'s zero-height branch is unexercised **because nothing arrives, not because it declined** — and O6.3's PROBE arm is the policy's control. This is a property of the route, not a defect, and O6.1 says so by name instead of reading as silence |
| `O6.3 SB_SURFACE_PROBE accepts and resizes` | **PASS** — accepted, and a resize-caused repaint followed |
| `O6.4a the surface and its hash are unchanged across the refused squeeze` | **PASS** — the two hash rows BRACKETING the refusal, equal in hash and in surface, with no driven resize and no gesture between them. `NOT RUN` by name otherwise. The squeeze run carries **no hand** (a gesture makes the two hashes differ by design) and `SB_POINTER_WAIT_MS=0` to DECLINE the wait rather than pay 30 s for a refusal the plan already knows is coming — both only possible since the shell wave |
| `O6.4 the refused squeeze changed nothing, read together with a probe run that proves the policy can accept` | **PASS** when this sitting's squeeze run read `O6.4a PASS` **and** its probe run accepted. **SPLIT:** the old clause required both knobs in ONE `retained` run, and the first run measured that impossible — the probe moves the surface permanently, so `A'` is never written and `surface(A) == surface(A')` can never hold. ⛔ **The two runs' surfaces are never compared with each other**: `SB_RESIZE=1000x600` through the EVENT route reports a 984×526 client, `SB_SURFACE_PROBE=1000x600` reports 1000×600 exactly |

