# Paintbrush tool

> **History.** What jas does is now written in [specification/TOOLS_DRAWING.md](../specification/TOOLS_DRAWING.md). Where the two disagree, that page is right.

The Paintbrush tool draws a freehand Bezier path with the active
brush applied. Mouse movement is sampled into a point buffer during
the drag; on release the samples are fit to a cubic Bezier spline,
and the resulting path is committed with `jas:stroke-brush` set to
`state.stroke_brush`.

When `state.stroke_brush == null`, the tool degrades to a plain
freehand path tool driven by the native stroke values — equivalent to
the Pencil tool with no brush applied.

**Shortcut:** B.

**Cursor:** crosshair.

## Gestures

All point-buffer operations below target the `"paintbrush"` buffer in
the YAML runtime (`buffer.push` / `buffer.clear`).

Option/Alt is evaluated twice, at different events (time-disjoint):
at `mousedown` it may trigger `edit` mode (see § Edit gesture); at
`mouseup` in `drawing` mode it closes the new path. In `edit` mode,
Alt at release is ignored.

- **Press** — snapshots the document, clears the paintbrush point
  buffer, pushes the press point. If Option/Alt is held, there is a
  non-empty selection, `paintbrush_edit_selected_paths` is on, and
  the press is within `paintbrush_edit_within` pixels of the screen of
  a selected Path, enters `edit` mode with that Path as the target. Otherwise
  enters `drawing` mode.
- **Drag** — pushes each intermediate position into the buffer.
- **Release** —
  - In `drawing` mode: pushes the final position. If Option/Alt is
    held at release, the committed path is closed (last command is
    `Z`). Runs `fit_curve(points, fit_error)` where `fit_error`
    derives from `paintbrush_fidelity` (see § Tool options). Appends
    the resulting Path to the document per § Fill and stroke, and
    selects it. With `paintbrush_keep_selected` off the selection stays
    what it was before the stroke.
  - In `edit` mode: runs the splice per § Edit gesture. Alt at
    release is ignored.
- **Escape** — cancels the drag, clearing the buffer without
  committing. Applies in both modes.

## Tool options

Double-click the Paintbrush icon in the toolbar opens the Paintbrush
Tool Options dialog. The dialog is declared in
`workspace/dialogs/paintbrush_tool_options.yaml`
(id: `paintbrush_tool_options`) and wired via a new
`tool_options_dialog` field on the tool yaml. The toolbar dispatches
the `open_dialog` action with that id on icon double-click.
`BLOB_BRUSH_TOOL.md` co-introduces the same `tool_options_dialog`
pattern.

### Options

| Option                           | Widget                             | Default |
|----------------------------------|------------------------------------|---------|
| `paintbrush_fidelity`            | 5-stop slider, Accurate ↔ Smooth   | 3       |
| `paintbrush_fill_new_strokes`    | checkbox                           | false   |
| `paintbrush_keep_selected`       | checkbox                           | true    |
| `paintbrush_edit_selected_paths` | checkbox                           | true    |
| `paintbrush_edit_within`         | slider + numeric (pixels), 1–50    | 12      |

Dialog buttons: **Reset** (restores defaults above; affects dialog
state only, does not commit until OK), **Cancel** (discards edits),
**OK** (writes all five values to `state.paintbrush_*`).

### Fidelity → fit_error mapping

The Fidelity slider has 5 discrete tick stops. Position maps to
`fit_curve` tolerance (pt):

| Tick | Label     | `fit_error` |
|------|-----------|-------------|
| 1    | Accurate  | 0.5         |
| 2    | —         | 2.5         |
| 3    | (default) | 5.0         |
| 4    | —         | 7.5         |
| 5    | Smooth    | 10.0        |

### Option persistence

Option values live in `state.paintbrush_*` (per-document), aligned
with the existing YAML tool-runtime convention. A future migration
to a dedicated preference namespace is out of scope.

## Fill and stroke

Behavior at commit time for a **new** Path (the § Edit gesture has
its own preservation rules):

- **`fill`** — when `paintbrush_fill_new_strokes` is off, `fill =
  none`. When on, `fill = state.fill_color`.
- **`stroke`** — `stroke = state.stroke_color`.
- **`stroke-width`** —
  - When `state.stroke_brush == null`: `state.stroke_width`.
  - When the brush has a `size` parameter (Calligraphic, Scatter,
    Bristle): effective `size` (post-override nominal base value;
    variation is not pre-evaluated).
  - When the brush has no `size` parameter (Art, Pattern):
    `state.stroke_width`.
