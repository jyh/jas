# The arrangement of the window

This page says how the window under the menu bar is divided, how a person changes that, what each operation on the arrangement does to every field, and how arrangements are kept under names. It leans on `workspace/layout.yaml` for the toolbar, on SCHEMA.md and EFFECTS.md for actions, and on TOOLS.md for what the toolbar's buttons do. The menus, the document tabs, files and the session are in APP.md; what stands inside a panel is in PANELS.md, LAYERS.md and TEXT_PANELS.md.

The words: a **pane** is one of three rectangles, `toolbar`, `canvas` and `dock`. A **dock** is a list of **groups**; a group is a list of **panels**, shown as tabs, one of them active. The docks stand at an edge of the window (`anchored`) or float over it (`floating`). The pane `dock` is the frame in which the dock at the right edge is drawn; the two are different things with different fields.

Nothing here belongs to the document: no change of the arrangement makes an undo step or marks a document as changed.

## The arrangement as data

All lengths are pixels, x to the right, y down, from the top left corner of the **pane area**: the window less the menu bar.

### The whole

| Field | What it holds |
|---|---|
| `version` | 3 |
| `name` | `Workspace` for the arrangement in use |
| `appearance` | the name of the appearance, plainly `dark_gray` |
| `anchored` | a list of `{edge, dock}`, `edge` being `left`, `right` or `bottom`, at most one for each edge. A new edge goes to the end. The first of the list is the **main dock** |
| `floating` | a list of `{x, y, dock}`; a new one goes to the end. `x`, `y` is its top left corner |
| `z_order` | the ids of the floating docks, the hindmost first |
| `next_id` | the id for the next new dock. Each new dock takes it, and it grows by 1; ids are never used again |
| `hidden_panels` | the panels that were closed, in the order of closing, each once |
| `focused_panel` | null, or `{"group": {"dock_id", "group_idx"}, "panel_idx"}`. **No operation reads or changes it**, even if the place it names goes away |
| `pane_layout` | null, or the panes |

### A dock and a group

| Field | Plain value | Meaning |
|---|---|---|
| `id` | | a whole number |
| `width` | 240 for the main dock, 220 for a new floating one | drawn for floating docks and those at the left and bottom; the dock at the right is as wide as the pane `dock` |
| `min_width` | 150 | only a bound for the drawn thickness at the left and bottom |
| `collapsed` | false | drawn as a strip of icons |
| `auto_hide` | false | kept and without effect |
| `groups` | | from top to bottom |
| `panels` | | the panels' short names, from left to right |
| `active` | 0 | the number of the panel shown, from 0 |
| `collapsed` (group) | false | only the row of tabs is shown |
| `height` | null | kept and without effect: a group is as tall as its contents, and no operation sets it |

The sixteen panels are `layers color swatches brushes gradient stroke properties character paragraph artboards align boolean opacity magic_wand symbols concepts`. A panel stands in one place at most. One that stands nowhere need not be in `hidden_panels`: Gradient, Opacity, Magic Wand and Concepts stand nowhere at the start and are not listed as hidden.

### The panes

| Field | What it holds |
|---|---|
| `panes` | the panes `{id, kind, x, y, width, height, config}` |
| `snaps` | a list of `{pane, edge, target}` |
| `z_order` | pane ids, the hindmost first |
| `hidden_panes` | kinds, in the order of hiding |
| `canvas_maximized` | bool |
| `viewport_width`, `viewport_height` | the size of the pane area for which the panes were last laid out |
| `next_pane_id` | 3; no operation makes a pane |

`config` depends on the kind. These are the values a new layout has; the operations go by the `config` of the pane they are given, whatever stands in it:

| | `toolbar` | `canvas` | `dock` |
|---|---|---|---|
| `label` | `Tools` | `Canvas` | `Panels` |
| `min_width` | 72 | 200 | 150 |
| `min_height` | 200 | 200 | 100 |
| `fixed_width` | true | false | false |
| `collapsed_width` | null | null | 36 |
| `double_click_action` | `none` | `maximize` | `redock` |

