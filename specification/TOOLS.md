# Tools

This page says how a tool of `workspace/tools/` is run: which events reach it, what its expressions see, how one gesture becomes one undo step, and what its cursor and overlays look like. Then it gives the rules of the tools that select, transform, show, sample and edit gradients, and of the artboard tool. What a click or a marquee takes is in SELECTION.md, what moving, copying and transforming do to an element in EDITING.md, the effects common to actions and tools in EFFECTS.md. The pen, the pencil, the brushes, the erasers, the anchor tools and the shapes are in TOOLS_DRAWING.md, the two type tools in TYPING.md.

## Taking and leaving a tool

Each open document has its own copy of every tool. A copy has a private store: the tool's own state (`tool.<id>.…`), and a `state` that only this tool sees.

- **Taking a tool** sets every key of its `state` back to its plain value (the key's `default`, or the bare value where the YAML writes no map), then runs `on_enter`.
- **Leaving it** runs `on_leave`, then ends an open gesture (below).
- Taking the tool that is already in use does nothing.
- What a tool has written into its private `state` (the Eyedropper's sample, the reference point) stays when the tool is left and taken again, for as long as the document is open. It is not saved. Another tool or another document does not see it.

`state.active_tool` uses the ids of the tools, with two exceptions: `add_anchor_point` is called `add_anchor` there, and `delete_anchor_point` is `delete_anchor`. The type tools are `type` and `type_on_path`.

## The events

| what happens | handler | `event.type` |
|---|---|---|
| a button of the mouse goes down | `on_mousedown` | `mousedown` |
| the pointer moves, with or without a button | `on_mousemove` | `mousemove` |
| the button goes up | `on_mouseup` | `mouseup` |
| double click | `on_dblclick` | `dblclick` |
| a key goes down, a key goes up | `on_keydown`, `on_keyup` | `keydown`, `keyup` |
| the tool is taken, is left | `on_enter`, `on_leave` | `enter`, `leave` |

A handler that is missing does nothing. `on_wheel` and `on_contextmenu`, which the schema allows, are never called.

What `event` holds:

| field | in | value |
|---|---|---|
| `x`, `y` | press, move, release, double click | the pointer in **pixels of the canvas**, from its top left corner |
| `doc_x`, `doc_y` | the same | the pointer in **points of the document**: (`x` − `view_offset_x`)/`zoom_level`, and so for y. At a zoom of 0, `x` and `y` themselves |
| `modifiers.shift`, `modifiers.alt` | press, move, release | true or false |
| `modifiers.ctrl`, `modifiers.meta` | the same | **always false** |
| `dragging` | move | whether the main button is down |
| `key` | keys | the key's name |
| `modifiers` with all four | key down | as held; all false for Escape |

A double click has no modifiers, and a key going up only its `key`. **There is no `button`, no `modifiers.cmd`, and no wheel field:** every button of the mouse acts as the main one. A field that is not there is null. A double click comes after two presses and two releases, which the tool has got as such.

The pointer reaches the tool only over the canvas; but **a press on the canvas captures the pointer**: until the button goes up, the moves and the release reach the tool from wherever the pointer is, also over a panel or beyond the edge. There is no event for a cancelled gesture.

A press goes first to a waiting pick of a gradient stop's colour, then, without Shift and Alt, to Align's pick of a key object (PANELS.md, ALIGN.md). If one of them takes it, the tool gets nothing.

### What an expression sees

| name | in a tool |
|---|---|
| `event` | the table above |
| `tool` | the tool's own state, `tool.zoom.moved` |
| `state` | the keys handed over (below), and what the tool itself has set |
| `preferences` | as everywhere (EFFECTS.md) |
| `active_document` | only `zoom_level`, `view_offset_x`, `view_offset_y`; `isolation_root`, the path of the container a person works in, else null; `drawing_refused`, true when a new element could not be drawn now, and `layer_refuses_drawing`, true when the active layer is locked or hidden (TOOLS_DRAWING.md); `selection_orphan_count`; `artboard_options` with its two keys; `artboards_panel_selection_ids`; `artboards_panel_anchor` |

**Of the app's state only these keys are handed to a tool**, afresh before every event: `fill_on_top`, `fill_color`, `stroke_color`, `stroke_brush`, `stroke_brush_overrides`; `blob_brush_size`, `_angle`, `_roundness`, `_fidelity`, `_keep_selected`, `_merge_only_with_selection`; `paintbrush_fidelity`, `_fill_new_strokes`, `_keep_selected`, `_edit_selected_paths`, `_edit_within`; and the nine `magic_wand_…` keys. Everything else is null for a tool, or the value the effect takes when nothing is said. So Scale Strokes and Scale Corners do not reach the Scale tool, nor does a reference point that another tool has set. The options of the Eyedropper and the Weight of the Stroke panel do not reach their tools either; that is a fault, see *The Eyedropper* and TOOLS_DRAWING.md, *Paintbrush*.

The functions that only a tool has:

| function | result |
|---|---|
| `hit_test(x, y)` | the path of what a plain click takes at this point of the document, or null (SELECTION.md, *What a click takes*) |
| `hit_test(x, y, root)` | the same among the children of the container `root`; with null as without it |
| `hit_test_deep(x, y)` | the leaf under the point, at any depth |
| `hit_test_deep(x, y, true)` | the same, where locked elements are hit too; hidden ones never |
| `is_group(p)` | true only for an element of type `group`; a layer is none |
| `selection_contains(p)` | true when exactly this path has an entry, whole or partial; an entry of its group does not count |
| `selection_empty()` | true when nothing is selected |
| `buffer_length`, `anchor_buffer_length`, `anchor_buffer_close_hit`, `anchor_buffer_hit` | TOOLS_DRAWING.md |

### Effects and dialogs in a tool

A handler's effects run in order, each seeing what the earlier ones did, as EFFECTS.md tells. `dispatch` runs an action of `actions.yaml`. **`open_dialog` takes its parameters in the tool's scope, and the dialog opens as soon as the event has been handled:** after the release of an Alt+click with a transform tool, after the double click of the Artboard tool.

## One gesture, one undo step

A gesture runs from the press to the release. The rule for the person is in OP_LOG.md, *Gestures and live edits*. For the tool's effects it means:

1. The press opens the gesture. If the last one never got its release, it is ended first, and its step stays.
2. `doc.snapshot` keeps the document as it stands. All edits from there to the end of the gesture are one step, over all moves. In a gesture without `doc.snapshot`, each event that changes the document is a step of its own.
3. At the release the handler runs, then the step is closed. It is dropped when the document, selection included, is what it was at the snapshot.
4. `doc.snapshot.restore` puts back the document of the snapshot. Nothing of the gesture is left to undo.
5. `doc.preview.capture`, `restore`, `clear` keep a second copy in the same way, for drags that begin afresh from the first document at every move.
6. **`doc.selection.capture`** keeps the selection, and `doc.selection.restore` brings it back, less what is no longer there. The three selecting tools that drag (Selection, Interior Selection, Partial Selection) keep it at the press, because the press itself changes it. Neither is a step.
7. **An arrow key or another command in the middle** closes the step with what the drag did so far. If the drag goes on, what it still does is a new step. The tool notices nothing: its own state goes on.
8. **Undo in the middle ends the drag.** What the drag did is taken back, and what the pointer still does until the release changes nothing. The tool's own state goes on to the release, so the next press begins afresh. Redo brings back what the drag had done. This holds once the gesture has kept its `doc.snapshot`; before that Undo takes back the step before, and the gesture goes on.
9. **The Artboard tool keeps no `doc.snapshot`: what its drag shows is a preview and no step until the release.** Undo in the middle therefore takes back the step before the drag, if there is one. At every move and at the release the Artboard tool begins again from the document at the press, so what an undo or a nudge did in between is gone from the drawing then, though the nudge stays a step of its own. The Gradient tool does the same after a nudge.

Changing the selection alone, the view and the tool's state is never a step. A gesture is never joined to the step before it.

*Example.* A rect at x = 10 is dragged by 10 with the Selection tool; then the right arrow is pressed; then the drag goes on by another 10. The rect is at x = 31 and Undo can be pressed 3 times. With Undo in the place of the arrow, the rect stays at 10 and there is no step.

**Leaving a tool in the middle of a drag** does what Escape does: it puts the document back in the Selection, Interior Selection, Partial Selection, Artboard and Gradient tools, and in the first three the selection too (their `on_leave` says so). Scale, Rotate, Shear and Lasso have changed nothing yet. The zoom and the pan stay as they are.

## Keys

1. **Escape and Enter both reach the tool as the key `Escape`.** A waiting pick of a gradient stop goes first, then a text being typed. After the tool, Escape alone also leaves the editing of a mask.
2. A bare `Shift`, `Alt`, `Control` or `Meta` goes to the tool when it goes down and up, under these names. **When the tool has `follows_modifiers: true` and Shift or Alt has changed, its last move then runs once more,** at the same place and with the keys as they are now. Before the first event of the pointer there is nothing to run.
3. The keys in the tool's `claims_keys` go to the tool, not to the app: `Delete` and `Backspace` to the Artboard tool, `ArrowUp` and `ArrowDown` to the Polygon and the Star. With `claims_keys_if`, an expression over the tool's state, they do so only while it is true: the arrow keys while a shape is being drawn, so that before and after it they nudge the selection.
4. Every other key is a shortcut of the app (`shortcuts.yaml`): it does not reach the tool.

**The space bar lends the Hand tool.** While it is down, the pointer works the Hand; when it goes up, or the window loses the keyboard, the tool that was in use comes back. The lent tool is not taken anew: `on_leave` of the tool before runs (so a drag in the middle ends as told above), but no state is reset and no `on_enter` runs. Repeats of the held key count for nothing, and a tool's letter does nothing while the Hand is lent. Nothing is lent when the Hand is in use already, or while a text or a field has the keyboard.

**The key Z lends the Zoom tool.** The key takes the tool at once. If the pointer is pressed before the key goes up, the tool was only lent: when it goes up, or the window loses the keyboard, the tool that was in use comes back, unless another one was chosen meanwhile. If it is not pressed, the key was tapped, and the Zoom tool stays. Repeats of the held key count for nothing. Letting go of Z in the middle of a drag ends it as when another tool is taken. When the space bar has the Hand at that moment, the Hand stays, and what the space bar gives back is the tool that was in use before Z.

## The wheel

The wheel works with every tool, on the view alone. dy is its vertical movement in pixels, down positive; a line counts 16, a page 800. The web app does not use the horizontal movement; in the Mac and Windows apps `view_offset_x` becomes less by it, and on Windows Shift turns the wheel sideways.

| held | what happens |
|---|---|
| Alt | one step of `zoom_in` (dy < 0) or `zoom_out` (dy > 0) with the pointer as anchor, whatever the size of dy |
| Cmd | `view_offset_x` becomes less by dy |
| Ctrl, or nothing | `view_offset_y` becomes less by dy |

## The buttons of the toolbar

A button with `alternates` stands for several tools and has a small triangle in its lower right corner. It shows the icon of its tool in use, else of its first one.

- **A click** takes the first tool of the button. If one of the button's tools is in use, that one stays. **jas does not remember the last alternate:** when another button's tool is taken in between, the next click takes the first tool again.
- **Holding the button for 250 ms** opens the menu of its alternates beside it. A click on an item takes that tool and closes the menu.
- **A double click opens the options of the tool in use.** The first that the tool's YAML names counts: `tool_options_panel` shows that panel, `tool_options_action` runs that action, `tool_options_dialog` opens that dialog. A tool with none of them does nothing. An item of the menu has no double click.

## The cursor

The cursor's name is the tool's `cursor` in the YAML, except for four tools, where it follows the tool's own state. The states are asked from the top; the first that fits gives the name.

| tool | state | cursor |
|---|---|---|
| `hand` | `mode` is `panning` | `grabbing` |
| | else | `open_hand` |
| `zoom` | `alt_held` is true | `zoom-out` |
| | else | `zoom_in` |
| `artboard` | `mode` is `moving` or `moving_pending` | `move` |
| | `duplicating` or `duplicating_pending` | `copy` |
| | `resizing` | that of the handle `hit_handle_pos` |
| | `creating` | `crosshair` |
| | `hover_kind` is `handle:` and a place | that of the handle |
| | `hover_kind` is `interior` | `copy` when `alt_held`, else `move` |
| | else | `crosshair` |
| `gradient` | `handle` is null or empty | `crosshair` |
| | `mode` is `handle` | `grabbing` |
| | else | `grab` |

The handles: `nw`, `se`: `nwse-resize`; `ne`, `sw`: `nesw-resize`; `n`, `s`: `ns-resize`; `e`, `w`: `ew-resize`; any other place, or none: `default`. In `alt_held` only a true boolean counts, not a string. The two type tools have no YAML; their cursor is `text`.

On the page the browser shows for `open_hand` `grab`, for `arrow` `default`, for `zoom_in` `zoom-in`, for `eyedropper` `crosshair`. `none` shows no pointer; the tool draws one itself. `hollow_arrow` is a picture of 20 by 20 pixels, a white arrow with a black outline, whose point is at (1, 1); `hollow_arrow_plus` is the same in 22 by 22, with a small plus at the upper right.

## Overlays

`overlay` is one entry or a list, each with an `if` and a `render`. All whose `if` is true (or is missing) are drawn, in order, after the document. **Overlays are drawn in pixels of the canvas: lines and marks keep their size at every zoom.** A geometry field is a number or an expression; what is no number counts as 0. An unknown `type` draws nothing. `style` understands `fill`, `stroke`, `stroke-width` and `stroke-dasharray` (numbers parted by spaces or commas); `none`, or a paint that is not named, draws nothing.

"Blue" below is `rgb(0,120,255)`.

| type | what it draws |
|---|---|
| `rect` | `x y width height` in pixels; `rx`, `ry`: corners round with the greater of the two, at most half the shorter side |
| `ellipse` | `cx cy rx ry`; nothing when a radius is not above 0 |
| `line` | `x1 y1 x2 y2`, stroke only |
| `polygon` | the regular polygon the tool would make, from its first edge `x1 y1 x2 y2` and `sides` (0 counts as 5) |
| `star` | the star that fills the box between the corners `x1 y1` and `x2 y2`, with `points` (0 counts as 5) |
| `buffer_polygon` | the points in `buffer`, taken from the document to the canvas, as a closed shape |
| `buffer_polyline` | the same as an open line, from 2 points on; with `close_hint` true also a line from the last to the first point, 1 px, dashed 4 4 |
| `marquee_rect` | the box between two corners, 1 px `#666`, dashed 4 2; nothing when it has no width or no height |
| `partial_selection_overlay` | for every selected path, for every handle that stands off its anchor: a 1 px blue line from the anchor and a white circle of radius 3 with a 1 px blue outline. In `mode` `marquee` also the marquee: 1 px `rgba(0,120,215,0.8)`, filled `rgba(0,120,215,0.1)`. The places ignore the element's transforms, so in a turned group the marks stand beside the real handles |
| `reference_point_cross` | `#4A9EFF`, 1 px: a cross with arms of 6 px and a dot of radius 2, at `ref_point`, or in the middle of the selection as *Scale, Rotate, Shear* finds it |
| `bbox_ghost` | the four corners of the selection's evaluated box, carried by the transform that a release here would make; 1 px `#4A9EFF`, dashed 4 2 |
| `artboard_resize_handles` | eight squares of 8 px on the corners and the middles of the sides of that artboard, white, with a 1.5 px blue outline |
| `artboard_outline_preview` | the outlines, 1 px blue, of the artboards as the drag has moved or resized them, not rounded to whole points; Shift holds also a duplicate to one axis here. While resizing, the handles too, with a 1 px outline |
| `gradient_handles` | see *The Gradient tool* |
| `gradient_line` | a line, white 3 px under blue 1 px |
| `cursor_color_chip` | a square of 12 px whose corner lies 12 px right of and below the pointer, in the sampled fill; without a fill white with a red (`#ff0000`) diagonal of 1.5 px from the lower left to the upper right. Its outline of 1 px has the sampled stroke's colour, or `#888888` |
| `pen_overlay` | for the anchors in `buffer`: the curves between them, 1 px in `path_color`; while `placing`, the next curve to the pointer, 1 px in `preview_color`, dashed 4 4 (to the first anchor when the pointer is within `close_radius` pixels of it); for each smooth anchor the line between its handles and white circles of radius 3 in `handle_color`; each anchor as a square of 10 px, or with `anchor_marker` `dot` a dot of radius 4, in `anchor_color`; and when the pointer is within `close_radius` of the first of two or more anchors, a ring of radius 7, 2 px, in `close_hit_color`. With `take_radius`, while `placing` and not at that first anchor: a ring of radius 7, 1 px, in `anchor_color` round the handle or anchor within `take_radius` pixels that a press would take, in place of the next curve |
| `anchor_point_handles` | for the anchor that the Anchor Point tool holds: a 1 px blue line from it to each handle that stands off it, and there a white circle of radius 3 with a 1 px blue outline |
| `oval_cursor` | the brush's tip at the pointer: an oval with the radii `default_size`/2 and `default_size`·`default_roundness`/200, both times the zoom and with 1 as the least size and roundness, turned by `default_angle`; 1 px in `stroke_color`, dashed 4 4 when `dashed`; and a cross with arms of 3 px. With two or more points in `buffer` also the tip at each point: in `mode` `painting` filled with opacity 0.3, in `erasing` as an outline dashed 3 3 |

## Shift and Alt in a drag

**The keys that count are those held at the last move or at the release.** A drag may begin without them. Pressing or letting go of Shift or Alt while the pointer rests is seen at once in the tools whose YAML has `follows_modifiers: true` (*Keys*); in the others at the next move.

**Shift holds a direction to steps of 45°.** Let (dx, dy) be the way from a fixed point to the pointer, in points of the page. Shift puts in its place the nearest point on the nearest of the eight directions:

- |dy| ≤ |dx|·tan 22.5°: level, (dx, 0);
- |dx| ≤ |dy|·tan 22.5°: upright, (0, dy);
- else slanting: both ways are (|dx| + |dy|)/2, each with its own sign.

So a level line ends straight below or above the pointer, and exactly between two steps the level or the upright one wins. The angles are those of the page, whatever the zoom, and also in a layer or group that is turned. *Example.* (100, 30) becomes (100, 0); (100, 50) becomes (75, 75). In an expression these are `hold_45_x(dx, dy)` and `hold_45_y(dx, dy)`.

**A click stays a click.** Whether the pointer has moved, and how far, is asked of the pointer itself and never of the held place, which lies beside it. So a Shift+click a little beside an anchor pulls no handles out.

**Alt draws from the middle, or makes a copy.** It draws from the middle where a shape is made, and copies where one is moved or transformed. With both keys Shift does its work first, then Alt.

| tool | Shift | Alt |
|---|---|---|
| Selection, Interior Selection, Partial Selection, moving | the way from the press is held | a copy is moved |
| Partial Selection, Anchor Point, a handle | the handle is held about its anchor | nothing, Partial Selection copies when no handle was pressed |
| Line | held about the press | the press is the middle |
| Pen | the anchor is held about the one before, a handle about its anchor | nothing |
| Rectangle, rounded rectangle, ellipse, a new artboard | a square, a circle | the press is the middle |
| Polygon | the first side is held; with Alt the first corner about the middle | the press is the middle, the pointer the first corner |
| Star | nothing | the press is the middle |
| Scale | both ways alike | a copy is scaled |
| Rotate | the angle goes to a multiple of 45° | a copy is turned |
| Shear | level or upright | a copy is sheared |
| Artboard | *Moving* and *Resizing* below | the same |
| Gradient | the angle to a multiple of 45°, the middle along one axis | takes a focus out of the middle |
| Pencil, Paintbrush, Blob Brush, Smooth, Path Eraser | nothing | TOOLS_DRAWING.md |

A drag with Shift or Alt is one undo step like any other, and Escape takes it back.

## Distances

**How near is near, and how far is a drag, is counted in pixels of the screen, at every zoom.** The tools divide by the zoom before they compare in the document: at zoom 2 the Partial Selection tool finds a control point nearer than 4 points of the page, at zoom 0.5 one nearer than 16.

| tool | distance in pixels |
|---|---|
| Selection, Interior Selection | none: the first move of the pointer to another place already moves |
| Partial Selection | a control point or a handle is hit when nearer than 8 (not at 8) |
| | a drag of control points begins when more than 4 away from the press |
| | a drag of a handle begins when more than 0.5 away |
| | a marquee is one that is more than 1 wide or high |
| Scale, Rotate, Shear | a drag is one that at some moment was more than 2 away in x or in y |
| Zoom, Artboard, Gradient | a drag is one that was more than 4 away in x or in y |
| Artboard | a handle is hit up to 8 away in x and in y |
| Gradient | a handle is hit up to 8 away in a straight line |

What a click finds beside an outline is in SELECTION.md, the distances of the drawing tools in TOOLS_DRAWING.md. The sizes of the brush tips, of the path eraser and of the Smooth tool's circle are points of the page.

Once a drag is one, it stays one, even if the pointer comes back. The Zoom tool then keeps the last zoom while the pointer is within the 4 pixels.

## The selecting tools

SELECTION.md says what a click, a marquee and a lasso take. The YAML says the rest; only what follows from it unexpectedly, or stands not in it, is told here.

### Selection

- A press on an element selects at once, on the press. On one that is selected already the selection stays, so all of it can be dragged; **a mere click, without Shift and Alt, then leaves that one alone selected**, at the release. A move that ends where the button went down is no move yet. Shift+press adds one that is not selected. **On one that is, a mere Shift+click takes it out**, at the release; a drag with Shift moves it with the others, and with Shift and Alt copies them.
- **Shift in the drag** holds the way to steps of 45° (*Shift and Alt in a drag*), counted from the press, also when Shift goes down midway: the elements then jump to the held way, and back to the pointer when it is let go. A copy is held in the same way.
- Alt at the press makes copies at the first move. Alt pressed later turns the drag into one of copies, with the originals back in their place, for as long as the moves come with Alt; if the last one did, the copies stay.
- **Alt seen for the first time at the release** does the same: the originals go back to their place, and the copies lie at the pointer. So a rect dragged by 30 stays at 0 with a copy at 30, and a click with Alt pressed before the release makes a copy on the spot. An Alt+click, held from the press on, makes none.
- **Only moves count, not the place of the release.** A press and a release at different places without a move between them move nothing.
- A press on empty canvas clears the selection, unless Shift is held; the release takes what the marquee touches, and Shift at the *release* decides whether it is added.
- **Without a move there is no marquee.** A click takes only what is hit where it goes down, and in outline mode the inside of a shape is not hit.
- **A double click on a group** enters it: clicks and marquees then see only its children, and a press outside finds nothing and clears the selection. A double click on a leaf does nothing. A double click where nothing is hit leaves one level. Escape does not leave.
- **Escape in a drag or a marquee, or choosing another tool, takes back all of it.** The elements are where they were, and the selection is what it was before the press. After the release Escape changes nothing.

### Interior Selection

It takes the leaf under the pointer, whatever groups it is in, and does not mind the container a person works in. **A press without Shift always leaves this one element selected**, also when several were selected, so only one element can be dragged. Alt counts at the press only; Shift holds the drag as in the Selection tool. Escape and another tool take back a gesture as there. Its marquee takes control points, as the one of the Partial Selection tool, with no least size: a click on a corner of an unpainted rect selects that corner.

### Partial Selection

The effect `doc.path.probe_partial_hit: {x, y, hit_radius, shift}` decides what a press does. A `hit_radius` of 0 counts as 8.

1. **Handles** of the selected paths, in the order of the selection, anchor by anchor, the incoming one before the outgoing. The first within reach is taken: `mode` becomes `handle`, and `handle_path`, `handle_anchor_idx` and `handle_type` (`in` or `out`) name it. A handle that lies on its anchor is not found. A handle of a locked path is not dragged (not so yet: EDITING.md, *Locked elements*).
2. **Control points** of every element that is neither locked nor hidden, on its own or through a group or a layer, at any depth, unpainted ones too. **The layers are asked from the undermost up**, but in each layer and group the topmost element first. The first element with a point within reach wins, with its first such point; not the nearest. A transformed live element is one element with four points.
   - The point is not chosen yet, without Shift: it alone is selected. So it is in an element that is selected whole: a drag then moves this one point.
   - With Shift: it is added or taken away, the rest stays. Taking away the last leaves an entry without points.
   - It is chosen already, without Shift: nothing changes, so that several points can be dragged together.

   `mode` becomes `moving_pending`.
3. **Else** `mode` is `marquee`.

Points and handles are compared on the page, through all transforms.

`doc.path.commit_partial_marquee: {x1, y1, x2, y2, additive}` selects control points in the box when it is more than 1 pixel of the screen wide or high. A smaller one is a click: it clears the selection, unless `additive`. `doc.partial_select_in_rect`, with the same keys, has no such least size.

`doc.move_path_handle: {dx, dy}` moves the handle found by the probe; its opposite follows as in DOCUMENT.md. The probe also puts the places on the page where the handle and its anchor are drawn into `handle_x`, `handle_y`, `anchor_x`, `anchor_y`. **With Shift** the handle is held to steps of 45° about its anchor, on the page; a press beside the middle of the handle counts for nothing. *Example.* A handle 15 to the right of its anchor, dragged by (15, −9), would be at (30, −9) from it and goes to (30, 0). Moving points: EDITING.md; with Shift their way is held as in the Selection tool. Alt works as in the Selection tool, also at the release (but not for a click), and copies whole elements. Escape and another tool take back a gesture as there, the chosen points too.

### Lasso

The points are those of the press and of every move; the place of the release does not count. With fewer than 3 points, `doc.select_polygon_from_buffer` finds nothing, and the selection is cleared unless Shift was held. **Shift counts at the press.** Escape leaves the selection as it was.

### Magic Wand

The seed is the leaf under the pointer; locked elements cannot be hit. `doc.magic_wand.apply: {seed, mode}` compares every leaf of the document with it: at any depth, neither locked nor hidden, on its own or from above. A transformed element is one candidate, and may be the seed; it matches when any leaf in it matches any leaf of the seed, each leaf's opacity multiplied by the wrapper's.

A candidate must fulfil **every criterion that is switched on** in the Magic Wand panel, with the tolerance that stands there; the column "plain" gives what the panel shows at first and after Reset. With none on, only the seed itself is taken; the seed is always taken.

| criterion (`magic_wand_…`) | plain | fulfilled when |
|---|---|---|
| `fill_color`, `fill_tolerance` | on, 32 | √(Δr² + Δg² + Δb²) ≤ the tolerance, the parts from 0 to 255 and not rounded; or neither has a fill. One with and one without: no. Gradients: below |
| `stroke_color`, `stroke_tolerance` | on, 32 | the same for the strokes |
| `stroke_weight`, `stroke_weight_tolerance` | on, 5 | the widths differ by at most this many points; or neither has a stroke |
| `opacity`, `opacity_tolerance` | on, 5 | 100·\|the difference of the elements' opacities\| ≤ the tolerance |
| `blending_mode` | off | the same mode |

**Two gradients are alike** when they have the same type (linear, radial, freeform) and the same number of stops, and the colours of the first stops along the way, of the second, and so on (of a freeform gradient the nodes, in their order), each lie within the tolerance as above. Where the stops stand, their opacity and the angle are not compared. A gradient and a plain colour are never alike.

The opacity of a paint and the opacity of groups are not looked at. The numbers are compared as they come out of the machine: opacity 0.95 against 1 gives a hair more than 5 and does not match.

| mode | when | selection afterwards |
|---|---|---|
| `replace` | plain click | what was found, in the order of the document |
| `add` | Shift, also with Alt | the old entries, then the new ones; a leaf in a group that is selected itself is not added |
| `subtract` | Alt | the old entries without what was found |

A click on nothing clears the selection; with Shift or Alt it does nothing. The wand works on the press, and there is no undo step.

## Scale, Rotate, Shear

A press notes the point and keeps the document; **until the release nothing changes but the ghost**. A drag then transforms the selection in one step. **With Alt held at the release** the selected elements stay as they are, and copies of them are transformed and selected, each copy just above its original, in one step. Only the release decides: Alt let go before it makes no copy. A drag that would change nothing makes none either. A click sets the reference point. With nothing selected a drag does nothing. Hidden elements in the selection are transformed like the others; locked ones are not (not so yet: EDITING.md, *Locked elements*).

**The reference point r** is `state.transform_reference_point` when that is a list of two numbers. Else it is the middle of the box around the evaluated boxes of all selected elements: transforms count, strokes do not.

- **A click** puts r on the clicked point of the document. It stays there, for this tool alone, whatever is selected next, and through Escape. Nothing on the page takes it back to the middle.
- **Alt+click** does the same and opens the tool's options dialog, which then works about the clicked point.
- The dialog opened from the toolbar works about the middle of the selection, also after a click with the tool.

Let p be the press, c the release, both in points of the document.

**Scale.** sx = (c.x − r.x)/(p.x − r.x), and 1 when the divisor is smaller than 10⁻⁹; sy likewise. With Shift both become s = √|sx·sy|, negative when sx·sy < 0. The YAML of the tool sends `wrap`, so each element gets a transformed element around it, or the matrix of its own is changed (LIVE.md). **On the canvas strokes are always scaled and corners are not**, whatever the dialog says.

*Example.* The rect 10, 20, 100 by 50, r in its middle (60, 45), dragged from (110, 70) to (130, 120): sx = 1.4, sy = 3, the matrix {1.4, 0, 0, 3, −24, −90}. With Shift both are 2.04939.

**Rotate.** θ = atan2(p.y − r.y, p.x − r.x) − atan2(c.y − r.y, c.x − r.x) in degrees, positive **counter-clockwise** on the screen. With Shift it goes to the nearest multiple of 45, halves away from zero. θ is not brought into ±180.

*Example.* The same rect, dragged from (110, 45) to (110, 60): θ = −16.699244, the transform {0.957826, 0.287348, −0.287348, 0.957826, 15.461078, −15.343056}.

**Shear.** Without Shift the line through r and p stays fixed, and all else slides parallel to it, the farther away the more. With a = p − r, len = |a| and the unit normal n = (−a.y, a.x)/len: the angle is atan(−((c − p)·n)/len), the axis `custom`, `axis_angle` = atan2(−a.y, a.x), all in degrees. So the point r + v goes by (v·n)·((c − p)·n)/len in the direction from r to p. With Shift, and dx, dy = c − p:

- |dx| ≥ |dy|: `horizontal`, tan(angle) = −dx/(p.y − r.y);
- else `vertical`, tan(angle) = −dy/(p.x − r.x).

*Example.* The same rect. From (60, 20) to (80, 25) with Shift: {1, 0, −0.8, 1, 36, 0}. From (110, 70) to (130, 60) without: {1.128, 0.064, −0.256, 0.872, 3.84, 1.92}.

**What lies level with r does not slide,** and so a press there can lead nothing: with a divisor, or a len, smaller than 10⁻⁹ nothing is sheared, as Scale leaves a side alone. The nearer the press to that level, the steeper the shear; the angle goes to ±89.9°, as in the options dialog, and no farther. *Example.* The same rect with Shift: from (110, 45) to (130, 45) it stays as it is; from (110, 45.01) to (130, 45.01) the angle is −89.9.

**In a turned or scaled group** the element goes where the ghost shows it. The numbers r, p and c are points of the page, and so the matrix made from them is one of the page; EDITING.md, *Scaling, rotating, shearing*, tells how it is taken into the coordinates of the element's parent. *Example.* The rect 10, 20, 100 by 50 in a group {0, 1, −1, 0, 300, 0} has its middle on the page at (255, 60). Dragged with Rotate from (300, 60) to (250, 60), it gets {−1, 0, 0, −1, 120, 90}, a half turn about its own middle.

### The effects

`doc.scale.apply`, `doc.rotate.apply` and `doc.shear.apply` take either the drag, `{press_x, press_y, cursor_x, cursor_y, shift}`, or the numbers: `{sx, sy}` as factors, `{angle}`, `{angle, axis, axis_angle}`. Beside them:

| key | meaning |
|---|---|
| `copy` | the selected elements are copied on the spot first (EDITING.md, *Copying*) and the copies are transformed and selected |
| `journal` | true: one undo step. Else the document is changed without a step, for a preview |
| `wrap` | scale only: LIVE.md, *How scaling makes them* |
| `scale_strokes`, `scale_corners` | scale only; what is not given is read from `state`, else true and false |

When nothing would change (both factors within 10⁻⁹ of 1, or an angle smaller than 10⁻⁹) nothing happens, **and no copy is made**. An angle of 360 is not nothing: the element gets {1, 0, 0, 1, 0, 0}. A factor of 0 is carried out.

## Hand and Zoom

None of this is an undo step.

**The Hand tool.** `doc.pan.apply: {press_x, press_y, cursor_x, cursor_y, initial_offx, initial_offy}` sets the offset to the one at the press plus the way of the pointer in pixels. There is no edge to the canvas. The pan follows the moves; the release adds nothing. Escape in a drag brings the first offset back; a click does nothing. *Example.* At zoom 2 and offset (30, −10) a drag from (100, 200) to (130, 180) gives (60, −30).

**Zoom, a click:** `zoom_in`, or `zoom_out` when Alt was held **at the press**, with the place of the *release* as anchor (EFFECTS.md, *Changing the view*). The step is the preference `viewport.zoom_step`, 1.2. *Example.* From the same view a click at (100, 200) gives 2.4 and (16, −52), an Alt+click 1.666667 and (41.666667, 25). A negative coordinate of the click counts as the middle of the canvas on that axis; the other coordinate stays.

**Zoom, a drag.** With the preference `viewport.scrubby_zoom` true, as it plainly is, the drag zooms while it goes, `doc.zoom.scrubby`:

- d is the way to the right since the press, in pixels. The vertical way does not count.
- The zoom is z′ = z₀ · e^(d/g), held between 0.1 and 64; z₀ is the zoom at the press and g the preference `viewport.scrubby_zoom_gain`, 144.
- When `alt_held` differs from `alt_at_press`, −d stands for d. **So a drag with Alt held from the press on zooms in to the right like a plain one;** only pressing or letting go of Alt on the way turns it round.
- The point under the press stays: ox′ = px − (px − ox₀)·z′/z₀, and so for y.

*Example.* From the same view, from (100, 200) by 72 to the right: zoom 3.297443, offset (−15.410489, −146.231467).

The release does nothing more. Escape in a drag calls `doc.zoom.set_full: {zoom, offset_x, offset_y}` with the first view; it sets the zoom, held as above, and the offset as given.

With the preference false a drag draws a marquee, and at the release `doc.zoom.fit_marquee: {press_x, press_y, cursor_x, cursor_y}` shows it: nothing when its width or height is under 10 pixels or the size of the canvas is not known, else the box, taken to the document, is fitted as by `doc.zoom.fit_rect` with the padding 0.

## The Artboard tool

"Selected" here means selected in the Artboards panel (ARTBOARDS_PRINT.md). The tool reads that selection and writes it. Elements are never selected by it.

### What a press finds

`doc.artboard.probe_hit: {x, y, shift, cmd, alt}`, in points:

1. **A handle, only when exactly one artboard is selected:** the corners and the middles of its sides, asked in the order `nw n ne e se s sw w`. `mode` becomes `resizing`.
2. **An artboard: its name, or its inside,** edges included; of several, the last in the list. The names are asked first, as they are drawn over everything: the name's box is as wide as the label (the number, two blanks, the name; CANVAS.md, layer 7) and reaches from the artboard's top edge 16.2 points up. `hit_name` says whether the name was hit; for all else a press on the name is one inside the artboard. `mode` becomes `duplicating_pending` with Alt, else `moving_pending`. **With Alt too the press selects:**
   - a plain press on one that is not selected selects it alone and makes it the anchor of the panel's selection;
   - a plain press on a selected one keeps the selection, so that all can be dragged; if it was only a click without Alt, the release then selects it alone;
   - with Shift: all artboards from the anchor to this one, in the order of the list; the anchor stays. Without an anchor it is like a plain press;
   - `cmd` would toggle, but the event never has it: a Ctrl+click or Cmd+click is a plain click.
3. **Empty canvas:** nothing is selected any more. `mode` becomes `creating`.

The selection holds ids, and **an id stays selected when its artboard is gone**, deleted or undone, until a press selects anew.

`doc.artboard.probe_hover: {x, y}` asks the same questions without changing anything and sets `hover_kind`: `handle:nw`, `interior` or `empty`.

### Dragging

All numbers begin from the document at the press at every move, so nothing adds up. The artboard shows its new place while the drag goes, unless the document's `update_while_dragging` is false; then only outlines do. One drag is one undo step. Rounding is to whole points, halves away from zero, and only at the release.

**Moving** takes all selected artboards along, else the pressed one. (dx, dy) is the way of the pointer; with Shift the smaller of the two is 0, and dx when they are equal. dx and dy are rounded, not the place: an artboard at 0.5 stays on a half. A move that rounds to (0, 0) is no step.

**The elements on the artboards go with them,** and are copied with a copy, unless `state.artboard_move_artwork` is false: then only the artboards move, or an empty artboard is copied. The setting is a ticked item in the menu of the Artboards panel, **Move Artwork with Artboard**; each document has its own, and it begins as true. It is for this tool: Duplicate Artboards always copies the elements too, and the Rearrange dialog has a box of its own. Each element is judged by its painted box on the page, strokes and transforms included:

- It moves when the box lies wholly in exactly one artboard, edges allowed, and that artboard is moving. What lies in two artboards at once, or crosses an edge, stays.
- A group or an inner layer that passes as a whole moves as a whole. If it does not, its children are judged one by one. **A group with a mask that is not disabled is never divided.**
- Layers themselves do not move; their children are judged.
- Locked and hidden elements move too.
- An instance moves only as far as its original does not already carry it.

**Duplicating** (Alt at the press) takes the pressed artboard alone, even when more are selected. Shift has no effect on the result. The copy gets a new id, the next free name `Artboard N` and the end of the list, and is afterwards the one selected. The same elements as above are copied, moved by (dx, dy) and put on top of their layer. A group of which only some children qualify is copied with these children only. The copies have no ids; the copy of an instance still refers to the old original. Alt let go or pressed on the way changes nothing.

**Creating:** the corners are the press and the pointer. With Shift it is a square: its side is the longer way of the pointer from the press, rounded, and it grows toward the pointer. With Alt the press is the middle, so that the pointer's corner has its opposite as far on the other side; with both keys it is a square about the press with twice that side. x and y are then the lesser of the two corners' coordinates, each rounded; width and height are the rounded differences, at least 1. The name is the next `Artboard N`, all else plain. The new artboard is at the end of the list and selected.

*Examples.* From (150.4, 100.6) to (300, 200.3): 150, 101, 150 by 100. From (300, 300) to (380.5, 360): with Shift 300, 300, 81 by 81; to (330, 320): with Alt 270, 280, 60 by 40, with both 270, 270, 60 by 60.

**Escape** in a drag puts all back. What the press selected stays selected, also with Alt.

### Resizing

No element changes. The old box is x, y, w, h; c is the pointer. Sides are at least 1; the artboard never turns over.

| held | corner | side |
|---|---|---|
| nothing | the corner goes to c, the opposite corner stays | the side goes to c, the others stay |
| Alt | the middle stays; the half sides are \|c − middle\| in x and in y | the opposite side goes the other way; the half is \|c − middle\| on this axis, the other axis stays |
| Shift | the opposite corner stays, w : h too. With ex, ey the distances of c from it, at least 1: when ex/w > ey/h the width is ex, else the height is ey | the size on this axis as with nothing; the other in the old ratio, about the middle of the cross axis |
| both | as Shift, with the middle fixed and doubled distances | as Shift, with the middle fixed |

At the release the box becomes whole: width and height are rounded. A start (left or top) that has not moved is rounded for itself. If the start moved and the end did not, the start is the rounded end less the size. If both moved, the start is rounded and the size is twice the distance from there to the middle, rounded. So **an axis that nobody touched is rounded as well.**

*Examples.* The artboard 0, 0, 100 by 80. `se` to (120.4, 90.6): 120 by 91. `se` to (150, 90) with Shift: 150 by 120. `e` to x = 150 with Shift: 0, −20, 150 by 120. `se` to (120.3, 90.3) with Alt: −20, −10, 140 by 100. The artboard 200, 0, 60.5 by 40.5, `w` to 205.2: 206, 0, 55 by 41.

### Keys and the double click

Delete and Backspace delete the selected artboards in one step, never the elements on them. Nothing happens when as many ids are selected as there are artboards, or more. Without a selected id they run `delete_selection`. So Delete pressed twice deletes the artboards and then does nothing: the elements stay. During a drag they do nothing. A double click inside an artboard opens `artboard_options` for it at once, not on a handle and not on empty canvas.

**A double click on an artboard's name renames it there.** A field lies over the name, behind the number, with the whole name selected; its letters are as large as the view shows the name, but at least 11 pixels. Enter, or leaving the field, takes what is typed by the rules of `confirm_artboard_rename` (ARTBOARDS_PRINT.md); Escape leaves the old name. While the field is open the panel's `renaming_on_canvas` holds the artboard's id; each document has its own.

### The effects

| effect | does |
|---|---|
| `doc.artboard.move_apply`, `duplicate_apply`, `resize_apply` | one frame of the drag, not rounded; nothing when `update_while_dragging` is false |
| `doc.artboard.duplicate_init` | keeps the pressed artboard's id in `duplicate_source_id` |
| `doc.artboard.move_commit`, `duplicate_commit`, `resize_commit`, `create_commit` | the end of the drag, from the document before it |
| `doc.artboard.rename_on_canvas` | opens the field over the name of the pressed artboard |
| `doc.artboard.click_narrow` | the release of a click on a selected artboard |
| `doc.artboard.delete_panel_selected` | Delete |

## The Eyedropper

It works on the press; one press is one undo step.

**A click takes a sample** from the leaf under the pointer, at any depth; from a locked one too, never from a hidden one or a group. `doc.eyedropper.sample: {source}` puts into `state.eyedropper_cache`: the fill and the stroke with their gradients, the opacity, the mode, the brush of a path and the width points of a line or path. **If anything is selected, it gets the sample at once.** On empty canvas nothing happens and the old sample stays.

**Alt+click gives the sample** to what a plain click would take there, a whole group for instance (`doc.eyedropper.apply_loaded: {target}`). The selection does not matter and does not change. Where nothing, or something locked, is hit, nothing happens. With no sample yet, Alt+click takes one.

**Shift+click takes a colour:** the one that the drawing shows at the point, whatever makes it: a place in a gradient, a letter, two shapes with an opacity over each other, the paper of an artboard. It becomes the fill or the stroke, whichever is on top, just as a colour chosen in the Color panel does (PANELS.md, *Choosing a colour*); the sample stays as it was. The drawing is the artboards and the elements, as they are drawn in the view of now; the handles, the borders, the names and the dimming beside the artboards are not. What lies off every artboard and lets something through is seen on white. Where nothing is drawn, nothing happens. With Alt, Shift counts for nothing. For a colour outside the drawing there is Pick from Screen in the menu of the Color panel.

**Escape** forgets the sample.

Everything goes to every leaf in the target: groups and layers are entered. A leaf that is locked, itself or by what it stands in, is passed over (for one that is locked only from above not so yet: EDITING.md, *Locked elements*). Hidden leaves get it too.

| what | effect on the target |
|---|---|
| fill | the source's: its solid fill with the opacity, and its gradient; none if the source has none. When the source has no gradient, one of the target goes, as it would cover the new fill. A text can carry no gradient: from a source whose fill is only that it keeps its own |
| stroke | replaced by the source's: colour, gradient (or none, if the source has none), opacity, width, cap, join, mitre limit, `align`, dash pattern and offset, arrowheads with their scales and their `arrow_align`. `dash_align_anchors` stays the target's. A source without a stroke takes the stroke away. A text keeps its own from a source whose stroke is only a gradient |
| brush | the source's brush, also without a stroke; `stroke_brush_overrides` stay the target's own. A line or polyline turns into a path for it, a line into one without a fill; other shapes take none. A source without a brush takes it away |
| width points | on lines and paths, also one that has just become a path: the source's, or none |
| opacity, mode | the source's |

**The options** in the tool's dialog say what is given: what is switched off there stays as the target has it. Those for character and paragraph do nothing, as no text attribute is taken.

## The Gradient tool

It edits the gradient of the fill unless `state.fill_on_top` is false; then it edits that of the stroke.

**The edited elements** are the leaves of the selection, groups and layers entered, that can carry a gradient (DOCUMENT.md) and are neither locked nor hidden, on their own or through a group inside the selected entry. Whether something above the entry is hidden does not matter. If something above it is locked, it is not edited (not so yet: EDITING.md, *Locked elements*). An element whose frame has no inverse is left out.

### The handles

Handles are there only when there is exactly one edited element and it has a gradient of that side, linear or radial. They lie in the element's own box and go to the page through all its transforms. The box is that of a rect, ellipse, polygon or polyline without its stroke, but of a path the painted box **with its stroke**.

Let the box be x, y, w, h, and u(α) = (cos α, −sin α): angles run counter-clockwise from the right.

| handle | place |
|---|---|
| `start`, `end` (linear) | the box's middle ∓ u(`angle`)·√(w² + h²)/2 |
| `center` (radial) | (x + w·`center_x`, y + h·`center_y`) |
| `first` | `center` + u(`angle`)·R·`radius`/100, with R = the longer of w and h, halved |
| `second` | `center` + u(`angle` + 90)·(the length to `first`)·`aspect_ratio`/100 |
| `focus` | (x + w·`focus_x`, y + h·`focus_y`), only when the gradient has a focus |

`doc.gradient.probe_hit: {x, y, reach, alt}` puts the nearest handle within reach into `tool.gradient.handle`, else null. Of equally near ones the first counts, in the order `focus first second center end start`. **Alt on the `center` of a gradient without a focus takes a new `focus` out of it.**

**The overlay** `gradient_handles`: for a linear one the line from start to end, white 3 px under blue 1 px. For a radial one its oval (72 points) in the same way, the blue dashed 4 3, and plain lines from the center to `first` and `focus`. Over them the marks, white with a 1.5 px blue outline: `start` and `center` circles of radius 4.5, `second` one of 3.5, `end` and `first` squares of 8, `focus` a diamond reaching 5.5 each way.

### Dragging

`doc.gradient.drag: {handle, press_x, press_y, x, y, reach, shift}`. Each move begins from the gradient at the press. Press and pointer are taken back into the element's own coordinates; q is the pointer there. **A drag of a handle has no threshold.** One drag is one undo step.

| handle | what it sets |
|---|---|
| `end` | `angle` = the angle from the box's middle to q |
| `start` | the same, turned by 180 |
| `center` | moves by the way of the pointer, a focus with it |
| `focus` | moves by the way of the pointer. If it then lies within reach of the center, on the page's scale, the gradient has no focus any more |
| `first` | `angle` from `center` to q; `radius` = 100·distance/R |
| `second` | `aspect_ratio` = 100·(the distance of q from `center`, measured along u(`angle` + 90), either way)/(the length to `first`) |

- Angles lie above −180 and up to 180, rounded to 0.1. With Shift: to the nearest multiple of 45.
- With Shift `center` and `focus` move only along the greater of dx and dy (dx when equal).
- `radius` and `aspect_ratio` are held between 1 and 1000 and rounded to 0.1. The four fractions are rounded to 4 decimals; 0.5 on a side of length 0.

*Example.* A rect 100, 100, 200 by 100 with a plain linear fill gradient has its handles at (88.196601, 150) and (311.803399, 150). `end` to (250, 60) with Shift: `angle` 45. `start` to (80, 140): −4.8.

**A drag that begins on no handle draws the gradient anew,** on every edited element at once. One without a gradient first gets one as `promote_to_gradient` makes it (DOCUMENT.md). A linear one gets the angle from the press to the pointer. A radial one gets its center at the press, `angle` and `radius` as if the pointer were `first`, and no focus; the ratio stays. The stops stay. While it goes, the overlay is the line from the press to the pointer.

*Example.* From (250, 120) to (280, 100) in the same rect: linear `angle` 33.7; radial `center_x` 0.75, `center_y` 0.2, `angle` 33.7, `radius` 36.1.

**A click** (no more than 4 pixels) that hits no handle selects at the *release* what is under it, that one alone; with Shift it is added or taken out. On empty canvas the selection stays. Escape in a drag puts all back.

## Where the YAML says otherwise

- `tools/README.md` calls `event.x` and `event.y` coordinates of the document and lists `client_x`. `x` and `y` are pixels; `doc_x` and `doc_y` are the document's; `client_x` is null.
- The rotate tool's comment gives the angle as pointer less press. jas takes press less pointer, so that a positive angle is counter-clockwise.
- Comments say that the reference point belongs to the document, is shared by the three tools and goes away when the selection changes. It belongs to one tool and stays.
- Comments let the Eyedropper's sample last between sessions. It does not.
- The zoom tool's comments give Ctrl+wheel to zooming. It is Alt+wheel; Ctrl+wheel scrolls.
- The Artboard tool's Cmd+click does not toggle.