- **`jas:stroke-brush`** — written when `state.stroke_brush` is
  non-null; absent otherwise.

The brush renderer ignores `stroke-width` when `jas:stroke-brush` is
set; the committed value exists as a fallback for brush removal,
cross-tool export, and non-jas-aware SVG consumers.

## Edit gesture

When the Alt-drag edit is triggered (see § Gestures), the drag is
committed as a splice into the target Path rather than a new
element.

### Target selection at `on_mousedown`

1. For each selected Path element, flatten its commands and find
   the closest point on the polyline to the press location.
2. Pick the Path with the smallest such distance. If that distance
   is ≤ `paintbrush_edit_within`, enter `edit` mode with this Path
   as `target`; record the flat-point index as `entry_idx`.
   Otherwise fall through to `drawing` mode.

### Splice at `on_mouseup`

A target may be of several pieces (SMOOTH_TOOL.md § Algorithm says
what a piece is). The edit is of the piece the press was on, and every
other piece stays as it is: two lines side by side in one path are two
lines, wherever the drag ends.

1. On the flattened polyline of that piece, find the flat point
   closest to the final drag position. If distance >
   `paintbrush_edit_within`, abort (no commit), also when another
   piece is nearer. Record as `exit_idx`.
2. Flatten the piece's commands with a parallel `cmd_map` (same
   helper the Smooth tool uses — `flatten_with_cmd_map`).
3. Map `[min(entry_idx, exit_idx), max(entry_idx, exit_idx)]` back
   to a command range `[c0..c1]` via `cmd_map`. The piece's MoveTo is
   never replaced: a range that begins at the piece's first point
   begins with the command after the move.
   **Turn the drag if it runs against the path.** When `exit_idx`
   is smaller than `entry_idx`, the points of the drag buffer are
   put in the reverse order. Only then comes step 4. So the same
   points drawn forwards or backwards give the same path, and the
   path keeps its direction. This holds for every piece, a closed
   one too.
4. Prepend the start-point of the piece's command `c0` to the drag
   buffer (seamless splice; mirrors Smooth § Algorithm step 4).
5. Run `fit_curve(buffer, fit_error)` using the
   `paintbrush_fidelity`-derived `fit_error`.
6. Replace the piece's commands `[c0..c1]` with the fit output.

Pinned by `test_fixtures/gestures/paintbrush_edit_pieces.json`.

### Where the path is drawn

The press and the drag buffer are in document space, so every
comparison and the fit run there too. Each flattened point (in
target selection and in the splice) is mapped through the path's
full frame: every ancestor's transform and its own. The start-point
of step 4 is mapped the same way, so the buffer and the start-point
share one space. The fit's control points are mapped back through
the frame's inverse before step 6, so the splice lands in the path's
own coordinates. `fit_error` is therefore a document-space tolerance.
`paintbrush_edit_within` counts pixels of the screen, so it is divided
by the zoom before it is compared. A path whose frame is singular
is never a target, and a splice into one is abandoned.

### Preservation rules

**The Ship of Theseus law (JYH, ratified 2026-07-26):** an edit
commit rewrites `d` and **preserves everything else**. Stated as
a law, not a field list, so it cannot rot as fields are added to
the Path element. Deliberately NOT enumerated here: an earlier
draft of this paragraph listed 15 of Path's 18 stored properties
and silently omitted `locked` and `fill_rule` — the very field the
ruling exists to protect. A list in prose rots the moment a field
is added, which is the whole reason the law is phrased as
"everything except `d`". What holds it honest is the pinning test,
`JasSwift/Tests/Tools/PathEditTheseusTests.swift`, which compares
every stored property by Mirror reflection rather than by name, so
a new field is covered without editing anything.

| Attribute                        | On edit commit                                 |
|----------------------------------|------------------------------------------------|
| `d`                              | `[c0..c1]` replaced; outside verbatim          |
| everything else                  | preserved (the law above)                      |
| Selection                        | target stays selected (independent of `paintbrush_keep_selected`, which governs new-path commits) |

Tool-state values (`state.stroke_brush`, `state.stroke_color`,
`state.fill_color`, `paintbrush_fill_new_strokes`) are **not
consulted** during an edit. Active brush context applies only to
new paths. To rebrush an existing path, use the Brushes panel.

### Edge cases

- **Closed target path, drag crossing the seam.** Flat indices
  wrap; replace the *shorter* of the two possible arcs. ⚠️ Not built
  in any app: the arc that does not cross the seam is replaced,
  however long it is.
- **Drag returning near the entry point** (`entry_idx ≈
  exit_idx`). Replacement range is a single point; fit-output
  degenerate. Abort and commit nothing.