The pane `dock` is at most 500 wide. This limit goes by the kind and stands in no field. The other two have none.

A **snap** says that an edge of a pane lies on an edge of the window (`{"window": edge}`, always the edge of the same name) or on another pane (`{"pane": {"id", "edge"}}`). Snaps between panes are always written from the left pane's `right` to the right pane's `left`, or from the upper pane's `bottom` to the lower one's `top`. **A snap is a note, not a bond:** a pane does not follow when its neighbour is moved or when the window grows. Snaps matter for the dividers (see *Dragging a divider*) and nowhere else.

### The start

`anchored` holds one dock at the `right` edge, `id` 0, `width` 240, with these groups, all with `active` 0 and none collapsed:

1. `color swatches brushes`
2. `align boolean`
3. `character paragraph`
4. `stroke properties`
5. `artboards layers symbols`

`next_id` is 1, all lists are empty, `focused_panel` is null. These are the groups of `Default` in `default_layouts.yaml`; its `Minimal` and `Painting` are offered nowhere, its pane sizes are not read, and the groups in `layout.yaml` are not used.

The name is `Workspace`. jas without a page (its tests) has `pane_layout` null at the start. On the page the panes are made at once, for a pane area W wide and H high:

| id | kind | x | y | width | height |
|---|---|---|---|---|---|
| 0 | `toolbar` | 0 | 0 | 72 | H |
| 1 | `canvas` | 72 | 0 | c = max(W − 312, 200) | H |
| 2 | `dock` | 72 + c | 0 | 240 | H |

`z_order` is `[1, 0, 2]`. The snaps, in this order: pane 0 `left`, `top`, `bottom` to the window, 0 `right` to 1 `left`; pane 1 `top`, `bottom` to the window, 1 `right` to 2 `left`; pane 2 `right`, `top`, `bottom` to the window.

## The operations

An operation is an object, `{"op": name, …}` with its parameters beside the name. The app makes one for each thing a person does to the arrangement, and an action of the YAML can carry one in its effect `layout` (EFFECTS.md). A dock is named by its `id`, a group and a panel by their places, counted from 0. Parameters in brackets may be missing.

| Docks, groups, panels | Parameters |
|---|---|
| `detach_group` | `dock_id`, `group_idx`, `x`, `y`, (`viewport_w`, `viewport_h`) |
| `detach_panel` | `dock_id`, `group_idx`, `panel_idx`, `x`, `y`, (`viewport_w`, `viewport_h`) |
| `redock` | `dock_id` |
| `snap_to_edge` | `dock_id`, `edge` |
| `set_floating_position` | `dock_id`, `x`, `y` |
| `bring_to_front` | `dock_id` |
| `clamp_floating_docks` | `viewport_w`, `viewport_h` |
| `move_panel_to_group` | `from_dock_id`, `from_group_idx`, `from_panel_idx`, `to_dock_id`, `to_group_idx`, (`to_index`) |
| `reorder_panel` | `dock_id`, `group_idx`, `from`, `to` |
| `drop_on_dock` | `dock_id`, `group_idx`, (`panel_idx`), `to_dock_id`, `to_group_idx`, (`to_index`) |
| `set_active_panel` | `dock_id`, `group_idx`, `panel_idx` |
| `toggle_group_collapsed` | `dock_id`, `group_idx` |
| `close_panel` | `dock_id`, `group_idx`, `panel_idx` |
| `show_panel`, `toggle_panel` | `kind`, a panel's short name |
| `set_dock_collapsed` | `edge`, `value` |
| `toggle_dock_collapsed` | `edge`, (`value`) |

| Panes | Parameters |
|---|---|
| `hide_pane`, `show_pane`, `toggle_pane` | `kind`: `toolbar`, `canvas` or `dock` |
| `set_pane_position` | `pane_id`, `x`, `y` |
| `resize_pane` | `pane_id` or `kind`, `width`, (`height`) |
| `bring_pane_to_front` | `pane_id` |
| `tile_panes` | (`override_pane_id`, `override_width`) |
| `set_canvas_maximized` | `value` |
| `toggle_canvas_maximized` | none |

