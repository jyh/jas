# Testing: the three levels

**Status:** DRAFT, 2026-10-10. It records the three-level testing process the owner ruled on 2026-10-10, together with
the mechanism that exists today and the coverage it reaches. `TESTING_STRATEGY.md` remains the doctrine for what is
verified at which layer; this page is the PROCESS: which level a test belongs to, what decides it, and what a run
must certify.

A naming note, as everywhere: this is a **vector illustration application**.

---

## 1. The three levels

| level | what | cost | when |
|---|---|---|---|
| **1** | unit tests | cheap | any time |
| **2** | automated UI testing of **LOOK** and **FUNCTION**: input is driven by a machine, and results are examined by machine | expensive | on a new UI element, or on a regression |
| **3** | human testing of **FEEL** | the most expensive | ideally once |

**Two hard constraints, the owner's words:**
* **"~100% yaml test coverage."** Every item of the YAML spec has a check, or a stated reason why it has none (§4).
* **A level-3 test "must be level 3, there are no other options."** A thing goes to a human only when no level-2
  observable can decide it.
* **A person's hand is for FEEL, not correctness (2026-11-21).** A reading that an instrument can take is never a
  level-3 test. That includes an agent reading a screenshot against the spec, a probe, an application's side channel and
  the accessibility tree. A correctness entry stays at level 3 only while the instrument it needs is missing, and it
  names that instrument.

**The level-3 tests are listed, sorted by priority, in `docs/LEVEL3_TESTS.md`**, each with the reason no machine can
decide it and the level-2 asset its verdict becomes.

**Every human finding becomes a level-2 item.** A defect a person finds at level 3 is a missing level-2 check. A
missing selection highlight, for example, is a level-1 or level-2 catch.

## 2. What decides each kind of claim at level 2

| claim | deciding observable | form of the check |
|---|---|---|
| **FUNCTION** | the core's **STATE** | the same input script gives the same document, byte for byte (canonical test JSON) |
| **LOOK, structure** | the **WIDGET TREE** | the same spec gives the same tree of widgets: kinds, ids, visibility |
| **LOOK, pixels** | a **SCREENSHOT** | compared against a **FROZEN baseline**, within a stated tolerance |

**A baseline changes only with the spec, never on its own.** A PR that changes a pixel baseline must also change the
spec item that baseline renders, and a tool must enforce this: `scripts/check_baseline_spec_change.py`, run in CI on
every PR's own delta. A baseline is any file under an `e2e_baselines/<item>/` directory; its item maps to the spec
through the input script naming that item (§6). A baseline that changes with no change to that spec passes only when
a commit in the PR declares why, on its own line: `Baseline-Refreeze: <item>: <reason>`. A spec is not the only honest
cause: `selection.drag` was re-frozen once because the app had been wrong, and once because the box's desktop moved
the window. The declaration makes that a named act a reviewer reads, never a silent one.

A baseline is written by the running app and never by hand. When an item's golden moves while no Windows box is there to
freeze it again, `e2e_baselines/awaiting_refreeze.json` names the item and the golden it waits for; the harness
self-test (audit C) then lets the frozen document differ from that golden alone, and the nightly fails the item until it
is frozen. The commit that freezes it takes the row out: audit C fails a row that nothing needs.

**A change to what is drawn has its release note.** `RELEASE_NOTES.md` has an entry for every change to what a saved
document renders. A PR that changes a file of a painting corpus (`test_fixtures/paint/`, `svg_*/`, `text_bounds/`,
`brush_overrides/`), or an existing file of `svg/` or `expected/`, adds an entry, or a commit in it says why none is
due, on its own line: `Release-Note: none: <path or folder/ under test_fixtures/>: <reason>`.
`scripts/check_release_note.py` asks, in CI, on every PR's own delta. It cannot see a change that no golden shows.

**Windows parity is DIFFERENTIAL against the Mac**, fully automated at levels 1 and 2: the same input script must give
the same core state, the same widget tree, and a screenshot within tolerance of the Mac's render.
⚠️ This supersedes, for the Windows-parity comparison only, the "never as cross-app pixels" clause of
`TESTING_STRATEGY.md` §1. That clause still governs every other pair of apps.

## 3. The certificate

Every level-2 run emits a machine-written **certificate**:
* its key is **spec hash × build sha × platform**;
* for each spec item it records the deciding observable and its receipt;
* every uncovered item is **declared**, never omitted.

The first certificate is the YAML coverage census (§4). It is platform-independent because it reads corpora, not a
live app.

## 4. YAML coverage: `scripts/yaml_coverage_census.py`

For every item of the classes it censuses, the census reports the deciding observable and the check that decides it.
An uncovered item goes into exactly one of three bins:

* **NOT_INSTRUMENTABLE:** a level-3 candidate, with the reason stated. Or an action that no control can run: its effects
  are empty on purpose and its `enabled_when` is the literal `false` (`noop`). The census evaluates no expression.
* **NOT_YET_BUILT:** the check is work that has not been done.
* **UNDERSPECIFIED:** the spec does not state the behaviour in a form a check could take its expectation from. For
  example, an action whose only effect is `log`. The statement must change before a check can exist.

The bins come from rules in the tool, never from a hand list.

Spec classes not yet censused are declared with their counts, and a spec class in neither list refuses the run. CI
runs the census's self-test and a full run in the `workspace-json-fresh` job.