- **Press and release on one command.** When the flat points
  nearest to the press and to the release belong to the same
  command of the path (one line or one curve), the edit is
  abandoned: nothing is written and there is no undo step. The
  first point of a piece belongs to its move, not to its first
  line or curve: an edit that begins or ends there does go, even
  along a single curve.
- **No selection under press.** Alt has no effect; gesture
  degrades silently to normal draw mode.
- **Alt released mid-drag in `edit` mode.** Mode was locked in at
  press; releasing Alt does not exit edit. Only Escape aborts.
- **Alt held throughout, edit didn't trigger (nothing in range).**
  Drawing mode proceeds; if Alt is still held at release, the new
  path closes. The dashed close-hint overlay (see § Overlay) makes
  the closing intent visible during the drag.

## Overlay

A thin black polyline tracking the raw drag. The final committed
path is the smoothed `fit_curve` output outlined by the active
brush at render time, not this preview.

Render type: `buffer_polyline`. Style: `stroke: black; stroke-width: 1;`.

### Close-at-release hint

While in `drawing` mode with Option/Alt held, the overlay
additionally renders a 1 px dashed black line from the current
cursor position back to the press point, indicating
close-at-release. The hint appears or disappears live as Alt is
pressed or released during the drag.

**Implementation state.** The close gesture is wired end-to-end
(Alt-at-release closes the committed path). The dashed hint overlay
is wired in Rust and Swift as an optional `close_hint` field on the
`buffer_polyline` overlay render type — truthy values draw a dashed
line from the cursor back to the press point. OCaml and Python do
not yet render any YAML-driven tool overlay (their `yaml_tool.draw_overlay`
methods are still stubs from Phase 5a of the OCaml / Python tool-
runtime migrations); users on those apps can still close paths with
Alt-release but see neither the main preview polyline nor the close
hint.

## YAML tool runtime fit

This tool belongs under the YamlTool runtime (per the existing
tool-runtime migration in all four native apps). Handler YAML
lives at `workspace/tools/paintbrush.yaml`. State machine, gesture
set, and overlay shape are declared in YAML; the brush-aware
commit step references the same `add_path_from_buffer` effect used
by Pencil, extended to forward `state.stroke_brush` into the new
path's attributes and to honour `paintbrush_fill_new_strokes`.

## Phase 1 / Phase 2 split

### Phase 1 (this spec)

- Point buffer stores `(x, y)` only — no pressure, tilt, or
  bearing.
- Brush `pressure`, `tilt`, `bearing` variation modes synthesize
  `0.5` (mid-range) at stroke time; these modes are effectively
  inert on canvas commits.
- Plain-path `fill` honours `paintbrush_fill_new_strokes`
  end-to-end.

### Phase 2 (follow-up cross-app project)

- Extend the point buffer to `(x, y, pressure, tilt, bearing)`.
- Extend `fit_curve` to emit a parallel per-anchor sample array.
- Commit stores the samples as `jas:stroke-pressure`,
  `jas:stroke-tilt`, `jas:stroke-bearing` (compact arrays) on the
  Path element.
- Brush renderer consumes the arrays for `pressure` / `tilt` /
  `bearing` variation modes.
- Rollout order: Swift/Rust first (richest stylus APIs), OCaml
  next (GDK axes), Python last (toolkit-dependent — may ship
  inert), Flask via Pointer Events API.

See `BRUSHES.md` § Variation widget for the panel-side note on the
current Phase 1 inertness of these modes on canvas commits.

## Related tools

- **Brushes panel** (`BRUSHES.md`) — sets `state.stroke_brush` and
  defines the per-brush rendering rules this tool consumes.
- **Brush Options dialog** (`BRUSH_OPTIONS_DIALOG.md`) — edits the
  *brush itself* (library parameters, per-instance overrides).
  Distinct from this tool's options dialog, which edits the
  *tool's behavior*.
- **Blob Brush** (`BLOB_BRUSH_TOOL.md`) — paints filled regions
  rather than strokes; uses the active brush's size / shape only.
  Co-introduces the `tool_options_dialog` convention.
- **Pencil** (`PENCIL_TOOL.md`) — analogous freehand gesture
  without brush coupling. Once Pencil inherits the edit gesture
  (cross-referenced from its Known-gaps entry), both tools share
  the same Alt semantics.
- **Smooth** (`SMOOTH_TOOL.md`) — re-fits an existing path with a
  larger error tolerance; useful after a jittery Paintbrush drag.
  Shares the splice (`FlatPiece::refit`) used in §
  Edit gesture.