Rules for all:

- **A parameter that names something is read kindly.** An id or a place that is missing, negative, no number, or written with a decimal point counts as 0. A missing `dock_id` therefore means the dock 0. An `x`, `y`, `width` or `viewport_…` that is missing or no number counts as 0.
- **An id or a place that does not exist: nothing changes**, in no field.
- A missing `kind`, or one that is not text: nothing changes. An unknown word counts as `layers` for a panel and as `canvas` for a pane.
- An `edge` other than `left`, `right`, `bottom`, or none: nothing changes.
- A pane operation while `pane_layout` is null does nothing. An unknown operation does nothing.
- A dock is looked up by its id among the anchored ones first, then among the floating ones.
- `drop_on_dock` is what letting go over a dock does (see *Tabs and groups*): with `panel_idx` a panel is dragged, without it the group; with `to_index` it is let go over the tabs of `to_group_idx`, at that gap, without it at the gap `to_group_idx` between the groups. Only the web and the Windows app have it; on the Mac the same is not an operation.

### Tidying

After a panel or a group has been **taken out of** a dock, and only then, jas tidies:

1. In that dock, groups without panels are removed, so the numbers of the groups after them become less by one.
2. In that dock, an `active` beyond the last panel becomes the last. **Otherwise `active` stays the same number**, even if a panel before it has gone, so another panel comes to the front. *Example:* in `[artboards, layers, symbols]` with `active` 1, `artboards` is closed; there remain `[layers, symbols]` with `active` 1, and Symbols is shown.
3. Every floating dock without groups is removed, from `z_order` too. **A dock at an edge stays, even with no groups.**

### Moving docks, groups and panels

**`detach_group`** takes the group out as it is (panels, `active`, `collapsed`, `height`) and puts it into a new floating dock. **`detach_panel`** takes one panel out and puts it into a new group (`active` 0, not collapsed, `height` null) in a new floating dock. The new dock has the id `next_id`, `width` 220, `min_width` 150, is not collapsed, and lies at `x` and max(`y`, 0). It goes to the end of `floating` and of `z_order`. Then the source is tidied. This holds also for the last group of a floating dock: the old dock goes, a new one with a new id comes.

If `viewport_w` and `viewport_h` are both numbers, the new dock is then sent to an edge, if the given point is near one. The first that fits counts:

| `x` ≤ 20 | `x` ≥ `viewport_w` − 20 | `y` ≥ `viewport_h` − 20 |
|---|---|---|
| `left` | `right` | `bottom` |

There is no top edge.

**`snap_to_edge`** acts on floating docks only. The dock leaves `floating` and `z_order`. If a dock stands at that edge, the groups are added at its end and the rest of the floating dock (id, width) is gone; else the dock itself, with its id and width, is added to the end of `anchored`. **`redock`** is the same with the edge `right`.

*Example.* From the start, Color is detached at (5, 300) in a window of 1400 by 874: dock 1 at the `left`. The group `align boolean`, now number 1, is detached at (600, 870): dock 2 at the `bottom`. The group 0, `swatches brushes`, is detached at (600, −9): dock 3 floats at (600, 0). `redock` 3 puts that group at the end of dock 0, after `artboards layers symbols`. `next_id` is 4.

**`set_floating_position`** sets `x` and max(`y`, 0) of a floating dock; `x` has no bound. **`bring_to_front`** moves the id to the end of `z_order`, if it is in there.

**`clamp_floating_docks`**, for a window of W by H: for each floating dock x becomes max(min(x, W − 50), 50 − `width`) and y becomes max(min(y, H − 50), 0). If there are panes, for each of them x becomes min(max(x, 50 − `width`), W − 50) and y becomes min(max(y, 50 − `height`), H − 50). In a window under these measures the lower bound wins for docks and the upper one for panes. `viewport_width` and the snaps stay.