**Level 2 in a live app, per port.** `--l2-receipt LABEL=PATH`, given once per port, reads line 1 of each nightly's
newest receipt and prints a `LEVEL-2 LIVE` line with the verdict, the items, panels and dialogs counts as read, the
head and the date. A phase the nightly did not run reads `-`, and a field the receipt does not carry reads `absent`;
neither is ever printed as 0. A receipt that was given and cannot be read prints UNREAD and exits 1. With no receipt
given, the line says UNREAD. The receipts are kept outside this repository, so CI's run prints UNREAD.

**The reading on 2026-10-10** (spec sha256/16 `93c08c304810d2a0`, build `24fd5ca2`, with the counting rules of #321): **184 of 753 censused
item-observables are covered.**

| observable | covered |
|---|---|
| state | 113 of 441 |
| tree | 71 of 106 |
| pixels | 0 of 206 |

The bins:

| bin | count | what is in it |
|---|---|---|
| NOT_INSTRUMENTABLE | 2 | native file dialogs |
| UNDERSPECIFIED | 48 | log-only actions |
| NOT_YET_BUILT | 519 | everything else that is uncovered |

⚠️ **The census's limits print beside its numbers, and they are part of the reading:**
* "Covered" means a committed corpus or golden names the item and an active port consumes it. It does **not** mean a
  live window was driven.
* Tree coverage is the shared interpreter's **plan**, not the rendered widgets.
* Widgets are counted at their panel's or dialog's granularity.
* A golden counts only when a port runs it. One that only a script compares with the bundle does not count, and
  neither does one a port emits from a typed literal. The state-defaults golden is the second kind, so the census
  counts no state variable as covered.

## 5. The mechanism today, and what level 2 still needs

What exists:
* **FUNCTION:** corpora at named seams in each port's core, compared across Rust, Swift and the Python reference
  (`CROSS_LANGUAGE_TESTING.md`). The seams are `CanvasTool` gestures, `dispatch_action`, key resolution, `op_apply` and
  widget events. These run **below the app**: no corpus drives a live window.
* **Into the live Mac app:**
  * `--mcp-socket` reads the document (`jas://document`) and previews ops. It has no input verb.
  * `--test-fifo` selects tools and dispatches actions, one-way, with no reply.
  * `jas_gui_harness.py` injects OS events (Quartz `CGEventPost`).
  * `screencapture -l <window>` captures a window. It needs an unlocked, awake console.
* **LOOK-structure:** the shared panel layout and widget-tree passes (`panel_layout`, `widget_tree`), byte-gated across
  the reference, Rust and Swift for all 16 panels and all 33 dialogs. The Mac app attaches an
  accessibility identifier to every rendered widget (`YamlPanelBodyView`), but nothing reads them yet.
* **LOOK-pixels:** one baseline exists, `selection.drag` on Windows (`prototypes/sb_winui/e2e_baselines/`): an EXACT
  hash of the back buffer, pinned to the box that froze it, run by hand there and never in CI. The canvas is
  otherwise compared as a display list (`TESTING_STRATEGY.md` §2), not as pixels.
* **Every entry in every app:** each menu command, shortcut, panel and dialog of the shared file does something in the
  web app (live, in a browser), on the Mac and on Windows, or has a row in `test_fixtures/three_apps/known_gaps.json`
  (`docs/THREE_APPS.md`).
* **CI:** levels 1 and the below-the-app half of 2, on macOS, Linux and Windows. Only that check
  and the web's level 2 (advisory) launch an app in CI, and no CI job compares a screenshot.

What level 2 needs, in the order the census prices it:
1. An input script driven through the **live** app, with the document read back. On Windows it runs:
   `prove_e2e.ps1 -Script` replays `selection.drag` and reads it back byte for byte. On the Mac,
   `jas_gui_harness.py script` (below) drives every shipped script through the live app: on 2026-10-17 all 41 read
   back byte for byte equal to their level-1 expected files.
2. A reader of the **rendered** widget tree: accessibility identifiers on macOS, UI Automation on Windows. (Dialogs
   are in the widget-tree pass.)
3. **Pixel baselines** for panels, dialogs and icons. The tool that refuses a baseline change with no spec change
   exists (§2); beyond `selection.drag`'s, the baselines do not.
4. Corpus cases for the uncovered actions, tools and state (the NOT_YET_BUILT bin), and a restatement of the
   UNDERSPECIFIED bin.

## 6. The input script: the one artifact both platforms share

**Ruled 2026-10-10 by the port owner, on the Windows shell author's proposal.** Parity is differential, so "the same
input" must be one artifact, not two people's readings of a spec item.

A script is a JSON file in `test_fixtures/input_scripts/`, one per spec item. **It extends the gesture corpus's case shape**
(`test_fixtures/gestures/*.json`), so the same script replays at level 1 in each port's core and at level 2 through
each live app:

```json
{
  "item": "selection.drag",
  "spec": "workspace/tools/selection.yaml",
  "setup_svg": "complex_document.svg",
  "tool": "selection",
  "app_state": {},
  "steps": [
    {"kind": "press",   "x": 36, "y": 36},
    {"kind": "move",    "x": 72, "y": 60, "dragging": true},
    {"kind": "release", "x": 72, "y": 60},
    {"key": "Z", "ctrl": true},
    {"panel": "align_panel_content", "widget": "align_left_button", "event": "click"},
    {"panel": "magic_wand_panel_content", "widget": "fill_tolerance", "event": "commit", "value": "40"},
    {"read": "document"}
  ]
}
```

* **Pointer steps** are the gesture corpus's events, unchanged: `kind`, document coordinates `x`/`y`, `dragging`, and
  the named modifiers `shift`/`alt`/`ctrl`/`meta`, each `false` when absent. A driver converts document units to device
  pixels **itself**, and delivers whatever its injector quantises to. **The read-back is compared, never the input.**
  ⚠️ So a script's coordinates are **even document units**, which convert to whole device pixels at 1×, 1.5× and 2×.
  An odd or fractional unit lands a fraction off at 1.5×: a drag asked as (37, 23) was delivered as (36.67, 22.67),
  and an exact comparison then fails for a reason that is not the app's.
* **A double-click is its own pointer step**, `{"kind": "double_click", "x": …, "y": …}`, written AFTER the second
  press/release pair, the order in which a browser sends `dblclick`: `press, release, press, release, double_click`.
  It goes to the active tool's double-click handler (`on_dblclick`), and nothing else: the two clicks are the steps
  before it. **Delivered by Swift's level-1 script runner (2026-11-09).** **Delivered by Rust's three
  level-1 runners (2026-11-09):** `ffi_script_replay`'s `replay` and `replay_forms` through `jas_pointer_event`'s
  `KIND_DOUBLE_CLICK` (3), and the gesture runner. **Delivered by the Windows level-2 driver (2026-11-10)** in one form
  only: the four steps and the `double_click` at one point, optionally followed by one click there.
  `send_hand.ps1 -Double` sends two real clicks inside the system double-click time. The shell's canvas `DoubleTapped`
  (raised on the second press) marks the double, and the release that closes that gesture sends `KIND_DOUBLE_CLICK`
  after itself. Any other placement is refused by name. No gating script uses it until every runner that gates
  delivers it.
* **Key steps** use the key corpus's chord form (`test_fixtures/keys/`): `key` is the canonical token.
  A key takes the engine's key order, `route_key` (Rust) and `routeKey` (Swift): an unclaimed Delete or Backspace
  deletes the selection; Escape, Enter and a claimed Delete go to the active tool; a command chord acts only for undo
  and redo; an unmodified tool letter selects that tool. `jas_key_event` and both level-1 runners call it, so a
  script replays a key the way the app takes it. `meta` is refused: the engine's key route takes none.
* **Panel steps** name a panel content id and a widget id, which are the ids the widget-tree pass emits, the Mac app
  exposes as accessibility identifiers, and WinUI exposes as `AutomationId`. `event` is `click` or `commit`, with
  `value` the text a person entered (the widget-event corpus's form).
* **Menu steps** name a menubar item by its id: `{"menu": "menu_group"}`, the id `workspace/menubar.yaml` gives the
  item and `jas_menu_state` reports. Like a key step, a menu step comes after the pointer steps. The first menu script
  is `object.group`.
* **`read` steps** say what is compared at that point:
  * `document` is the canonical test JSON (`document_to_test_json`), the cross-language form, never a port's own
    serialisation;
  * `tree` is the rendered widget tree;
  * `pixels` is a window-only capture.

  A script without a `read` step asserts nothing and is refused.

**Ruled 2026-10-31 by the port owner, and not yet delivered by any runner or driver.** These forms come from three
findings. The first is spec's: a panel step cannot name a row, carry a modifier or read panel state, so no claim about the
Layers tree can be a level-2 gate. The second is the 10-30 Windows feel sitting: a press-and-hold and a double-click cannot be
written. The third is the conversion pilot over `transcripts/SWATCHES_TESTS.md`: 4 of its 78 items change the document, and
even those 4 click a repeated tile no step can name. **Until a runner or driver delivers a form, it refuses that form by name.** A script that uses one is
marked PROPOSED and never gates.
* **`"row": [i, j, …]` on a panel step** names the tree row the widget is on, by the element's document path, in the
  index-array form `op_apply` takes. A widget that repeats once per row (every `lp_*` widget in the Layers tree) is
  refused without it.
* **`"at": [i, j, …]` on a panel step** names a widget inside the generic `foreach` repeat, by each enclosing repeat's
  iteration index, outermost first. A swatch tile is `"at": [library, swatch]`. A widget a repeat stamps out needs an `id`
  on its template to be named at all; the Swatches panel's `color_swatch` tile has none today, so its scripts wait on
  that spec edit.
  * **One address per widget:** a repeat whose rows are document elements (the Layers tree) is `row`'s, and `at` on
    it is refused by name. The Artboards list (`ap_list`, a repeat over artboards) is `at`'s: `"at": [1]` is the
    second artboard's row.
  * **Delivered by both level-1 forms runners (row 281, 2026-11-26)** on a click or double click: an index past the
    rows, a count of indices other than the enclosing repeats, `row` and `at` together, and `at` on a
    `secondary_press`, a drag, or a text or pick widget's step are each refused by name. No level-2 driver delivers it
    yet.
* **`shift`, `alt`, `ctrl`, `meta` on a panel step**: booleans, `false` when absent, as on pointer and key steps (an
  eye's Alt-click, a row's Shift- or Ctrl-click). `meta` is refused, as for keys; the Mac's Cmd-click is written `ctrl`.
* **`"event": "double_click"` on a panel step** (a swatch double-click opens Swatch Options or the Color Picker).
* **`"hold_ms": <n>` on a press step**: the press is held that long before the next step (a toolbar slot's alternates
  open on a press-and-hold).
* **A toolbar step** names a tool slot as a panel step names a widget, with the pane's id as the panel:
  `{"panel": "toolbar_pane", "widget": "btn_arrow_slot", "event": "press", "hold_ms": 400}`. The slot's widgets are
  declared in `workspace/layout.yaml`, not under `workspace/panels/`, so a toolbar script's `spec` is that file. A
  `press` runs the slot's `mouse_down`, waits `hold_ms`, then runs its `mouse_up`, and then its `click` only if no
  timer that press started has fired (WIDGET_EVENTS.md §A press-and-hold consumes its click). A `press` with no
  `hold_ms` is a press released at once, which is a click. A level-1 runner advances its timer clock by `hold_ms`
  instead of sleeping, so a 250 ms timer fires under `hold_ms` 400 and not under `hold_ms` 100. The Mac driver posts a
  real mouse-down at the slot's AX frame, sleeps `hold_ms`, then posts the mouse-up: an AXPress has no duration.
* **`{"read": "state", "keys": ["active_tool"]}`** compares the named keys of `workspace/state.yaml` with the script's
  `expected_state_json`, an object naming exactly the read's keys: canonical JSON, keys sorted. A key `state.yaml` does
  not declare is refused by name. The Mac reads them through a test FIFO command, `state <path> <key>…`, which writes
  the keys as the app holds them; the toolbar's checked highlight is a rendering of the key, not the key. On the Mac
  `active_tool` is the live tool ContentView publishes, never the store's mirror of it, and the read is refused when
  none has been published. The FIFO command alone also takes `panel.<id>.<key>`, a panel scope's value (a scope never
  initialised, a key it does not hold and a malformed name are each refused by name); a script's `read: state` still
  names only `state.yaml` keys.
* **`{"read": "dialog"}`** reads the id of the open dialog, or `null` when none is open (a slot's alternates flyout is
  the dialog its timer opens, `arrow_alternates`), against the script's `expected_dialog` (an id or `null`). A script
  that reads the dialog more than once carries `expected_dialog` as a list, one entry per dialog read in step order
  (`["artboard_options", null]` for a read after the route opens it and a read after OK). A scalar with more than one
  read, or a list of the wrong length, is refused by name; one value is never compared against every read. The Mac
  reads it through the same FIFO: `dialog <path>` writes `{"dialog": <id or null>}`.
* **The press-and-hold pair these three forms exist for** (row 50): from tool `selection`, a hold on
  `btn_arrow_slot` must read `{"active_tool": "selection"}` and dialog `arrow_alternates`, and the same press with no
  `hold_ms` must read `{"active_tool": "partial_selection"}` and dialog `null`. Each script is the other's control.
  A hold that also clicked reads `partial_selection` with the flyout open, and a hold that never fired its timer reads
  the click's pair. Both are wrong answers the reads tell apart, so neither defect can pass as the other.
* **Where these three stand:** built in the Mac driver (`scripts/mac_l2_plan.py`, the FIFO's `state` and `dialog`,
  `jas_gui_harness.py`) and not yet measured on a live app, except `{"read": "dialog"}`, which the two proposed
  Artboard Options scripts read live on 2026-11-26 (row 275). The web channel reads `{"read": "dialog"}` since row 291
  (its test hook's `dialog()`, the FIFO verb's reply form) and refuses the other two by name until its test hook has
  them, and no level-1 runner reads them yet, so no shipped script uses them. (`{"read": "dialog"}` is read
  since 2026-11-25 by Rust's engine replay and Swift's forms runner, and since 2026-11-26 by the Windows driver
  (`prove_e2e.ps1`, the PROBE row's `dialog=` field), for the dialog step below; the other two are still read by none.)
* **A dialog step (row 275, written 2026-11-25):**
  `{"dialog": "<dialog id>", "widget": "<widget id>", "event": "click" | "commit", "value": …}`. It addresses a widget
  of the OPEN dialog by the `id` its `workspace/dialogs/*.yaml` gives it, as a panel step addresses a panel widget.
  * **The dialog is opened by the person's route**: an earlier panel or menu step whose act opens it (the Artboards
    panel's `ap_options` click opens `artboard_options`). No step opens a dialog by its id. A hook would skip the route
    that opens it and the shell's own dialog view, which is where rows 268, 270 and 277 found their defects. Opening a
    dialog directly by id is the level-1 dialog-action corpus's door (`test_fixtures/dialog_actions/`). That corpus
    pins a dialog's laws; an input script drives the route to them.
  * **`dialog` names the dialog the script expects to be open**, and the step is refused by name when no dialog is
    open or when another one is. It is never addressed into whatever happens to be open, so a route that opens the
    wrong dialog reds the script instead of driving a widget that shares an id.
  * **`event` and `value` are a panel step's:** `click` on a button or a boolean widget, and `commit` with the text a
    person entered. A `select`'s commit names the item by its `value`, never its label, and runs the widget's declared
    `change` behaviour with that value, as a person's pick does.
  * **OK and Cancel are dialog widgets like any other**, so a button is named only by an `id`. A button with none
    (57 of the 73 dialog buttons on 2026-11-25) cannot be named, and its script waits on that spec edit, as an `at`
    script waits on the swatch tile's. `artboard_options` gives its two `ao_ok` and `ao_cancel`.
  * **The outcome is read by the reads that exist:** `{"read": "dialog"}` (`null` once OK or Cancel has closed it) and
    `{"read": "document"}`.
  * **Delivered by both level-1 forms runners (2026-11-25):** Rust's engine replay (`replay_forms`, through
    `jas_dialog_event`) and Swift's (`replayForms`, through `dialogEventRoute`, the dialog-action corpus's own route,
    so the two Swift runners cannot drift).
  * **Delivered by the Windows driver (2026-11-26, row 275 C2):** `prove_e2e.ps1` sends it through the hand after
    checking the open dialog's id, and reads `{"read": "dialog"}` and `expected_dialog` (both forms), measured live on
    the Windows box against the `fill_white` golden.
  * **Delivered by the web driver (row 291):** the test hook's `dialog()` confirms the open dialog first, and the
    widget is found inside that dialog's box (`id="<dialog id>_dialog"`) and clicked or committed. The web delivers
    the two proposed scripts' `seed` (the hook's `seed`, through the app's `set_panel_state` route) and `panel_menu`
    (the group's hamburger `id="<content id>_menu"`, then the flyout's `menuitem` by its title) too; its `--proposed`
    receipt line runs them.
  * **The Mac driver delivers it (row 275; measured live 2026-11-26, both proposed Artboard Options scripts PASS end to
    end):** it reads the open dialog by
    the FIFO's `dialog` first and refuses a step naming another dialog, or none open, by name. It then drives the
    widget inside the dialog's body (AX identifier `<dialog id>_dialog`) by the panel step's own widget code: a
    click presses it, and a commit picks a select's option by its label or types the text.
  * **A panel-menu step runs the command the live menu dispatches** (Swift: the menu builder's own command, the bare
    action for an item that is not a radio member). Building it any other way drove a route no person takes, and hid
    row 280: the Mac's Artboards menu dropped its items' declared `params`, so "Artboard Options..." and "Rename" ran
    with no `artboard_id`.
  * **Until a runner or driver delivers it, it refuses the step by name**, and a script that uses it is PROPOSED
    (`test_fixtures/input_scripts_proposed/`, which no gating runner reads) and never gates. It moves into
    `input_scripts/` when every runner and driver that gates delivers it. A proposed script still carries its own
    expectations, as a shipped one does: its `expected_dialog` list and an `expected_json` golden beside it
    (`<item>.expected.json`, the core's document bytes). Rust's replay compares the read structurally and Swift's byte
    for byte, so a driver that has no test of its own compares against the script and never against a runner's code.
* **A row drag** (spec's S2): `{"panel": …, "widget": …, "row": [...], "event": "drag", "to": {"row": [...], "zone":
  "before" | "into" | "after"}, "hover_ms": <n>}`. It is pressed on one row and released in a named zone of another, after
  hovering there that long.
  * **A level-1 runner delivers it as the row's three declared events.**
    1. `drag_start` goes to the pressed row.
    2. `drag_move` goes to the target row, with `event.hover_ms`.
    3. `drag_end` goes to the target row, with `event.zone`, `event.drop_parent`, `event.drop_index` and
       `event.drop_valid`.
  * **The runner computes the `drop_*` fields by this rule (row 137). A shell realises the same rule from the pointer.**
    * **Resolve the drop to ELEMENTS before anything moves:** the target parent, and the target row's element by
      identity (spec's S2-12).
    * **`into`** (a container only; a leaf row has only `before` and `after`): `drop_parent` is the target. The
      dragged elements become its topmost children, which are the last children in document order. So
      `drop_index` is the parent's child count after the dragged elements are removed.
    * **`before`** puts the dragged elements above the target in z order, and **`after`** puts them below it. The
      tree draws topmost first. `drop_parent` is the target's parent.
    * `drop_index` is the target element's index among its siblings, **read AFTER the dragged elements are
      removed** (S2-14), counted among the parent's children in DOCUMENT order with 0 = the bottom child (drawn
      last): plus 1 for `before`, unchanged for `after`. An index taken before the removal is off by
      one for every same-parent move from below the target (`drag_leaf_after`, `drag_shifts_collapsed_sibling`).
    * **`drop_valid`** is `move_elements`' own validity check (the S2 spec's one authority for validity), never a
      second copy of its rules. It is false when ANY dragged element fails one of the S2 spec's five rules:
      1. the parent is the element itself or one of its descendants;
      2. the parent is locked, by its own flag or an ancestor's;
      3. a layer goes anywhere but the root or a layer, or a non-layer goes to the root;
      4. a search or type filter is active;
      5. in isolation, the parent is outside the isolated container.
  * **F1c (row 145): the hover expands a collapsed target, computed by the runner.** When the zone is `into`, `hover_ms`
    is 500 or more, and the target row's path is in `collapsed_paths`, the runner removes that one path before
    `drag_end`, as layers.yaml states: "Hovering over a collapsed container for 500ms auto-expands it". Any other
    zone, or a shorter hover, changes nothing. The rule is spec's SPEC-coll. A shell's own hover timer is never
    called; only a level-2 driver sees one.
  * **Where no node declares an action for `drag_move` or `drag_end`, the step changes nothing and reads
    `unchanged`.** That is the case at the control and on main today. The drop's document read then cannot be told
    from a refusal. This rule tests the receiving `move_elements` and never a shell's own conversion from the
    pointer, which only a level-2 driver sees.
* **A key step after a panel step** (spec's S1: the tree's arrows and Ctrl+A) is delivered to the widget that holds key
  focus after that panel step, not to the canvas. Today a key after a panel step is refused by name, as above.
* **A dropdown item by value**: a `commit` on a `dropdown` names the item by its `value`, never its label, and carries the
  same modifiers as any panel step.
* **Typing into a per-row field**: a `commit` with `row` (an inline rename) types the value into that row's field, then
  presses Enter.
* **`{"read": "tree"}` (form (e), level 2 only)** reads `drawn_rows: {"first": [path], "last": [path]}`, the first and
  last tree rows drawn WHOLLY inside the tree's visible area. A script that reads it pins its window size,
  `"window": {"w": <px>, "h": <px>}`, because the visible rows depend on it. The Mac driver reads the AX frames, and Windows
  reads each row's UIA BoundingRectangle against the tree's rect. A level-1 runner reads it NOT APPLICABLE, never a value.
* **`"event": "input"` with `"value"`** sets a field's text and fires its declared `input` behaviour once, with the final
  value (`lp_search_input`). It fires nothing when the field declares no `input` (`lp_name_edit`, which can still be typed
  into and then left by Escape or blur). **`"event": "blur"`** (optionally with `row`) fires the declared `blur`
  behaviour (the rename field). Its `event.value` is the field's text: what an `input` step typed into that same field,
  else what the field's `bind.value` shows. A step names the event the widget DECLARES, and `commit` is never a stand-in for `input`.
* **`{"read": "panel", "panel": "<content id>"}`** compares that panel's declared `state:` keys with the script's
  `expected_panel_json`: canonical JSON, keys sorted, paths in index-array form. Each level-1 runner must be able to emit it;
  the panel selection, for one, is in no document.

**Delivered by the Rust engine replay's forms runner (`ffi_script_replay::replay_forms`, 2026-11-05).** It delivers `row`,
the modifiers on a panel step, `double_click` (one `click`, then the double), a key after a panel step,
`{"read": "panel"}`, and reads at any step. It also seeds `"app_state": {"panels": {"<content id>": {...}}}`: declared keys
only, and inside a list an index array is a path. It returns every read-back in step order. A step that changes nothing is
recorded `unchanged` and the replay goes on. A refusal ends the replay and keeps the reads before it.
* **A `row` step's event BUBBLES, as a pointer's does in every shell.** It goes to the nearest node on the widget's path,
  starting with the widget, whose `behavior:` declares that event. A Layers row's `click` is declared on the row's
  container, so a click on `lp_name` selects the row. `lp_eye` declares its own `click`, so an eye click never reaches the
  row. The runner records where a step bubbled to. A step addressed by id alone does not bubble.
* **Both runners deliver the panel-menu forms (row 139).**
  * `{"read": "panel_menu", "panel": P}` reads the menu's items in declared order, separators omitted, as
    `{action, params, enabled, checked}`. `enabled` and `checked` come from the menu's own predicates, and `checked` is
    null for an item with no `checked_when`.
  * `{"panel_menu": P, "action": A, "params": {...}}` picks the one item whose action is `A` and whose declared params
    equal every param the step names. Labels are never used. Zero or two matches, or a disabled item, are refused by
    name. The item runs as a shell's pick does.
  * **The Mac driver delivers the `panel_menu` step (row 275; measured live 2026-11-26 by the same two scripts).** It
    picks the item by the same rule from the panel's `menu:`, then drives the person's route: the panel's tab (or Window
    item), a real click on the group's hamburger (AX identifier `<panel content id>_menu`; since #1135 the menu drops
    below the button however it is pressed, so an AXPress opens it too), and the one item outside the menubar whose
    title is the item's label (found by a hit test into the popped menu's own window, #1134). An item whose label
    is computed (`{{…}}`) is refused by name, and so is the step on the locked route, which gives no real click. The
    `read: panel_menu` form is still refused there.
* **Both runners deliver the row context menu (row 139).**
  * A row `secondary_press` opens the `context_menu:` declared on the nearest node along the widget's path, with the
    row as its `node`. It dispatches nothing of its own.
  * The VERY NEXT step may be `{"context_menu": "<action>", "params": {...}}`. It picks the one item whose action,
    resolved when the menu opened, is the step's, and whose declared params equal every param the step names.
  * The item runs through the engine's door: `jas_panel_behavior` event `context_menu` with the item index in Rust,
    `PanelWidgetEvents.contextMenuItem` in Swift. The door runs it in the row's scope. It refuses a separator, an index
    past the list, or an item whose `enabled_when` fails. It resolves a template action as a menu label is resolved,
    and evaluates the params as a behaviour's.
  * Any other step closes the menu.
  * ⚠️ Both shells still hand-build the Layers row context menu, so this form drives the yaml's route, not theirs.
* **Still refused by name there:** `at`, `hold_ms`, and `meta` on a panel step. **The dialog step and `{"read": "dialog"}` are delivered there (row 275, 2026-11-25)**, through `jas_dialog_event` by widget id. `{"read": "tree"}` reads NOT APPLICABLE (level 2 only, below).
* **Swift's forms runner** (`replayForms` in `CrossLanguageTests.swift`) delivers the same forms. Both runners also
  deliver the text and dropdown forms (rows 135 and 136):
  * `input`, by id or by `row`, sets the field's text and fires the field's own `input` once. The event does not bubble,
    so a field that declares no `input` fires nothing and the step is recorded `unchanged`.
  * After an `input`, the field holds key focus. The next key goes to the field as its `keydown`, carrying the field's
    text, and a key the field declares nothing for is refused (`UnboundFieldKey`).
  * **F6 (row 145): a row step that leaves a field SHOWN on its row also gives that field key focus**, as every shell
    focuses the field an inline rename shows (the double-click that opens a rename shows `lp_name_edit`). A field is
    shown when it is a repeated `text_input` that declares `bind.visible` and that expression holds in the row's scope.
    Its text is what its `bind.value` shows. The next key then goes to the field as above, so Escape cancels the
    rename through the field, Enter confirms it, and an arrow is refused. A field with no `visible` bind is always
    shown, so it takes focus only from an `input` step. Two shown fields on one row are refused by name.
  * A per-row `commit` types the value and then sends `keydown` Enter.
  * `blur` carries the typed text, or the field's `bind.value` when nothing was typed.
  * A dropdown `commit` picks the item by `value`, and Alt picks it as `alt_toggle`.
  * A row drag is refused by its own name: `a row drag is not delivered by this runner`.
* `JAS_FORMS_DIR=<dir>` (with `JAS_FORMS_SHA=<sha>`) replays a directory of PROPOSED scripts. It writes their read-backs
  to one JSON file for a settling day to read, and it is not a gate. Swift's runner follows (Rust first).

**Who replays it:**
1. **Level 1:** each port's core. This is the EXPECTED read-back.
   * **Rust** has two runners. The gesture runner (`script_corpus`, web build) replays the pointer and key scripts
     it lists. The engine replay (`ffi_script_replay`, FFI build) replays every step through the calls a native shell
     makes: `jas_set_tool`, `jas_pointer_event`, `jas_dispatch_action` for a key or a menu item, and
     `jas_panel_behavior` for a panel step. It sets aside the open's one artboard exactly as the Windows oracle does, and it derives its scripts
     from the directory. A panel script's Rust read-back comes from the engine replay, because the panel behaviour
     is engine-only and no build has both.
   * **Swift** replays pointer and key steps through the gesture runner, then panel and menu steps on the model the
     gesture leaves: a panel step through the app's widget route (`PanelWidgetEvents`: `click`, `press`, `commit`),
     a menu step through the live menu's table (`MenuActions.run`, Rust's `menu_native::run`). A pointer or key step
     after a panel or menu step is refused by name, and so is a menu item whose action is not in that table.
2. **Level 2 on the Mac:** `jas_gui_harness.py script <file>...`, with the app launched with `--test-fifo <path>`.
   * Every decision is made by `scripts/mac_l2_plan.py`, which needs no window and self-tests in CI: the act list,
     the refusals, the document-to-screen mapping and the open's artboard. Its self-test plans every shipped script
     against the real `workspace/menubar.yaml`.
   * **A key the Mac driver does not deliver is refused by name, never dropped** (`DELIVERED_KEYS` in
     `mac_l2_plan.py`). A pointer step delivers `kind x y dragging` and the modifiers; a key step `key` and the
     modifiers; a panel step `panel widget event value`; a menu step `menu`; a read `read`. So `hold_ms`, `row`, `at`,
     a panel step's modifiers and a tree read's `window` are refused here until this driver builds them. Dropped, a
     hold would run as a click and an Alt-click as a click, and either would read as measured.
   * `script --receipt FILE <file>...` also writes the run's receipt, one line in the fleet board's grammar:
     `UI-NIGHTLY v1 suite=mac.live verdict=GREEN|RED(fail=N refused=M)|NOT RUN(<why>) items=<pass>/<run> panels=-
     head=<sha8> scope=full|partial date=<iso>`. `scope=full` means every script in `test_fixtures/input_scripts`
     ran. A run refused before any script (a locked screen, a person at the console) still writes a receipt, as
     NOT RUN over the whole corpus. A script outside that corpus writes no receipt. `head` is the tree's HEAD
     unless `JAS_HEAD` names the sha the app was built from. `receipt_line` in `mac_l2_plan.py` makes the line.
   * The app side is three test-only FIFO commands. `open <path>` opens the setup file as File > Open does, without
     the dialog. `view 1 0 0` sets zoom 1 and no pan, so a document unit is one canvas point, as in the Windows shell.
     `read <path>` writes the document's test JSON byte for byte. (`jas://document` re-encodes that JSON, which
     keeps the values but not the bytes.) Under `--test-fifo` the canvas is the accessibility element `jas_canvas`.
     Its value is the view it has (`view z x y`), so the driver reads the mapping back instead of assuming it.
   * Pointer and key steps are real Quartz events at the canvas's screen frame plus the document point. A script's
     `ctrl` is posted as Cmd, the Mac's command modifier.
   * **With the console locked**, the FIFO's `gesture <json>` takes a script's pointer steps as written (`kind x y
     dragging shift alt`, document units) and calls the active canvas view's own `mouseDown`, `mouseDragged`,
     `mouseUp` and `mouseMoved` (`FifoGesture`). A locked console never makes the app active, and AppKit spends a
     click on an inactive window's view on keying the window, so a posted click (`events`) never reaches the canvas.
     This route does not witness that first-mouse and key-window routing. `ctrl`, `meta` and a double-click are
     refused by name. Undo there is `action undo`, because a key needs a key window.
     `jas_gui_harness.py script --locked <file>...` drives a script this way, with `JAS_APP` and `JAS_FIFO` set: each
     run of pointer steps becomes one `gesture` (`mac_l2_plan.locked_acts`), and the driver waits for the app's own
     `gesture delivered` log line, so an app without the verb is refused by name, not read as a FAIL. A key, menu or
     toolbar step is refused by name. A panel step needs accessibility, so it is refused unless the driver's
     process is trusted for it. A locked run writes no receipt. Measured 2026-11-23 with the console locked: the
     13 shipped scripts with no panel, key or menu step all pass.
   * A panel step finds AXIdentifier = widget id inside AXIdentifier = panel content id (the dock wraps each
     panel body in one containing element with that id). If the panel is not shown, the driver first presses its
     dock tab, AXIdentifier `<panel content id>_tab`, as a person clicks it, or, for a panel in no dock group, its
     Window menu item. A click is AXPress. A commit focuses the field and types the text, then Return. (Setting
     AXValue on a SwiftUI text field does not reach its binding.) A select's commit opens its popup and chooses the
     item titled with the option's label, which the planner reads from the panel spec.
   * A menu step presses the menubar item at its title path, derived from the spec's labels. The Mac draws a
     checkable item's state into its title (`✓ Stroke`), so titles are compared without it.
   * A non-empty `app_state` is seeded right after the open, by the app's test-FIFO `seed <json>` verb (row 275 (b)),
     which runs the level-1 Swift runner's own parse and apply (`ScriptPanelSeeds`). The driver waits for the app's
     receipt line and refuses the script on a refusal or on no receipt. Measured live 2026-11-26 by the two proposed
     Artboard Options scripts (row 275).
   * Refused by name: an `app_state` that is not the ruled form, or that names a key the panel's `state:` does not
     declare (row 279: never dropped), `meta`, a pointer or key step after a panel or menu step, a read other than
     `document`, `state` or `dialog`, a menu id or panel with no unique path, a widget that is not found, found twice
     or disabled, and an odd or fractional unit.
   * The driver also refuses to run while the console has seen input in the last 120 s, and refuses a pointer or key
     act unless Jas is frontmost. Real events land wherever the pointer is.
   * Modifiers are released before and after every script. A flag-carrying event leaks its modifier into later
     input, and a stuck Shift or Alt turned later drags into constrained or copying drags.
   * With `JAS_APP` set, each script gets a fresh app, as each level-1 runner starts from a fresh store. A
     `--test-fifo` launch neither restores nor saves the app's session (its open tabs), so a run never overwrites a
     developer's tabs or hands one script's edited document to the next.