**`move_panel_to_group`** takes a panel out of one group and puts it into another, in the same or another dock, at the place `to_index`; an index beyond the end, a missing one, or one that is no whole number from 0 up means the end. It becomes the active panel there; `collapsed` of either group stays. Then the source dock is tidied, so both group numbers of the request are those before it. If the two groups are the same, nothing happens.

**`reorder_panel`** takes the panel `from` out of its group and puts it back at `to`, counted without it, at most at the end. It becomes active, also when `from` and `to` are equal.

**`set_active_panel`** sets `active`, and does not open a collapsed group. **`toggle_group_collapsed`** turns `collapsed` of the group over.

### Closing and showing panels

**`close_panel`** takes the panel out, adds its name to the end of `hidden_panels` if it is not there, notes the dock id and the group number it stood in, and tidies.

This **note of the last place** is no field of the arrangement as data (DATA.md): an arrangement read from there starts without notes, and they last from one operation to the next. A panel has at most one note, that of its last closing; showing it again uses it up. The note is not mended when groups move.

**`show_panel`**:

1. If the panel stands somewhere, it becomes the active one of its group and the group is opened. A collapsed dock, or a hidden pane, stays so.
2. Else its name leaves `hidden_panels`, and it is added **at the end of the group in the note** if that dock and group number exist; else at the end of the **first** group of the main dock; if that dock has no groups, a new group is made. It becomes active. Here the group is not opened if it is collapsed. If there is no dock at any edge, the panel stands nowhere.

*Example.* From the start, `close_panel` with dock 0, group 1, panel 0 closes Align, the same again closes Boolean, and the second group is gone. `show_panel` `boolean`: the note says dock 0, group 1, and that is now `character paragraph`. The result is `[character, paragraph, boolean]` with `active` 2, and `hidden_panels` is `[align]`.

**`toggle_panel`**, the operation of the Window menu, goes by whether the panel is **on the screen**: it is the active panel of a group that is not collapsed, in a dock that is not collapsed, and, for a dock at any edge, the pane `dock` is not hidden.

- **On the screen:** it is closed, as `close_panel` does.
- **It stands somewhere, but is not on the screen:** it is raised where it stands: made active, its group and its dock opened. If its dock is at an edge, the pane `dock` is shown as by `show_pane`.
- **It stands nowhere:** its name leaves `hidden_panels` and its note is dropped; the pane `dock` is shown; the main dock is opened, its **last** group is opened, and the panel is added at the end of that group and made active. If the main dock has no groups, it gets a new one.

The check marks of the panels in the Window menu say the same: on the screen or not; those of Toolbar and Panels say whether the pane is not hidden.

So a panel comes back at another place than with `show_panel`. *Example:* from the start, `toggle_panel` `color` twice moves Color out of the first group to the end of the last, `[artboards, layers, symbols, color]` with `active` 3.

In jas `show_panel` is used only by a double click on a tool's button whose options are a panel (see TOOLS.md).

### Collapsing a dock

**`set_dock_collapsed`** sets `collapsed` of the dock at `edge`; `value` must be a bool. **`toggle_dock_collapsed`** turns it over (a bool `value`, if given, is set instead). The width of the pane `dock` does not change. No dock at that edge: nothing.

### Panes

**`hide_pane`** adds the kind to the end of `hidden_panes`, if it is not in there. Hiding the canvas also sets `canvas_maximized` to false. The place and the size of the pane stay, and the neighbours do not grow.

**`show_pane`** removes the kind from `hidden_panes` and moves the pane to the end of the panes' `z_order`, even if it was not hidden. **`toggle_pane`** shows a hidden pane and hides a shown one.

**`set_pane_position`** sets `x` and `y` without any bound, and removes every snap in which the pane stands, on either side. For an unknown pane this removes the snaps with that number, if there are any.

**`resize_pane`** sets the width to max(`width`, `min_width`), for the kind `dock` then to at most 500, and the height to max(`height`, `min_height`). A missing `height` keeps the pane's height, before that bound. The pane may be named by `kind` instead of `pane_id`; with neither, or with a `pane_id` that is no whole number from 0 up, nothing happens. x, y and the snaps stay. The width of a toolbar can be set to more than 72 by this operation.

**`bring_pane_to_front`** moves the id to the end of `z_order`, if it is in there.

**`set_canvas_maximized`** sets the field; `value` must be a bool. **`toggle_canvas_maximized`** turns it over. No other field changes.

**`tile_panes`** lays all panes side by side:

1. `canvas_maximized` becomes false and `hidden_panes` empty: hidden panes come back.
2. The panes are ordered by x; where x is equal, the one with the greater y comes first; where both are equal, the order of `panes` holds.
3. A pane with `fixed_width` or with a `collapsed_width` keeps its width. The others (the canvas) share evenly what is left of `viewport_width`, but each gets at least the greatest `min_width` among them; then the row runs over the window's right edge.
4. From x = 0 on each is set at the end of the one before, at y = 0, with the height `viewport_height` (even under `min_height`).
5. `snaps` is written anew. For each pane in this order: `left` to the window (only the first), `right` to the window (only the last), `top` to the window, `bottom` to the window, `right` to the `left` of the next (all but the last).

The lists `panes` and `z_order` keep their order. *Example:* from the start with W = 1400, H = 874, the dock pane is moved to (0, 10) and the panes are tiled. The dock pane is first (0, equal x and greater y), then the toolbar at 240, then the canvas at 312, 1088 wide.

The menu item Tile does the same, except that a collapsed dock at the right makes the pane `dock` 36 wide. The pane keeps these 36 when the dock is opened again, until it is dragged wider, the window changes its size, or Reset to Default is chosen. (The operation takes `override_pane_id` and `override_width` for this; both must be given.)

## The window on the screen

### Panes

The panes lie at their places over the pane area, stacked by `z_order`. A press in a pane brings it to the front, except a press on the title bar of the toolbar, the canvas or the dock. A press in the toolbar or in the canvas also closes an open menu.

Each pane has a border of 1 px and, at the top, a **title bar** 20 px high, by which it is dragged:

| Pane | Title bar | Below it |
|---|---|---|
| `toolbar` | × at the right hides the pane | the content of `toolbar_pane` in `layout.yaml`: `tool_grid`, then the fill and stroke widget |
| `canvas` | empty; a double click maximises | the document tabs, then the canvas |
| `dock` | a chevron (» open, « collapsed) that collapses or opens the dock, and × that hides the pane | the groups of the dock at the right, in a column that scrolls up and down; the room of the scroll bar is always kept free |

Chevron and × act on the press. A hidden pane comes back by the Window menu (Toolbar, Panels). **The canvas is always drawn:** `hidden_panes` can name it, but the app has no button and no menu item for that. The YAML's buttons `maximize_btn` and `canvas_close_btn` are not there, and the title bars have no labels.

**A collapsed dock pane** is drawn 36 px wide, its right side where the pane's right side is; the canvas does not take the freed room.

**A maximised canvas** covers the whole pane area, as the hindmost, without border and title bar. The toolbar and the dock float over it if they are not hidden. A button `⬜ Restore` in its upper right corner ends this. The actions `maximize_canvas`, `restore_canvas`, `collapse_dock`, `expand_dock` and `toggle_dock_collapse` of the YAML change nothing in the arrangement; `toggle_canvas_maximize`, `toggle_pane` and `toggle_panel` do what their operations say. `tile_panes`, `close_panel` and `show_panel`, called as actions, do nothing.

### Docks and groups

A **group** is a row of tabs and under it the body of the active panel. The row has, from the left: a grip, the tabs, and at the right end a chevron (» open, « collapsed) and the button ≡ of the panel's menu, which is missing while the group is collapsed. The row is at least 24 px high and never scrolls or wraps: when it is too narrow the tabs shrink and their labels are cut with an ellipsis, while grip, chevron, ≡ and the × of each tab stay whole.