3. **Level 2 on Windows:** `send_hand.ps1` replays the script's first gesture (shift or alt held from the press or the
   first move), then the key steps right after it, which it delivers as real key events (`keybd_event`), so the
   shell's own key route runs. Every later step goes in script order after those: panel, menu and dialog steps, and
   since row 518 any later gesture and any key after one, so a script's gestures and keys may alternate
   (`rotate.turn_move_turn`, `selection.drag_two_shapes_then_undo`). A later gesture is sent through the points the
   script states, holds no modifier, and its press waits out the system's double-click time, so two clicks stay two
   clicks; the prover holds each one to its own pointer row (moves, place, travel, and no double taken from it).
   Panel steps go by UI Automation. The hand first opens the script's panel as a person does, choosing
   it in the pane's selector (`PanePicker`, whose items carry the panel content ids) unless it is already shown. The
   widget is found by `AutomationId` = widget id, inside the panel's `AutomationId` = panel content id, and a click
   goes through its Invoke, Toggle or SelectionItem pattern, a commit through its Value pattern and then Enter, and a
   select's commit by choosing the item whose `AutomationId` is the option's value. Menu steps ride with the panel
   steps, in script order: the hand opens each top menu of the menubar in turn until one shows the item whose
   `AutomationId` is the step's node id, and Invokes it. A key step inside a gesture, `meta`, a key right after a
   panel, menu or dialog step (that step may leave the keyboard focus off the canvas), a later gesture with a
   modifier, a double-click, no release, or a move to where the pointer already is, a panel step whose widget is not
   found, is found twice, is disabled, or has no pattern for its event, and a menu item no menu holds, found twice,
   or disabled are refused by name. The first panel script
   is `align.left`, the first menu script `object.group`.

A level-2 run passes when its `read`-back equals the level-1 read-back for that step. Windows parity is the same
comparison, with the Mac's live read-back as the other side.

**What is not ruled here:** the pixel tolerance. It comes with the first pixel baselines. (The tool that refuses a
baseline change with no spec change is built; §2.)