- **A tab** shows the panel's `summary` as its label and a ×. The active one is bold and lighter. A click makes the panel active; × closes the panel (`close_panel`). Tabs can be reached with the Tab key, and Enter or Space clicks them; to a screen reader each is a button with the label as its name.
- **The chevron** collapses or opens the group. A click on a tab of a collapsed group makes it active and does not open the group.
- **≡** opens on the press the menu of the active panel (see APP.md). Its last item closes the panel.

A **collapsed dock** at an edge shows one square of 28 px for each panel, group after group, with the first letter of the label and the whole label as a tip. A click opens the dock and makes that panel active.

When the Window menu brings a panel on the screen, the dock's column scrolls by the least amount that shows the whole group; if the group is taller than the column, its top is brought to the column's top. If it can be seen already, nothing scrolls.

**DOM ids.** The pane area has the id `jas-pane-area`, a group `dock_group_<dock id>_<group number>`, and the two docks below have `jas-edge-dock-left` and `jas-edge-dock-bottom`. Those of a panel's body, tab, menu button and menu are in APP.md, *Names in the page*.

### Docks at the left and at the bottom

The dock at the right is drawn in its pane. The two others have no pane; they are **cut from the canvas pane**, and no pane, snap or toolbar changes for them. A dock without groups takes no room.

- The thickness of a dock, t, is 36 if it is collapsed, else max(min(`width`, 500), `min_width`). For the bottom dock this is its height.
- With the canvas pane at (x, y), w by h, the **left** dock lies at (x, y), t_L wide, h high.
- The **bottom** dock begins at the right of the left one, at (x + t_L, y + h − t_B), and is max(w − t_L, 0) wide and t_B high. The corner belongs to the left dock.
- The canvas gets what remains: at (x + t_L, y), max(w − t_L, 0) wide and max(h − t_B, 0) high. t_L or t_B is 0 where there is no dock.
- If the canvas is maximised, the docks are cut from the whole pane area in the same way, but the canvas keeps all of it and lies under them.

*Example.* A canvas pane at (72, 0), 1088 by 874, and docks of the width 220 at the left and the bottom: left (72, 0) 220 by 874; bottom (292, 654) 868 by 220; canvas (292, 0) 868 by 654.

The left dock stacks its groups and scrolls. The bottom dock sets them side by side in equal shares, each scrolling by itself. Neither has a title bar, a divider or a button to collapse it; their groups leave by dragging. They lie over the panes and under the floating docks.

### Floating docks

A floating dock lies at its `x`, `y`, `width` wide and as high as its groups, over everything but the menus and dialogs, in the order of its `z_order`. A press in it brings it to the front, a press on its title bar does not. The title bar is 20 px high and empty. Dragging it moves the dock (`set_floating_position`); a double click on it sends the dock to the right edge (`redock`). A floating dock cannot be resized or collapsed as a whole.

## Dragging

### A pane by its title bar

At each movement the pane is set so that the point that was taken stays under the pointer (`set_pane_position`, so its snaps are gone). Then jas looks which edges are **at most 20 px** from something:

1. from the window's edges, asked in the order left, right, top, bottom, each with the pane's edge of the same name;
2. from each other pane, in the order of `panes` and hidden ones too: the pane's left with the other's right, its right with the other's left, its top with the other's bottom, its bottom with the other's top; only if the two panes overlap in the other direction by more than nothing.

Each find is a snap, and **the pane is moved, never resized**, so that the edges meet: each in turn, so that a later one overrides an earlier one in the same direction. A blue line of 4 px marks every snapped edge. When the button is let go, the snaps that were found are added at the end of `snaps`. (`theme.yaml` says 6 px for the distance; the app takes 20.)

*Example:* the canvas is dragged so that its left edge would be at 85, with the toolbar at 0 and 72 wide: it goes to 72, and `0 right → 1 left` is among the snaps noted.

A collapsed dock pane is taken by the left edge that is drawn, but `x` is the open pane's; with the first movement it jumps to the right by its width less 36.

### Dragging a divider

Where a snap joins two panes side by side and their edges are at most 1 px apart, a handle 6 px wide lies on the common edge, as long as the two run beside each other. Let A be the left and B the right one, and d the way of the pointer since the last movement, right being positive.

- d is at most B's `width` − `min_width`, or 0 if B has a fixed width; and at most 500 − A's width if A is a dock pane.
- −d is at most A's `width` − `min_width`, or 0 if A has a fixed width; and at most 500 − B's width if B is a dock pane.
- Neither bound is below 0.
- A's width grows by d and B's x grows and width shrinks by d; a pane with fixed width keeps its width and place.
- Then every pane whose `left` is snapped to B's `right` is set there again.

The way beyond a limit is not remembered: when the pointer turns back, the divider moves at once. *Example:* from the start with W = 1400, the divider between canvas and dock dragged by −50 gives a canvas of 1038, and the dock pane at 1110, 290 wide. The divider at the toolbar can only be dragged to the right: the canvas becomes narrower, and a gap is left beside the toolbar.

Two panes one above the other have the same handle on the common horizontal edge, with heights, `min_height` and no greatest height.

### A pane by its edge

The canvas has a strip of 4 px inside its left and its right edge, the dock pane one inside its left edge. Dividers lie over them. The canvas's strips lie over the drawing too: a press within 4 px of the canvas's left or right side takes the pane's edge, and the tool gets nothing of it. Dragging the right one sets the width as `resize_pane` does. Dragging a left one keeps the right side in place and moves the left one, the width being at least `min_width`; here even the dock may grow beyond 500. The snaps stay, and the neighbours do not move. The heights cannot be dragged, nor the toolbar's width.

### Tabs and groups

A tab is dragged to move its panel, the grip to move its group. Where it lands depends on the pointer:

| Pointer over | A panel | A group |
|---|---|---|
| a tab: its left half means before it, from the middle on after it | goes there among the tabs and becomes active | as for the rest of the row |
| the rest of a row of tabs | goes to the end of the tabs | goes to that dock and takes the number the group under the pointer had: it lands above that group, but below it if it came from above in the same dock |
| a group's body: upper half means above the group, from the middle on below it | becomes a new group there (`active` 0, not collapsed) | goes there |
| anything else, 20 px or nearer to the window's left, right or bottom edge | its own dock, joined to that edge | the same |
| anything else | a new floating dock with its top left corner at the pointer | the same |

- **The half is measured on the whole tab, or on the whole group with its row.** Within one group, or one dock, the place means the gap between the tabs or groups as they are drawn, so the thing dragged lands at that gap.
- The edge is measured in the window, menu bar and all, in the order left, right, bottom. While the pointer is there, a line of 4 px shows on that edge. A pointer over a group's body that is also that near to the window's edge, as at the right side of the right dock, hits neither: the drop does nothing. Over a row of tabs the row counts.
- The empty room under the last group of a dock counts as "anything else": the panel floats. (The YAML says it makes a new group.)
- A drag that ends without a drop, with Escape for one, counts as let go at the last place of the pointer, and the panel floats there.
- A panel let go over its own tab stays; a group over its own body stays.
- All this ends with the tidying above.

While dragging, a blue bar of 3 px shows the place: on the left side of the tab before which the panel will go, or on the right side of the last; on the top edge of the group, or the bottom edge of the last. A dragged group is darkened.

## When the window changes its size

When the pane area goes from W, H (`viewport_width`, `viewport_height`) to W′, H′:

1. For every pane x and width are multiplied by W′ / W, y and height by H′ / H. A pane with fixed width keeps its width. The least sizes hold, and the 500 of the dock pane. If either old size was 0 or less, this step is left out.
2. The new size is written into `viewport_width` and `viewport_height`.
3. The panes and the floating docks are clamped as by `clamp_floating_docks`.

The snaps are not asked. *Example:* from 1400 to 1600 wide, the canvas comes to x = 82.285714 and is 1243.428571 wide, the dock pane to 1325.714286 and is 274.285714 wide; the toolbar is still 72 wide, so a gap of 10.285714 opens. Tile closes it.

The same is done once at the start, if the arrangement was stored for a size that differs by more than half a pixel in either direction.

## Saved workspaces

There is one arrangement in use, the **working copy**, always named `Workspace`. Beside it there are **saved workspaces** with names, and the name of the **active** one, which is what the working copy was last taken from or saved as. The browser's storage of the site holds:

| Key | What |
|---|---|
| `jas_app_config` | `{"active_layout": name, "saved_layouts": [names]}`, plainly `Default` and `["Default"]` |
| `jas_layout:Workspace` | the working copy |
| `jas_layout:<name>` | a saved workspace |

An arrangement is stored whole: all fields above, the notes of the last places, and the two Boolean options (see EFFECTS.md). What an older jas stored beside them (a precision, two settings of Simplify) is passed over. A stored one that cannot be read, or whose `version` is not 3, counts as not there.

**At the start** the working copy is read. If it is not there, the active workspace is copied; if that is not there either, it is the start arrangement. The list starts with `Default` although nothing is stored under that name; choosing it then gives the start arrangement.

**The Workspace submenu** (Window menu) lists the saved names in the order in which they were first saved, with a check mark at the active one. `Workspace` is never listed, and if it is the active name, nothing is checked. `Default` is a name like any other. Under the list stand:

- **Save As…** opens the dialog `workspace_save_as`. The name is taken without the spaces around it; an empty one, or `workspace` in any letter case, does nothing. The working copy is stored under that name, over an older one with exactly that name; a new name goes to the end of the list. The name becomes the active one. A person goes on with the working copy: later changes do not touch the saved one.
- **Reset to Default** makes the start arrangement the working copy, with the appearance `dark_gray` and new panes, and `Workspace` the active name. The saved workspaces stay.
- **Revert to Saved** takes the active workspace anew and drops all changes since. It cannot be used while the active name is `Workspace`.

**Choosing a name** makes a copy of that workspace the working copy and the name the active one. Changes that were not saved under a name are lost. The appearance comes with it. If nothing is stored under the name, it is the start arrangement. The panes come with the size of the window for which they were saved, and are fitted at the next change of the window's size.

There is no way to delete or rename a workspace. The actions `reset_workspace`, `revert_workspace`, `switch_workspace` and `delete_workspace` of the YAML do nothing when they are called by name; the submenu does the work by itself.

**When the working copy is stored:** after every act that changes docks, groups, panels or the appearance, or that sets a Boolean option; at every change of the window's size; and with each command of the submenu. A change of the panes alone (moved, resized, hidden, shown, tiled, maximised, brought to the front) is not stored by itself; it is stored with the next of those, and lost if the page is closed before. The documents are stored apart from this (see APP.md).

## Appearances

An appearance is a set of colours. Its colours are those of `base` in `theme.yaml` with those of `workspace/appearances/<name>.json` laid over them; an unknown name gives the base alone. It colours the window, the panels, the menus and the dialogs, never the drawing. The YAML reads it as `theme.colors`.

**The Appearance submenu** lists, by their `label`, `dark_gray`, `medium_gray`, `light_gray` in this order, then any others by name. The one in use has the check mark; if none is given (null), `dark_gray` counts. An empty name checks nothing. A click takes the appearance at once and stores it in the working copy; a saved workspace holds the appearance with which it was saved. The submenu has no Save As…, though the YAML names one, and there is no way to make an appearance of one's own. The action `switch_appearance` does nothing by itself.

The colours in the arrangement of the window:

| Part | Colour of `theme.colors` |
|---|---|
| the panes, the docks, the bodies of the panels | `pane_bg` |
| the ground behind the panes, title bars, rows of tabs | `pane_bg_dark` |
| all borders | `border` |
| the active tab and the squares of a collapsed dock; the other tabs | `tab_active`; `tab_inactive` |
| labels of tabs | `text` |
| × of a tab; grip; chevrons, ≡ and × of a pane | `text_body`; `text_hint`; `text_button` |
| the bars that show a drop | `accent` |

The line at the window's edge while something is dragged is `#4a90d9`, the lines of snapped panes are `rgba(50,120,220,0.8)`, in every appearance.
