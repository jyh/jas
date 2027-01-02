# WORKSPACE.yaml Schema

> **History.** What jas does is now written in [specification/SCHEMA.md](specification/SCHEMA.md), [specification/EFFECTS.md](specification/EFFECTS.md) and [specification/WIDGET_EVENTS.md](specification/WIDGET_EVENTS.md). Where they disagree with this page, they are right.

A generic, app-agnostic schema for declaratively describing the complete UI of a
desktop-style application: layout, visual presentation, behavior, menus, dialogs,
keyboard shortcuts, and reactive state. Designed to be rendered by a generic web
app using Bootstrap for layout and JavaScript for interaction.

## Design Principles

- **Bootstrap-native layout** — `container`, `row`, `col`, and `grid` at every
  level, mapping directly to Bootstrap's grid system.
- **Separation of concerns** — each element has distinct `style` (visual),
  `behavior` (events/actions), and `bind` (reactive state) sections.
- **Action indirection** — behaviors reference named actions from a top-level
  `actions` catalog; no inline logic.
- **State-driven** — a `state` section declares reactive variables; elements
  bind to them via `bind` and `{{interpolation}}`.
- **Two description tiers** — `summary` (short label for wireframe display) and
  `description` (full English for inspection popups).
- **Extensible** — unknown element types are treated as opaque widgets, rendered
  as labeled rectangles in wireframe mode.

---

## Top-Level Structure

```yaml
version: <integer>

app:              <app_spec>
theme:            <theme_spec>
icons:            <map: name → icon_def>
state:            <map: name → state_var>
runtime_contexts: <map: name → context_def>
actions:          <map: name → action_def>
shortcuts:        <list of shortcut>
menubar:          <list of menu>
layout:           <element>
dialogs:          <map: name → dialog>
default_layouts:  <map: name → layout_data>
```

All top-level keys are required except `icons`, `runtime_contexts`,
`dialogs`, and `default_layouts` (optional).

---

## Primitive Types

| Type | Format |
|---|---|
| `color_value` | `"#rrggbb"`, `"#rrggbbaa"`, `"rgba(r,g,b,a)"`, or `"transparent"` |
| `font_spec` | `{ family: <string>, size: <number>, weight?: <string> }` |
| `expression` | Expression string evaluated per the Expression Language (see below) |
| `text` | String with embedded `{{expr}}` regions (see Expression Language, Text Context) |

---

## `app` — Application Metadata

```yaml
app:
  name: <string>
  description: <string>
  window:
    width: <number>
    height: <number>
    min_width: <number>          # optional
    min_height: <number>         # optional
```

---

## `theme` — Visual Theme

Defines named tokens referenced by elements via `{{theme.*}}` interpolation.

```yaml
theme:
  colors: <map: name → color_value>
  fonts:  <map: name → font_spec>
  sizes:  <map: name → number>
```

Example:

```yaml
theme:
  colors:
    window_bg:  "#2e2e2e"
    pane_bg:    "#3c3c3c"
    border:     "#555555"
    text:       "#cccccc"
  fonts:
    default:    { family: "sans-serif", size: 12 }
    title:      { family: "sans-serif", size: 11, weight: "bold" }
  sizes:
    title_bar_height: 20
    border_handle:    6
```

---

## `icons` — Icon Definitions

Defines named icons as inline SVG. Elements reference icons by name via the
`icon` property. The renderer outputs the SVG inline, allowing CSS to control
color and size.

```yaml
icons:
  <name>:
    viewbox: <string>            # SVG viewBox, e.g. "0 0 256 256"
    svg: <string>                # SVG content (everything inside the <svg> tag)
```

The `svg` field contains the raw SVG elements (`<path>`, `<rect>`, `<line>`,
`<polygon>`, etc.) as a string. The renderer wraps them in an `<svg>` tag with
the specified `viewbox` and sizes the icon to fit the element.

Icon colors in the SVG should use `currentColor` or be defined relative to the
theme so the renderer can adapt them. Alternatively, icons may use fixed colors
matching the app's dark theme (e.g. `#cccccc` for strokes on dark backgrounds).

Example:

```yaml
icons:
  line:
    viewbox: "0 0 256 256"
    svg: '<line x1="30.79" y1="232.04" x2="231.78" y2="31.05"
           fill="none" stroke="currentColor" stroke-width="8"/>'

  rect:
    viewbox: "0 0 256 256"
    svg: '<rect x="23.33" y="58.26" width="212.06" height="139.47"
           fill="gray" stroke="currentColor" stroke-width="8"/>'
```

---

## `state` — Reactive State Variables

Declares named variables that drive the UI. Elements bind to these; the renderer
keeps the DOM in sync when values change.

```yaml
state:
  <name>:
    type: enum | color | number | bool | string
    values: [...]                # required when type=enum
    default: <value>
    nullable: <bool>             # optional, default false
    description: <string>
```

Example:

```yaml
state:
  active_tool:
    type: enum
    values: [selection, pen, rect, line]
    default: selection
    description: "Currently selected drawing tool"

  fill_color:
    type: color
    default: "#ffffff"
    nullable: true
    description: "Active fill color (null = no fill)"
```

---

## `actions` — Action Catalog

Every triggerable operation is defined here by name. Behaviors, menus, and
shortcuts reference actions by id. Each action has an `effects` list that
describes exactly what the action does — state mutations, visual changes,
dialog control, etc. — in a form the renderer can execute directly.

```yaml
actions:
  <name>:
    description: <string>
    category: <string>           # optional grouping tag
    tier: <integer>              # optional; 1=layout, 2=interaction, 3=domain
    params:                      # optional
      <param_name>:
        type: enum | string | number | bool | state_ref
        values: [...]            # when type=enum
        ref: <string>            # when type=state_ref
    enabled_when: <expression> # optional boolean expression
    effects: <list of effect>    # optional; what the action does (see Effects)
```

The `tier` field indicates implementation complexity for the renderer:

| Tier | Scope | Example |
|---|---|---|
| 1 | Layout only — pure HTML/CSS | Show/hide a pane |
| 2 | Interaction — requires JS event handling | Tool selection, drag-and-drop |
| 3 | Domain logic — out of scope for generic renderer | SVG rendering, undo/redo |

Example:

```yaml
actions:
  select_tool:
    description: "Switch the active tool"
    category: tool
    params:
      tool: { type: state_ref, ref: "active_tool" }
    effects:
      - set: { active_tool: "{{param.tool}}" }

  swap_fill_stroke:
    description: "Swap fill and stroke colors"
    category: fill_stroke
    effects:
      - swap: [fill_color, stroke_color]

  toggle_pane:
    description: "Show or hide a pane"
    category: window
    params:
      pane: { type: enum, values: [toolbar, canvas, dock] }
    effects:
      - toggle: "{{param.pane}}_visible"

  revert:
    description: "Reload document from disk"
    category: file
    enabled_when: "model.is_modified and model.has_filename"
    effects:
      - dispatch: reload_from_disk
```

---

## `effect` — Executable Operations

Effects describe what an action does. They are executed in order. Each effect
is a single-key map where the key is the operation type.

### State Mutations

```yaml
# Set one or more state variables
- set: { <key>: <value>, ... }

# Toggle a boolean state variable
- toggle: <state_key>

# Swap the values of two state variables
- swap: [<state_key_a>, <state_key_b>]

# Increment / decrement a numeric state variable
- increment: { key: <state_key>, by: <number> }
- decrement: { key: <state_key>, by: <number> }

# Reset state variables to their declared defaults
- reset: [<state_key>, ...]
```

### Conditional Logic

```yaml
# Execute effects conditionally
- if:
    condition: <expression>      # boolean expression
    then: <list of effect>         # executed when true
    else: <list of effect>         # optional; executed when false
```

### Names for a while

```yaml
# for all effects that come after it in the same list
- let: { <name>: <expression>, ... }

# with `in`: for these effects alone
- let: { <name>: <expression>, ... }
  in: <list of effect>
```

Without `in` the names hold for the REST of the list in which the `let` stands
(PHASE3.md, *Binding rules*).

### Element Manipulation

```yaml
# Show / hide an element by id
- show: <element_id>
- hide: <element_id>

# Add / remove a CSS class on an element
- add_class: { target: <element_id>, class: <string> }
- remove_class: { target: <element_id>, class: <string> }

# Set a CSS property on an element
- set_style: { target: <element_id>, <property>: <value>, ... }

# Set focus to an element
- focus: <element_id>

# Scroll an element into view
- scroll_to: <element_id>
```

### Dynamic Element Creation

```yaml
# Create a new child element inside a container
- create_child:
    parent: <element_id>            # container to append to
    props:                           # optional; template variables
      <name>: <expression>         #   resolved once at creation time
    element: <element>              # full element spec to create
    
# Remove a child element by id
- remove_child: <element_id>
```

**Template resolution in `create_child`:** The `props` map is evaluated once
from the current state at creation time, producing literal values. Then every
`{{prop.<name>}}` reference in the element tree (including nested children) is
replaced with the corresponding literal. After prop substitution, the element
is instantiated normally — `id` becomes a fixed string, `bind` expressions
remain reactive, and `behavior` effects are evaluated at event time.

This separation allows dynamic elements to capture values at creation time
(via `{{prop.*}}`) while keeping state bindings reactive (via `{{state.*}}`).

Example — creating a tab that remembers its index:

```yaml
- create_child:
    parent: tab_bar
    props:
      index: "{{state.tab_count}}"
    element:
      id: "tab_{{prop.index}}"
      bind:
        active: "{{state.active_tab}} == {{prop.index}}"
      behavior:
        - event: click
          effects:
            - set: { active_tab: "{{prop.index}}" }
```

After creation with `tab_count == 2`, the element becomes:

```yaml
id: "tab_2"                          # fixed string
bind:
  active: "{{state.active_tab}} == 2" # reactive — updates when active_tab changes
behavior:
  - event: click
    effects:
      - set: { active_tab: 2 }       # always sets to 2
```

### Layout Operations

```yaml
# Tile panes in a horizontal row filling the viewport.
# Panes with fixed_width keep their width. Panes with collapsed_width
# keep their current width. Flex panes split the remaining space equally
# (respecting min_width). All panes are full viewport height. Hidden
# panes are made visible. Panes are sorted left-to-right by current x.
- tile: { container: <element_id> }

# Reset all pane positions/sizes to their default_position values
# and restore all layout_state variables to their defaults
- reset_layout: { container: <element_id> }

# Save current pane layout to browser storage under a name
# read from a text input element
- save_layout: { container: <element_id>, name_input: <element_id> }

# Load a named layout from browser storage
- load_layout: { container: <element_id>, name: <string> }

# Reload the currently active saved layout
- revert_layout: { container: <element_id> }

# Delete a named layout from browser storage
- delete_layout: { name: <string> }

# Maximize a pane to fill its parent container
- maximize: { target: <element_id> }

# Restore a previously maximized pane
- restore: { target: <element_id> }
```

### Dock Operations

```yaml
# Detach a panel group from a dock_view, creating a new floating pane
# containing a dock_view with that group. The new pane is positioned at
# (x, y) and participates in the pane system (drag, resize, snap).
- detach_group:
    source: <dock_view_id>         # dock_view element to detach from
    group: <integer>               # index of the group to detach
    x: <number>                    # x position for the new floating pane
    y: <number>                    # y position for the new floating pane

# Merge all groups from a floating dock pane back into an anchored dock.
# The groups are appended to the target dock_view. The floating pane is
# removed from the pane system.
- redock:
    source: <dock_view_id>         # floating dock's dock_view
    target: <dock_view_id>         # anchored dock's dock_view

# Move a panel from its current group to a different group. If the source
# group becomes empty, it is removed. If the target group index equals
# the number of groups, a new group is created.
- move_panel:
    panel: <panel_name>            # panel to move (e.g. "color")
    target: <dock_view_id>         # target dock_view
    group: <integer>               # target group index
    index: <integer>               # position within the target group

# Reorder a panel within its group (swap positions).
- reorder_panel:
    dock: <dock_view_id>           # dock_view containing the group
    group: <integer>               # group index
    from: <integer>                # current panel position
    to: <integer>                  # new panel position

# Move an entire group from one dock to another.
- move_group:
    source: <dock_view_id>         # source dock_view
    group: <integer>               # group index in source
    target: <dock_view_id>         # target dock_view
    position: <integer>            # insertion index in target

# Close (hide) a panel. Removes it from its group. If the group becomes
# empty, the group is removed. The panel can be shown again via the
# Window menu's panel toggle.
- close_panel:
    panel: <panel_name>            # panel to close

# Show a hidden panel. Adds it to the last group of the anchored dock.
- show_panel:
    panel: <panel_name>            # panel to show
    target: <dock_view_id>         # dock_view to add it to
```

### Dialog Control

```yaml
# Open a dialog by id, passing parameters
- open_dialog: { id: <dialog_id>, params: { ... } }

# Open it OVER the open dialog (nested), returning a value to its field:
# result_to is an expression evaluated in the opener's scope; when it is
# "dialog.<field>" and a dialog is open, the new dialog is pushed over it
- open_dialog: { id: <dialog_id>, params: { ... }, result_to: <expr> }

# Open it OVER the open dialog (nested) with no result: a close or Cancel
# returns to the parent unchanged
- open_dialog: { id: <dialog_id>, params: { ... }, nested: true }

# Close the current dialog (or a specific one)
- close_dialog: <dialog_id>       # optional; omit to close topmost

# Close it, returning a value (evaluated in the closing dialog) to the
# parent field its opener named
- close_dialog: { result: <expr> }
```

### Action Chaining

```yaml
# Dispatch another action (for composition)
- dispatch: <action_id>
- dispatch: { action: <action_id>, params: { ... } }
```

### Visual Feedback

```yaml
# Set the cursor on an element (or globally)
- cursor: <cursor_type>           # pointer, grab, grabbing, crosshair, etc.
- cursor: { target: <element_id>, type: <cursor_type> }

# Flash/highlight an element briefly
- flash: <element_id>

# Show a tooltip or status message
- status: <string>
```

### Timer Control

```yaml
# Start a named timer (for long-press, auto-save, etc.)
- start_timer:
    id: <string>
    delay_ms: <number>
    effects: <list of effect>      # executed when timer fires

# Cancel a named timer
- cancel_timer: <string>
```

### Logging

```yaml
# Log a message to the console (useful for tier 3 placeholders)
- log: <string>
```

### Example: Complete action with conditional effects

```yaml
actions:
  close_tab:
    description: "Close a document tab"
    category: tab
    params:
      index: { type: number }
    effects:
      - if:
          condition: "model.is_modified"
          then:
            - open_dialog:
                id: save_changes_tab
                params: { filename: "{{model.filename}}" }
          else:
            - dispatch: { action: remove_tab, params: { index: "{{param.index}}" } }

  reset_fill_stroke:
    description: "Reset to default white fill and 1pt black stroke"
    category: fill_stroke
    effects:
      - set: { fill_color: "#ffffff", stroke_color: "#000000", stroke_width: 1.0, fill_on_top: true }
```

---

## `shortcuts` — Keyboard Bindings

```yaml
shortcuts:
  - key: <string>                # e.g. "Ctrl+N", "Shift+X", "V"
    action: <action_id>
    params: { ... }              # optional, matches action's params
```

Example:

```yaml
shortcuts:
  - { key: "Ctrl+N",   action: new_document }
  - { key: "V",        action: select_tool,       params: { tool: selection } }
  - { key: "Shift+X",  action: swap_fill_stroke }
```

---

## `menubar` — Menu Structure

### Menu

```yaml
menubar:
  - id: <string>
    label: <string>              # & marks mnemonic character
    items: <list of menu_item>
```

### Menu Item — one of three forms

**Action item:**

```yaml
- id: <string>
  label: <string>
  action: <action_id>
  params: { ... }                # optional
  shortcut: <string>             # optional display string
  enabled_when: <expression>   # optional
```

**Submenu:**

```yaml
- id: <string>
  label: <string>
  type: submenu
  dynamic: <bool>                # optional; items populated at runtime
  description: <string>          # optional
  items: <list of menu_item>
```

**Separator:**

```yaml
- separator
```

Example:

```yaml
menubar:
  - id: file_menu
    label: "&File"
    items:
      - { id: new,     label: "&New",        action: new_document,  shortcut: "Ctrl+N" }
      - { id: open,    label: "&Open...",     action: open_file,     shortcut: "Ctrl+O" }
      - separator
      - { id: quit,    label: "&Quit",        action: quit,          shortcut: "Ctrl+Q" }
```

---

## `element` — Core Layout Node

Every node in the layout tree is an element. The `type` field selects the kind.

```yaml
id: <string>                     # unique identifier
type: <element_type>             # see Element Types table
summary: <string>                # short label (wireframe display; a shell's accessible name)
description: <string>            # full English (inspection popup)
style: <style>                   # optional visual properties
behavior: <list of behavior>     # optional event handlers
bind: <map: prop → expression> # optional state bindings
children: <list of element>      # optional nested elements
tier: <integer>                  # optional implementation tier
```

### `include` — External Element Files

Anywhere an element appears in `children`, an `include` directive may be used
instead of an inline element definition. The included file contains a single
element spec (with `id`, `type`, etc.) and is loaded relative to the workspace
directory. Additional properties (`bind`, `style`, etc.) on the include entry
are merged onto the loaded element.

```yaml
children:
  - include: "panels/layers.yaml"
  - include: "panels/color.yaml"
    bind:
      visible: "{{state.color_visible}}"
```

All fields except `type` are optional, though `id` and `summary` are
recommended for every element.

A `summary` is also the element's accessible name where a shell gives one to
a screen reader. Inside a `foreach` row it may name the row's own loop
variable by a plain path (`"{{node.name_or_type}}"`, `"Select {{node.name_or_type}}"`):
the engine's panel plan resolves that per row, by the same rule as a templated
`id`. Any other template (an outer loop's variable, state, an expression, a
missing or empty value) is withheld from the plan and named there, so a shell
falls back knowingly instead of showing a raw template.

### Element Types

| Type | Purpose | Extra Properties |
|---|---|---|
| `pane_system` | Absolute-positioned draggable pane container | — |
| `pane` | Draggable, resizable pane | `default_position`, `title_bar`, `content`, `min_width`, `max_width`, `min_height` |
| `dock_view` | Panel group container with tab bars and collapse | `groups`, `collapsed_width` |
| `container` | Bootstrap container | `layout`: `column` or `row` |
| `row` | Bootstrap row | — |
| `col` | Bootstrap column | `col`: 1–12 or `auto` |
| `grid` | Fixed grid | `cols`, `rows` (optional), `gap` |
| `tabs` | Tabbed container; one child visible at a time | `active`: index or bind expression |
| `panel` | Named content region within tabs | `panel_kind`, `menu` |
| `button` | Clickable button | `label`, `action`, `params`, `variant`, `icon` |
| `icon_button` | Small icon button. With a `label` it draws the icon, then the label beside it, laid out by its `justify` and `gap` (the tool-alternates flyout's rows); without one it is icon-only, and `summary` is its tooltip | `icon`, `label`, `action`, `params` |
| `dropdown` | Button that opens a menu of items | `icon`, `label`, `items`: list of `{label, action, params}` |
| `toggle` | Toggle / checkbox | `label`, `bind` |
| `radio_group` | Mutually exclusive options | `options`: `[{id, label}]`, `bind` |
| `text` | Static or interpolated text | `content`: text string (with `{{expr}}`) |
| `text_input` | Text entry field | `placeholder`, `bind` |
| `number_input` | Numeric entry | `min`, `max`, `step`, `options`, `bind` |
| `length_input` | Unit-aware length entry (pt / px / mm / cm / in / pc) | `unit`, `min`, `max`, `precision`, `placeholder`, `nullable`, `options`, `bind`, `bind.automatic`. See `UNIT_INPUTS.md`. |
| `color_swatch` | Color display square. With a `click` in its `behavior` it is a button; see "A swatch that is pressed" below | `bind.color`, `bind.disabled`, `bind.selected_in`, `hollow`: bool |
| `gradient_tile` | Gradient preview tile (applies on click) | `bind.gradient`, `size`: `small`/`medium`/`large` |
| `gradient_slider` | 1-D color-stops editor (drag stops, add on bar-click, drag-off to delete, double-click opens color picker) | `bind.stops`, `bind.selected_stop_index`, `bind.selected_midpoint_index`, `bind.pale`: the stops are a proposal, drawn at half opacity |
| `slider` | Range slider | `min`, `max`, `step`, `bind` |
| `select` | Dropdown | `options`, `bind` |
| `canvas` | Freeform rendering surface | — |
| `placeholder` | Not-yet-implemented region, or a live Opacity preview tile when `preview` is `content` or `mask` | `preview` (optional: `content` \| `mask`), `bind.checked`, `bind.disabled` |
| `separator` | Visual divider line | `orientation`: `horizontal` or `vertical` |
| `spacer` | Flexible empty space | `size`: number (optional, else flex) |
| `image` | Static image | `src` |
| `tree_view` | Recursive data-driven tree with drag-and-drop | `bind.source`, `foreach` + `do` (or `row_template`), `context_menu`, `keyboard` |
| `element_preview` | Rasterized thumbnail of a document element | `bind.element_id` |
| `page_preview` | Picture of one sheet of the print job that a dialog's fields make, with ‹ `1 of 3` › under it | `bind.value`: the field with the sheet's number, from 1; `job`: the action whose `doc.set_*_field` effects say which field is which print setting; `style.width`, `style.height`: the picture's place |

Any string not in this table is treated as an **opaque custom widget** —
rendered as a labeled rectangle in wireframe mode.

### A swatch that is pressed

A `color_swatch` is a picture of a color until its `behavior` has a `click`.
With one it is a button, in every app: Tab stops on it, Space does what a click
does (so does Enter, except on the Mac, where a button's key is Space), a screen
reader calls it a button, and its `summary` is its name. The swatch in Artboard
Options, which opens the Color Picker, is one.

Two kinds of swatch with a `click` are not Tab stops:

- One whose `bind.disabled` is true. Nothing happens when it is pressed. It does
  not look different: an empty slot of the recent colors already shows that it is
  empty.
- One with `bind.selected_in`, which is one item of a list that can be selected
  (a swatch in a library). A stop for each would put hundreds in the round.

### `options` — the list a `select`, `combo_box`, `icon_select`, `number_input` or `length_input` offers

On a `combo_box`, `number_input` or `length_input` the list only proposes: it
stands beside the field, any text can be typed all the same, and a pick is
committed as if its `value` were typed. `bind.automatic`, an expression, is for
a `combo_box` or `length_input`: while it counts as true the field shows its
text in parentheses, and the parentheses are taken off again when it is
committed (`specification/WIDGET_EVENTS.md`).

`wrap: true` on a `combo_box` with both `min` and `max` makes a number beyond a
limit come in again from the other one instead of stopping there, as an angle
does (`specification/WIDGET_EVENTS.md`, *A number that goes round*).

`options` is either an expression (computed options, whose values are the
strings it yields) or a literal list. Each item of a literal list is exactly
one of:

| item | meaning |
|---|---|
| a map with a `value` | an option: `value` is what a pick writes; `label` is what a person reads (the value's text when absent); `glyph` is an `icon_select`'s collapsed face; `status` is advisory; `disabled: true`: it cannot be committed, and a `select` shows it grey |
| a bare number or string other than `separator` | an option whose value is the item itself, labelled by its own text |
| the bare string `separator` | a **divider between groups**, never a value: it is drawn as a rule, cannot be picked, and a commit of the text `separator` matches no option |
| a map with no `value` | nothing: it cannot be written, so it is not offered |

`separator` has the meaning it has in a menubar's `items`. An option whose
value is the string `separator` must be written as a map
(`{value: separator, label: …}`); the bare form is always the divider.

The rule is pinned for every reader by
`test_fixtures/algorithms/option_rows.json`: the rows a list reads as, and what
a commit of each text accepts.

---

## `pane` — Extra Properties

```yaml
default_position:
  x: <number>
  y: <number>
  width: <number>
  height: <number>

min_width: <number>              # optional
max_width: <number>              # optional
min_height: <number>             # optional
fixed_width: <bool>              # optional; pane cannot be resized horizontally
flex: <bool>                     # optional; pane expands to fill remaining space
collapsed_width: <number>        # optional; width when collapsed

layout_state: [<state_key>, ...] # optional; state variables saved/restored
                                 # with workspace layouts (see Saved Layouts)

title_bar:
  id: <string>                   # optional; enables behaviors on the title bar
  label: <string>
  draggable: <bool>
  behavior: <list of behavior>   # optional; e.g. double_click to maximize
  buttons: <list of icon_button> # optional extra title bar buttons

content: <element>               # the pane's body (single element tree)
```

---

## `grid` — Child Positioning

Children of a `grid` element specify their cell placement:

```yaml
grid:
  row: <integer>
  col: <integer>
  row_span: <integer>            # optional, default 1
  col_span: <integer>            # optional, default 1
```

---

## `tabs` — Tabbed Container

```yaml
type: tabs
active: <integer | expression> # index of the active tab, or bind expression
children:
  - <element>                    # each child is one tab's content
```

Each child should have a `summary` (used as the tab label).

---

## `panel_group` — Panel Group

A panel group is an ordered collection of panels displayed as a tabbed
container. One panel is active (visible) at a time. The group can be
collapsed to hide its body. Panel groups are the children of a `dock_view`.

```yaml
panel_group:
  panels: [<panel_name>, ...]    # ordered list of panel names
  active: <integer>              # index of the visible panel (default 0)
  collapsed: <bool>              # whether the group body is hidden (default false)
```

Panel names reference content defined in `workspace/panels/*.yaml`. The
renderer builds the tab bar, collapse chevron, and hamburger menu
automatically from the group definition.

---

## `dock_view` — Dock Container

A `dock_view` element renders a vertical stack of panel groups with tab
bars, collapse/expand chevrons, hamburger menus, and panel content bodies.
It also handles the collapsed icon strip when the dock is collapsed.

```yaml
type: dock_view
collapsed_width: <number>        # width when collapsed (default 36)
groups:
  - panels: [layers]
    active: 0
  - panels: [color, stroke, properties]
    active: 0
```

The `dock_view` renders automatically based on its `groups` list:

- **Expanded**: For each group, a header row with tab buttons (one per
  panel), a collapse chevron, and a hamburger menu. Below the header,
  the active panel's content (from `workspace/panels/*.yaml`). Groups
  are separated by horizontal dividers.
- **Collapsed**: A vertical icon strip showing one icon per panel. Click
  an icon to expand the dock and activate that panel.

### Drag-and-Drop Behavior

Panel tabs and panel groups support drag-and-drop:

- **Tab drag to another group's tab bar**: moves the panel into the
  target group at the indicated position.
- **Tab drag to empty area of a dock_view**: creates a new panel group
  containing that panel and inserts it at the indicated position
  (between existing groups or at the end).
- **Tab drag to empty space** (outside any dock): creates a new floating
  dock pane containing a single-panel group at the cursor position.
- **Group grip drag within dock**: reorders the group vertically.
- **Group grip drag to empty space**: detaches the group as a floating
  dock pane.

### Automatic Cleanup

- **Empty panel groups**: when the last panel is removed from a group
  (via drag, close, or move), the group is automatically removed from
  the dock.
- **Empty floating docks**: when the last group is removed from a
  floating dock pane, the pane is automatically removed from the pane
  system.

### Floating Dock Panes

A floating dock pane is a regular pane (draggable, resizable) whose
content is a `dock_view`. It is created dynamically by `detach_group`
or by dragging a panel/group to empty space. Floating docks:

- Are positioned absolutely in the pane system like any other pane.
- Have a title bar with "Panels" label; **double-click the title bar
  to redock** (merges all groups back into the anchored dock via
  `redock` effect).
- Participate in workspace save/load — their positions and dock model
  state are captured alongside anchored pane positions.

### Workspace Save/Load

When a workspace layout is saved, the saved data includes:

- Pane positions and sizes (all panes including floating docks)
- State variables (dock_collapsed, canvas_maximized, etc.)
- Dock model for each `dock_view` (groups list with panel names,
  active index, collapsed state)
- Floating dock list (dock_view groups, position, size)

When a layout is loaded, floating docks from the previous session are
removed and the saved floating docks are recreated.

### `panel_menu_item`

Each panel's hamburger menu contains items for closing the panel.

```yaml
- label: <string>
  action: <action_id>
  type: action | toggle | radio  # default: action
  group: <string>                # for radio items
  shortcut: <string>             # optional
```

---

## `tree_view` — Recursive Data-Driven Tree

A `tree_view` element renders a recursive tree of rows from a data source.
It supports drag-and-drop reordering, inline editing, keyboard navigation,
multi-selection, and context menus.

```yaml
type: tree_view
bind:
  source: <expression>             # tree data structure to render
  panel_selection: <expression>    # list of selected element IDs
  element_selection: <expression>  # document-level selection
  search_query: <expression>       # filter string
  type_filter: <expression>        # active type filter list
  isolation_root: <expression>     # root container ID for isolation mode
  collapsed_paths: <expression>    # list of the collapsed containers' paths
  renaming_element: <expression>   # path of the element being renamed, or null
  drag_active: <expression>        # whether a drag is in progress
foreach: {source: <expression>, as: node}  # the rows: tree_visible_rows(...) (see below)
do: <element>                      # per-row element spec (see node.* below)
row_template: <element>            # the older name for `do`; read only by jas_flask
behavior: <list of behavior>       # row-level events
context_menu: <list of menu_item>  # right-click menu
keyboard: <list of key_binding>    # keyboard shortcuts when focused
```

### `node.*` — Row Template Scope Variables

A `tree_view` that declares `foreach` + `do` is laid out by the panel plan as
that foreach's expansion: one `do` per row of
`tree_visible_rows(rows, collapsed, panel_selection, renaming)`, which hides
the rows under a collapsed container and marks `collapsed`, `panel_selected`
and `renaming` (paths; `test_fixtures/layers/element_tree.json`).

A row's `collapsed` is true only if the row is a container (`is_container`: a
layer or a group, an empty one too) and its path is in the list. A path in
`collapsed` that is a shape's, a compound shape's or no row's does nothing: it
marks nothing, hides nothing and is no error. `panel_selected` and `renaming`
are marked on any row whose path is named.

`tree_rows_at(rows, paths)` returns the rows of `rows` (an `element_tree`
list) whose `path` equals one of `paths`, **in the order of `paths`, not the
order of the tree**. A path with no row is skipped. Each path may be a list or
a path marker. If `rows` is
not a list, or the call does not have exactly two arguments, the result is
`null`. If `paths` is not a list, the result is the empty list. Layers'
isolation breadcrumb (`lp_breadcrumb`) uses it as its foreach source over
`panel.isolation_stack`, so each segment draws the row of its own level,
outermost first (`rows_at_cases` in `test_fixtures/layers/element_tree.json`).

`tree_reveal(collapsed, selection)` returns the entries of `collapsed` that
are **not a strict ancestor of any path in `selection`**, in their stored
order and stored form. A selected container itself is kept, and so is an
entry that is not a path. The ancestor test compares indices, so `[1]` is not
an ancestor of `[10, 0]`. Every selected path is revealed, not only the first.
Each entry and each selected path may be a PATH value, a list or a path marker.
If either argument is not a list, or the call does not have exactly two
arguments, the result is `null`. `scroll_to_selected` (actions.yaml) writes it
to the Layers panel's `collapsed_paths` over
`active_document.element_selection`: the Layers reveal (`reveal_cases` in
`test_fixtures/layers/element_tree.json`).

`as_path(v)` turns a row's `node.path` (a list) into a PATH value. It accepts
a PATH, a list of non-negative whole numbers, or a path marker. It returns
`null` for anything else, including a list with a negative or fractional
entry, or a string. The empty list gives the root path, `path()`. A path
converts to its dotted string with `'' + as_path(p)` (`[1, 0]` reads `1.0`).
That string is the form `path_from_id` resolves, so it is how a row action
names its element (the `as_path` cases in
`test_fixtures/expressions/conformance.json`).

Within `do` (or `row_template`), `behavior`, and `context_menu`, the following
variables are available for the current row's tree node:

| Variable | Type | Description |
|---|---|---|
| `node.path` | list | The element's path (child indices from the document root). **This is what names the element**: an action that resolves a `*_id` with `path_from_id` is passed `'' + as_path(node.path)` |
| `node.id` | string or null | The element's own `id` field, **null on an element that was never given one**, so it never names the row's element (G6: Options for Layer passed it, and OK on an id-less layer created a new layer) |
| `node.name` | string | Element name (empty string if unnamed) |
| `node.type` | string | Element type identifier (e.g., `path`, `layer`) |
| `node.type_label` | string | Human-readable type name (e.g., `Path`, `Layer`) |
| `node.name_or_type` | string | The element's name, or its `type_label` when it has none, with no angle brackets: what a row's `summary` (its accessible name) reads, so it resolves on every row |
| `node.depth` | number | Nesting depth (0 for top-level layers) |
| `node.is_container` | bool | True for layers and groups |
| `node.visibility` | string | `preview`, `outline`, or `invisible` |
| `node.locked` | bool | Whether the element is locked |
| `node.element_selected` | bool | Whether element-selected (document selection) |
| `node.panel_selected` | bool | Whether panel-selected |
| `node.ancestor_layer_color` | color | Color of the nearest ancestor layer |
| `node.parent_id` | string | ID of the parent element (null for top-level) |
| `node.children` | list | Child nodes (for containers) |
| `node.search_ancestor_only` | bool | True if this node is shown only as context for a search match |

---

## `element_preview` — Element Thumbnail

An `element_preview` widget renders a rasterized thumbnail of a document
element. The thumbnail is a square bitmap scaled to fit the element within
the given size, rendered on a white background.

```yaml
type: element_preview
style:
  size: <number>                   # width and height in px (default 32)
bind:
  element_path: <expression>      # PATH of the element to preview (preferred:
                                  # ids are optional, a path always names it)
  element_id: <expression>        # or its ID, where it has one
```

A native shell does not render the element itself: the engine puts the
thumbnail in the plan leaf's `display` map as `thumbnail.svg`, one complete SVG
document with every namespace prefix it uses declared, and the shell draws it in
the widget's square. No key means the blank square.

Elements with outline or invisible visibility are rendered as if in preview
mode for the thumbnail. Empty containers show a blank (white) preview.
Thumbnails are refreshed on a best-effort basis as elements change.

---

## `style` — Visual Properties

All fields are optional. Any string-valued property may use `{{interpolation}}`.

```yaml
style:
  # Colors
  background: <color_value>
  color: <color_value>               # text / foreground color
  icon_color: <color_value>
  checked_bg: <color_value>          # background when in checked/active state
  opacity: <number>                  # 0.0–1.0

  # Borders
  border: <string>                   # CSS shorthand, e.g. "1px solid #555"
  border_radius: <number>

  # Spacing
  padding: <number | string>         # uniform or "top right bottom left"
  margin: <number | string>
  gap: <number>                      # spacing between children

  # Sizing
  width: <number | string>           # fixed or "auto"
  height: <number | string>
  min_width: <number>
  min_height: <number>
  max_width: <number>
  max_height: <number>
  size: <number>                     # shorthand for equal width + height
  aspect_ratio: <number>             # width / height ratio (e.g. 1 = square)
  flex: <number>                     # flex grow factor
  font_size: <number>                # font size in pixels (overrides theme font)

  # Layout
  alignment: start | center | end | stretch
  justify: start | center | end | between | around
  overflow: visible | hidden | scroll | auto

  # Positioning (within absolute-positioned parents)
  position: { x: <number>, y: <number> }
  z_index: <number>

  # Cursor
  cursor: <string>                   # CSS cursor value (pointer, grab, crosshair, etc.)

  # Interactive states (applied automatically by the renderer)
  hover:                             # style overrides when hovered
    background: <color_value>
    border: <string>
    # ... any style property
  active:                            # style overrides when mouse is pressed
    background: <color_value>
  focus:                             # style overrides when focused
    border: <string>
  checked:                           # style overrides when in checked state (bound via bind.checked)
    background: <color_value>
  disabled:                          # style overrides when disabled (enabled_when is false)
    opacity: <number>
    cursor: <string>
```

---

## `behavior` — Event → Action Binding

Each behavior entry binds a DOM event to either a named action or an inline
list of effects. This is the primary mechanism for making the UI interactive.

```yaml
behavior:
  - event: <event_type>
    action: <action_id>              # dispatch a named action (simple form)
    params: { ... }                  # optional, passed to action
    effects: <list of effect>        # inline effects (alternative to action)
    condition: <expression>        # optional boolean guard
    delay_ms: <number>               # optional (e.g. for long_press)
    menu: <string>                   # optional menu id to open
    dialog: <string>                 # optional dialog id to open
    prevent_default: <bool>          # optional; suppress native browser behavior
    stop_propagation: <bool>         # optional; prevent event bubbling
    description: <string>            # English explanation of behavior
```

An entry may specify `action` (dispatches a named action from the catalog),
`effects` (inline list executed directly), or both. With both, the inline
effects run first and the action is dispatched after them, in the same batch.
If `condition` is present, the handler only fires when the expression is true.

*(Until 2026-09-16 this paragraph said the action runs first. Both active
ports have always run the effects first, in their click handlers and their
value handlers, and `WIDGET_EVENTS.md` made that order the contract for the
value kinds. The four shipped entries that carry both (`cp_eyedropper`,
`bp_remove_brush_stroke_btn`, a brushes tile and a swatches tile) dispatch
actions that read their own `params`, not what the effects wrote, so no
shipped behavior changes.)*

### Event Types

| Event | Meaning |
|---|---|
| `click` | Mouse click / tap |
| `double_click` | Double click |
| `long_press` | Press and hold (fires after `delay_ms`) |
| `right_click` | Context menu click |
| `mouse_down` | Mouse button pressed |
| `mouse_up` | Mouse button released |
| `mouse_move` | Mouse moved (while over element) |
| `drag_start` | Begin drag (mouse_down + move threshold) |
| `drag_move` | During drag (each mouse_move while dragging) |
| `drag_end` | Drag released (mouse_up while dragging) |
| `drop` | Drop target receives a dragged item |
| `hover_enter` | Mouse enters element bounds |
| `hover_leave` | Mouse leaves element bounds |
| `key_down` | Keyboard key pressed |
| `key_up` | Keyboard key released |
| `change` | Value changed (inputs, toggles, selects) |
| `commit` | A value was committed into an input widget (a synonym of `change` there) |
| `tab_click` | Tab header selected (within `tabs`) |
| `tab_close` | Tab close button clicked |
| `resize` | Element resized |
| `collapse_toggle` | Collapse/expand toggled |
| `timer` | Named timer fired (see `start_timer` effect) |

The event list is extensible — unknown event names are preserved in the spec
and displayed in wireframe inspection mode.

For the eight value widget kinds (`number_input`, `length_input`,
`text_input`, `select`, `icon_select`, `combo_box`, `toggle`, `checkbox`) the
list is NOT extensible: `WIDGET_EVENTS.md` names the only events each kind may
declare, what `event.value` holds, and whether the bound field is written
before the behaviors run. `scripts/check_widget_event_contract.py` enforces it.

### Interaction Protocols

Complex interactions like dragging and long-press menus are composed from
primitive events and effects. The schema provides standard protocols.

#### Drag Protocol

Pane dragging and edge resizing are expressed as three cooperating behaviors.
The `drag_start` event fires when a mouse_down is followed by movement beyond
a threshold (default 3px). The renderer tracks the drag state internally.

```yaml
behavior:
  - event: drag_start
    description: "Begin dragging this pane"
    effects:
      - cursor: grabbing
      - set: { _drag_offset_x: "{{event.offset_x}}", _drag_offset_y: "{{event.offset_y}}" }
  - event: drag_move
    description: "Move pane to follow cursor, snapping to nearby edges"
    effects:
      - set_style:
          target: "{{self.id}}"
          left: "{{event.client_x - state._drag_offset_x}}"
          top: "{{event.client_y - state._drag_offset_y}}"
  - event: drag_end
    effects:
      - cursor: grab
```

#### Long-Press Protocol

Long-press is expressed using `mouse_down` to start a timer, and `mouse_up`
to cancel it if released early. If the timer fires, the menu opens.

```yaml
behavior:
  - event: mouse_down
    effects:
      - start_timer:
          id: "long_press_{{self.id}}"
          delay_ms: 250
          effects:
            - open_dialog: { id: "{{self.alternates.menu_id}}" }
  - event: mouse_up
    effects:
      - cancel_timer: "long_press_{{self.id}}"
  - event: click
    action: select_tool
    params: { tool: pen }
```

#### Hover Feedback Protocol

```yaml
behavior:
  - event: hover_enter
    effects:
      - add_class: { target: "{{self.id}}", class: "hover" }
      - cursor: pointer
  - event: hover_leave
    effects:
      - remove_class: { target: "{{self.id}}", class: "hover" }
      - cursor: default
```

### Event Context Variables

Within behavior `effects` and `condition` expressions, the following context
variables are available in addition to `state.*` and `theme.*`:

| Variable | Meaning |
|---|---|
| `event.client_x` | Mouse X relative to viewport |
| `event.client_y` | Mouse Y relative to viewport |
| `event.offset_x` | Mouse X relative to element |
| `event.offset_y` | Mouse Y relative to element |
| `event.key` | Key name for keyboard events |
| `event.ctrl` | Whether Ctrl/Cmd is held |
| `event.shift` | Whether Shift is held |
| `event.alt` | Whether Alt is held |
| `event.target_id` | The id of the element that received the event |
| `event.value` | New value for `change` events |
| `self.id` | The id of the element that owns this behavior |
| `self.type` | The type of the element |

---

## `alternates` — Long-Press Menu

Any element may define an `alternates` block for a long-press popup:

```yaml
alternates:
  menu_id: <string>
  items:
    - id: <string>
      label: <string>
      icon: <string>               # optional
      description: <string>        # optional
```

---

## `bind` — Reactive State Binding

Connects element properties to `state` variables. The renderer keeps the DOM
in sync when bound values change.

```yaml
bind:
  <property>: <expression>
```

### Standard Bindable Properties

| Property | Type | Meaning |
|---|---|---|
| `visible` | bool | Whether the element is rendered (default true) |
| `checked` | bool | Whether the element is in checked/active state (applies `style.checked` overrides) |
| `active` | bool | Whether a tab button or similar element is the active/selected one (applies active styling) |
| `collapsed` | bool | Whether a pane uses its `collapsed_width` instead of its current width |
| `color` | color | The displayed color (for `color_swatch` elements) |
| `icon` | string | The icon name (for `icon_button` elements; switches icon dynamically) |
| `z_index` | number | The stacking order of the element |
| `selected_in` | list | A tile's selection outline (`color_swatch`, the brush-tile `container`): a 2px accent outline when the tile is selected. The tile's identity is its click behaviour's first `select.target`. It is selected when that identity is a member of this list. When that `select` names a `scope` with a `scope_value`, the tile is selected only when `panel.<scope>` also equals its `scope_value`: `select` resets the list whenever its scope changes, so the same index in another library is a different tile. Pinned by `test_fixtures/algorithms/tile_selected_in.json`. |

Any style property may also appear in `bind` to make it reactive.

Example:

```yaml
bind:
  visible: "{{state.dock_collapsed}}"
  active: "{{state.dock_group1_active}} == 0"
  icon: "{{state.dock_collapsed}} == true ? chevron_left : chevron_right"
  color: "{{state.fill_color}}"
```

---

## `templates` — Reusable Element Templates

Templates define parameterized element trees that can be invoked
from any content tree (layout, panels, dialogs). Templates are
expanded at compile time — native apps see pre-expanded elements.

### Template Definition

Templates live in `workspace/templates/*.yaml`. Each file contains
one or more named templates:

```yaml
slider_row:
  description: "Labeled slider + number input row"
  params:
    label: { type: string }
    id_prefix: { type: string }
    min: { type: number, default: 0 }
    max: { type: number, default: 100 }
    bind: { type: string }
  content:
    type: container
    layout: row
    children:
      - { type: text, content: "${label}" }
      - id: "${id_prefix}"
        type: slider
        min: "${min}"
        max: "${max}"
        bind: { value: "${bind}" }
```

### Invocation

Reference a template with `template:` and `params:`:

```yaml
- template: slider_row
  params: { label: "H", id_prefix: cp_h, max: 360, bind: "dialog.h" }
```

Sibling keys (`id:`, `style:`, `bind:`) merge onto the expanded
element, overriding template values.

### Parameter Substitution (`${name}`)

- **Whole-value**: `"${name}"` alone replaces the entire value with
  the typed param (number, dict, list, etc.)
- **String interpolation**: `"${name}"` inside larger text is
  interpolated as a string
- **Defaults**: Params with `default:` in the definition are optional
- **Missing**: Unknown `${name}` tokens are left unchanged

### Template Composition

Templates can invoke other templates. Resolution recurses until
no `template:` nodes remain (depth limit: 20).

---

## `dialogs` — Modal Dialogs

Dialogs are defined at the top level and referenced by id from `behavior`
entries. They are not part of the spatial layout tree until triggered.

```yaml
dialogs:
  <name>:
    summary: <string>
    title: <text with {{…}}>         # optional; the title shown, `summary` where it is empty
    description: <string>
    modal: <bool>
    params:                          # optional input parameters
      <name>:
        type: enum | string | number | bool
        values: [...]                # when type=enum
    state:                           # optional dialog-local state
      <name>:
        type: enum | color | number | bool | string
        values: [...]                # when type=enum
        default: <value>             # for plain stored variables
        get: <expression>            # computed getter (read from siblings)
        set: <lambda>                # setter (fun v -> target <- expr)
        description: <string>
    init:                            # optional; initialize stored state on open
      <state_name>: <expression>   # expression evaluated at open time
    content: <element>               # layout tree for dialog body
```

### Dialog-Local State

Dialogs may declare their own `state` section. These variables:

- Are created when the dialog opens and destroyed when it closes.
- Are referenced within the dialog's content tree via `{{dialog.<name>}}`.
- Are initialized in two phases: first to `default` values, then overridden
  by the `init` section (if present). Init expressions are evaluated once at
  open time in the context of the dialog's `params` and the current global
  `state`.
- Are reactive within the dialog — changes propagate to bound elements.
- Are not visible to global state or other dialogs.
- Cannot be mutated by global actions. Only effects within the dialog's own
  behaviors (or actions dispatched from them) can modify dialog state via
  `set: { dialog.<name>: <value> }`.

To commit dialog values back to global state, the dialog's OK/confirm action
should use `set` effects targeting global state variables:

```yaml
effects:
  - set: { fill_color: "{{dialog.color}}" }
  - close_dialog: null
```

### Reactive Properties (get/set)

State variables can declare `get` and `set` expressions for reactive
computed properties. Get/set expressions use a **local scope** —
sibling state variables are accessible by bare name (no `dialog.`
prefix).

```yaml
state:
  color: { type: color, default: "#ffffff" }   # canonical stored value
  h:
    type: number
    get: "hsb_h(color)"                         # computed from color
    set: "fun v -> color <- hsb(v, hsb_s(color), hsb_b(color))"
  c: { type: number, get: "cmyk_c(color)" }    # read-only derived
```

**Semantics:**
- **`get`**: evaluated when the value is read. No stored default.
- **`set`**: lambda applied when the value is written. Uses `<-` to
  update canonical state. Read-only vars (get without set) ignore writes.
- **No get/set**: plain stored variable with a default value.

### Dialog Lifecycle Protocol

The interpreter manages dialog lifecycle as follows:

1. **Open**: `open_dialog: { id, params }` effect runs → state defaults
   are loaded from the dialog definition's `state` section → `params`
   expressions are resolved → `init` expressions are evaluated (in two
   passes: non-`dialog.*` referencing first, then `dialog.*` referencing,
   for key-order independence) → dialog becomes active.
2. **Render**: The dialog's `content` element tree is rendered with an
   evaluation context containing `state.*` (global), `panel.*` (active
   panel), `dialog.*` (dialog-local), and `param.*` (dialog parameters).
3. **Interact**: Input bindings like `bind: "dialog.name"` read/write
   dialog-local state. Expression bindings like `bind.disabled` and
   `bind.visible` re-evaluate when state changes.
4. **Close**: `close_dialog: null` clears all dialog state. For
   confirm actions, set global state before closing:
   `set: { fill_color: "dialog.color" }` then `close_dialog: null`.

Opening a dialog replaces any currently open dialog, except a NESTED
open: `open_dialog` with a `result_to` that evaluates to `dialog.<field>`
while a dialog is open pushes the new dialog over it. The open dialog is
kept whole (its state, params and preview snapshot), and the new dialog
starts with no snapshot. Closing the nested dialog returns to it: with
`close_dialog: { result: <expr> }` the result, evaluated in the closing
dialog, is written to `<field>` of the parent; Cancel (`dismiss_dialog`,
`close_dialog: null`) returns to it unchanged. The Color Picker opened from
Layer Options' or Artboard Options' swatch is the shipped case
(`open_color_picker`'s `target`).

`open_dialog` with `nested: true` (and no `result_to`) while a dialog is open
also pushes the new dialog over it, with no result field: every close returns
to the parent as it was. The Apply to Strokes confirm over Brush Options is
the shipped case (`brush_options_confirm` in library_edit, row 324): its
Cancel returns to Brush Options with the person's edits pending, and its
Apply closes the confirm, commits with Brush Options on top again, and closes
that too. With no dialog open, `nested` changes nothing.

### Validation

Dialogs support inline validation using `bind.disabled` on the confirm
button and `bind.visible` on warning text elements:

```yaml
- id: warning_text
  type: text
  content: "\u201cWorkspace\u201d is reserved."
  style: { color: "#cc4444", font_size: 11 }
  bind:
    visible: 'dialog.name == "Workspace"'
- type: button
  label: "Save"
  action: save_confirm
  variant: primary
  bind:
    disabled: 'dialog.name == "" or dialog.name == "Workspace"'
```

### Keys While a Dialog Is Open

While a dialog is open the keyboard is the dialog's. No shortcut of the app
acts, no tool is told of a key, and nothing on the canvas or in a panel
behind the dialog changes: Delete does not delete the selection, and Ctrl+Z
does not undo. Three things are left:

- **Escape** closes the topmost dialog, as its Cancel button does
  (`dismiss_dialog`): a nested dialog returns to its parent.
- **Enter** presses the dialog's DEFAULT button: the one button of its
  `content` with `variant: primary`. It first enters the word being typed, as
  leaving the box would, and then asks `bind.disabled`; a disabled default
  button is not pressed, and the dialog stays as it is. A focused control
  that has a use of its own for Enter (another button, a menu, a text box of
  several lines) keeps it. A non-modal flyout has no default button.
- **Every other key** goes to the focused control of the dialog: a word being
  typed, the Edit chords inside a text box.
- **Tab** goes round inside the dialog: past its last control comes its first,
  and with Shift before the first comes the last. From the dialog's own box,
  which has the focus when the dialog opens, Tab goes to the first control and
  Shift+Tab to the last. Nothing behind the dialog is ever focused on the way.

The menu bar is behind the dialog too. On the web and on Windows the dialog's
backdrop lies over it; macOS draws it outside the window, so there every
command of the app is grey while a dialog is open. The Edit commands are on
while a text box has the caret, in a dialog or in a panel, and act on its text.

A key with a modifier is neither Escape nor Enter, a key repeated because it
is held presses nothing (the Enter that opened the dialog must not also
accept it), and a key that an input method is using to compose a letter is
that method's. When a dialog opens, the focus moves into it; when the last
one closes, it returns to the main workspace. Every modal dialog declares
exactly one `variant: primary` button, with an `id`. The answers are pinned by
`test_fixtures/dialog_keys/dialog_key_answers.json`.

### Non-Modal Dialogs (Tool Alternates)

Dialogs with `modal: false` are flyout menus (e.g., toolbar tool
alternates). They render as compact lists of action buttons, as a
popover beside the control that opened them, with no backdrop. Each
button typically selects a tool and closes the dialog.

A non-modal flyout closes in exactly three ways: a button whose effects
close it (above); a press outside it, which closes it and does NOTHING
else, so the press is not also delivered to what lies beneath (a
dismissing click never draws or selects); and Escape. While it is open,
everything outside it stays live to the pointer only through that
dismissing press.

```yaml
arrow_alternates:
  summary: "Selection Tools"
  modal: false
  content:
    type: container
    layout: column
    children:
      - type: icon_button
        icon: "partial_selection_arrow"
        label: "Partial Selection"
        behavior:
          - event: click
            effects:
              - set: { active_tool: '"partial_selection"' }
              - close_dialog: null
```

### Color Conversion Functions

See the Expression Language section for the full list of color
decomposition, construction, and transformation functions (`hsb_h`,
`rgb_r`, `cmyk_c`, `hex`, `rgb`, `hsb`, `invert`, `complement`).

### Examples

Simple confirmation dialog (no local state):

```yaml
dialogs:
  confirm_save:
    summary: "Save Changes"
    description: "Shown when closing a tab with unsaved changes."
    modal: true
    content:
      type: container
      layout: column
      children:
        - { type: text, content: "Save changes to \"{{param.filename}}\"?" }
        - type: row
          style: { justify: end, gap: 8, padding: "12 0 0 0" }
          children:
            - { type: button, label: "Cancel",  action: dismiss_dialog }
            - { type: button, label: "Discard", action: close_without_saving }
            - { type: button, label: "Save",    action: save_and_close, variant: primary }
```

---

## Expression Language

A typed expression language for the workspace YAML schema. All `bind`,
`condition`, `enabled_when`, `checked_when`, `init`, `get`, `set`,
effect parameters, and `foreach.source` values are parsed using this
grammar.

### Type System

Seven value types. Every expression evaluates to exactly one of these.

| Type      | Description                       | Examples                          |
|-----------|-----------------------------------|-----------------------------------|
| `bool`    | Boolean                           | `true`, `false`                   |
| `number`  | IEEE 754 double                   | `0`, `255`, `1.5`, `-3`          |
| `string`  | Unicode text, double-quoted       | `"hsb"`, `"hello world"`         |
| `color`   | RGB hex color                     | `#ff0000`, `#fff`                |
| `null`    | Absence of a value                | `null`                           |
| `list`    | Ordered sequence                  | `["a", "b"]`, `panel.items`      |
| `closure` | First-class function              | `fun x -> x + 1`                 |

### Grammar

```
expr          = sequence
sequence      = let_expr (';' let_expr)*
let_expr      = 'let' IDENT '=' sequence 'in' let_expr
              | assign
assign        = ternary '<-' assign
              | ternary
ternary       = 'if' expr 'then' expr 'else' expr
              | or_expr
or_expr       = and_expr ( 'or' and_expr )*
and_expr      = not_expr ( 'and' not_expr )*
not_expr      = 'not' not_expr | '-' not_expr | comparison
comparison    = addition ( comp_op addition )?
comp_op       = '==' | '!=' | '<' | '>' | '<=' | '>='
addition      = multiplication ( ('+' | '-') multiplication )*
multiplication = primary ( ('*' | '/') primary )*
primary       = atom accessor*
accessor      = '.' IDENT | '.' INT_LITERAL | '[' expr ']' | '(' args? ')'
atom          = 'fun' IDENT '->' expr
              | 'fun' '(' params? ')' '->' expr
              | IDENT '(' args? ')'
              | IDENT | STRING | COLOR | NUMBER
              | 'null' | 'true' | 'false'
              | '[' args? ']'
              | '(' expr ')'
params        = IDENT ( ',' IDENT )*
args          = expr ( ',' expr )*
```

#### Lexical Rules

```
IDENT         = [a-zA-Z_][a-zA-Z0-9_]*
NUMBER        = [0-9]+ ( '.' [0-9]+ )?
STRING        = '"' ( [^"\\] | '\\' . )* '"'
COLOR         = '#' [0-9a-fA-F]{6}  |  '#' [0-9a-fA-F]{3}
```

Special token rules:
- `<-` — no space allowed between `<` and `-` (greedy). `x <- 1` is
  assignment; `x < -1` is less-than with unary minus.
- `->` — no space allowed between `-` and `>` (greedy).
- `=` vs `==` — `==` is equality; `=` alone is let-binding.

#### Reserved Words

`true`, `false`, `null`, `not`, `and`, `or`, `in`, `if`, `then`,
`else`, `fun`, `let`

### Operator Precedence

From lowest (evaluated last) to highest (evaluated first):

| Precedence  | Operator              | Assoc | Description             |
|-------------|-----------------------|-------|-------------------------|
| 1 (lowest)  | `;`                   | left  | Sequencing              |
| 2           | `let`..`in`           | right | Let binding             |
| 3           | `<-`                  | right | Assignment              |
| 4           | `if`..`then`..`else`  | —     | Conditional             |
| 5           | `or`                  | left  | Logical OR              |
| 6           | `and`                 | left  | Logical AND             |
| 7           | `not`, `-` (unary)    | right | Logical NOT, negation   |
| 8           | `==` `!=` `<` `>` `<=` `>=` | none | Comparison       |
| 9           | `+` `-`               | left  | Addition, subtraction   |
| 10          | `*` `/`               | left  | Multiplication, division|
| 11          | `.` `[]` `()`         | left  | Access, application     |
| 12 (highest)| `fun`                 | —     | Lambda                  |

Parentheses `( expr )` override precedence.

### Binding Forms

#### Lambda: `fun params -> body`

```
fun x -> x + 1              -- unary, no parens
fun (x, y) -> x + y         -- binary
fun () -> 42                 -- nullary (thunk)
let f = fun x -> x * 2 in f(10)   -- named, applied
```

Creates a closure that captures the defining scope. Applied via
`f(args)` syntax. First-class — can be stored, passed, returned.

#### Let binding: `let x = e1 in e2`

```
let r = rgb_r(color) in let g = rgb_g(color) in rgb(r, g, 100)
```

Immutable local binding. `e1` evaluates in current scope; `e2`
evaluates in scope extended with `x`. Uses `Scope.extend()`.

#### Assignment: `target <- expr`

```
color <- hsb(v, hsb_s(color), hsb_b(color))
```

Mutates a state variable in the dialog/panel store. Returns the
assigned value. Only valid in setter expressions.

#### Sequencing: `e1; e2`

```
color <- rgb(v, g, b); hex <- hex(color)
```

Evaluates `e1` for side effects, then `e2`. Returns `e2`'s value.
The second expression sees mutations from the first.

### List Membership

```
mem("pen", state.tools)        -- true if "pen" is in state.tools
mem(3, [1, 2, 3])              -- true
```

The `mem(element, list)` function replaces the `in` operator for
list membership.

### Evaluation Rules

#### Path Resolution

A path like `state.fill_color` is resolved by:
1. Look up the first identifier (`state`) in the namespace table.
2. For each subsequent accessor (`.fill_color`), look up the key in
   the resolved object.
3. If any step fails (key not found, indexing a non-object), return
   `null`.

**Namespaces** (the set of valid first identifiers in a path):

| Namespace            | Source                               | Depth   |
|----------------------|--------------------------------------|---------|
| `state`              | Global reactive state store          | 1 level |
| `panel`              | Active panel's local state           | N level |
| `dialog`             | Open dialog's local state            | 1 level |
| `param`              | Action/dialog parameters             | 1 level |
| `prop`               | `create_child` template properties   | 1 level |
| `event`              | Current event context                | 1 level |
| `self`               | Element that triggered the event     | 1 level |
| `theme`              | Resolved appearance (colors, fonts, sizes) | N level |
| `data`               | Workspace data (swatch libraries, etc.)    | N level |
| `active_document`    | Active document context              | 1 level |
| `workspace`          | Workspace layout context             | 1 level |

"1 level" means `namespace.key`. "N level" means arbitrary nesting:
`theme.colors.window_bg`, `data.swatch_libraries.web_colors.swatches`.

Numeric path components (e.g., `panel.recent_colors.0`) index into
lists by position (zero-based). Out-of-bounds returns `null`.

#### Dynamic Indexing

`path[expr]` evaluates `expr`, converts the result to a string, and
uses it as a key lookup on the resolved object. This enables
patterns like:

```
data.swatch_libraries[lib.id].swatches
```

where `lib.id` is a variable from an enclosing `foreach` that resolves
to a library name at runtime.

#### Method Calls

Methods are invoked on the result of a primary expression using dot
syntax. They are syntactically identical to property access but
dispatch to built-in methods based on the receiver's type.

A `.` accessor is resolved as a method if:
1. The receiver is a `list` and the accessor is a known list method, OR
2. The receiver is a `string` and the accessor is a known string method.

Otherwise it is a property lookup (which returns `null` on non-objects).

**List methods:**

| Method    | Returns  | Description                     |
|-----------|----------|---------------------------------|
| `.length` | `number` | Number of elements in the list  |

**String methods:**

| Method    | Returns  | Description                     |
|-----------|----------|---------------------------------|
| `.length` | `number` | Number of characters            |

#### Function Calls

Functions are called by name with parenthesized arguments. Unknown
function names are an evaluation error (return `null`).

**Color decomposition functions** — take a single `color` argument:

| Function  | Returns  | Description                     |
|-----------|----------|---------------------------------|
| `hsb_h`   | `number` | Hue (0–359)                     |
| `hsb_s`   | `number` | Saturation (0–100)              |
| `hsb_b`   | `number` | Brightness (0–100)              |
| `rgb_r`   | `number` | Red channel (0–255)             |
| `rgb_g`   | `number` | Green channel (0–255)           |
| `rgb_b`   | `number` | Blue channel (0–255)            |
| `cmyk_c`  | `number` | Cyan (0–100)                    |
| `cmyk_m`  | `number` | Magenta (0–100)                 |
| `cmyk_y`  | `number` | Yellow (0–100)                  |
| `cmyk_k`  | `number` | Key/black (0–100)               |
| `hex`     | `string` | Six-character hex (no `#`)      |

**Color construction functions** — return `color`:

| Function  | Arguments           | Description                        |
|-----------|---------------------|------------------------------------|
| `rgb`     | `r, g, b`  (0–255)  | Construct color from RGB           |
| `hsb`     | `h, s, b`           | Construct from HSB (h:0–360, s/b:0–100). It clamps h to 0-360 and s and b to 0-100 before it makes the colour; 360 is the same red as 0, and a hue outside does not go round. |
| `cmyk`    | `c, m, y, k` (0–100) | Construct from CMYK: each channel is clamped to 0–100 first, then `r = round((1 − c)(1 − k)·255)` and likewise for g (m) and b (y); a non-number channel reads 0; `null` unless exactly four arguments |
| `grayscale` | `k` (0–100)       | A grey of `k` % black, `v = round((1 − k/100)·255)` on all three channels; `k` is clamped to 0–100 and a non-number reads 0; `null` unless exactly one argument |
| `typed_hex` | `text, web_safe` | The color a person's word in a hex box names: six hex digits, spaces round them and one `#` before them allowed; `null` for any other word, so a setter keeps the color it had. With `web_safe` true each channel is the nearest multiple of 51. Vectors: `test_fixtures/algorithms/typed_hex.json`. |

**Color transformation functions** — take a single `color` argument,
return `color`:

| Function     | Description                                            |
|--------------|--------------------------------------------------------|
| `invert`     | RGB inversion: `rgb(255 - r, 255 - g, 255 - b)`.      |
| `complement` | HSB hue rotation by 180°: `hsb((h + 180) % 360, s, b)`, computed exactly: each channel becomes `max + min - c`, which keeps max and min and so S and B (`complement(#c86432)` is `#3296c8`). Returns the input unchanged when max equals min (a gray, saturation exactly 0); a near-gray such as `#fffefe` complements (`#feffff`). |

These functions exist so that color transformations can be expressed
as pure expressions inside `set` effects, keeping the effects
interpreter free of domain-specific logic:

```yaml
# Invert the active color:
- if:
    condition: "state.fill_on_top"
    then:
      - set: { fill_color: "invert(state.fill_color)" }
    else:
      - set: { stroke_color: "invert(state.stroke_color)" }
```

If a color function receives `null`, it treats it as `#000000`.
If it receives a non-color, non-null value, it is an evaluation error
(return `null` or `0` as appropriate for the return type).

**Math functions** — take `number` arguments, return `number` (or `null` on a
type/arity mismatch or a non-finite result):

| Function          | Description                                       |
|-------------------|---------------------------------------------------|
| `min(a, b, …)`    | Smallest of the numeric arguments.                |
| `max(a, b, …)`    | Largest of the numeric arguments.                 |
| `abs(x)`          | Absolute value.                                   |
| `floor(x)`        | Round toward negative infinity.                   |
| `mod(a, b)`       | Floored modulo `a - b*floor(a/b)` — result takes the sign of `b`; `null` if `b == 0`. (Defined explicitly, not the host language's `%`, so all interpreters agree.) |
| `sqrt(x)`         | Square root (`null` if `x < 0`).                  |
| `pow(base, exp)`  | `base` raised to `exp`.                           |
| `hypot(x, y)`     | Euclidean distance `√(x² + y²)`.                  |
| `hold_45_x(dx, dy)`, `hold_45_y(dx, dy)` | The two parts of the way (dx, dy) held to steps of 45°: the point nearest to it on the nearest of the eight directions. What Shift does to a line, a move and a handle. |
| `atan2(y, x)`     | Inverse tangent of `y / x` in the correct quadrant, **in degrees** (the dual of `sin` / `cos`). Note the argument order, `y` first. `null` unless both are numbers. |
| `sin(deg)`        | Sine. **Argument is in degrees.**                 |
| `cos(deg)`        | Cosine. **Argument is in degrees.**               |
| `tan(deg)`        | Tangent. **Argument is in degrees.**              |

**Angle units:** `sin`/`cos`/`tan` take angles in **degrees** (a full turn is
360), matching the artist-facing convention used everywhere else in the app
(HSB hue, the Rotate and Shear tools). Geometry code converts to radians
internally; expression authors never write radians.

**List functions** — generate and consume `list` values, the basis for
parametric/concept geometry generators:

| Function                  | Returns | Description                                                    |
|---------------------------|---------|---------------------------------------------------------------|
| `range(start, end)`       | `list`  | Numbers `start, start+1, …` up to but **excluding** `end`.    |
| `range(start, end, step)` | `list`  | As above with an explicit `step` (`null` if `step == 0`).     |
| `map(list, fn)`           | `list`  | Apply the 1-argument closure `fn` to each item.               |
| `filter(list, pred)`      | `list`  | Keep items for which the 1-argument closure `pred` is truthy. |
| `any(list, pred)`         | `bool`  | True if `pred` is truthy for any item.                        |
| `all(list, pred)`         | `bool`  | True if `pred` is truthy for every item.                      |
| `fold(list, init, fn)`    | any     | Left fold: `fn(acc, item)` across the list, starting at `init`. |
| `reverse(list)`           | `list`  | The items in reverse order; `null` when the argument is not a list. |
| `keys(map)`               | `list`  | The map's keys as strings, sorted by code point (`B` before `a`); the empty list for anything that is not a map, and for a call without exactly one argument. Swift and Rust hold a map as its JSON text and parse it back, so in those two ports a STRING that is JSON object text also reads as a map; no workspace yaml passes one. |

`any`, `all` and `filter` answer `null`, not `false`, when the first is no
list, or the second is missing or no closure.
The list functions all take the **list first**, then the closure; `fold`'s
closure receives the accumulator first (`fun (acc, item) -> …`). Composed, they
let a concept's geometry be expressed as data with no native code (`VISION.md`
§6.3) — e.g. the vertices of a regular `n`-gon of radius `r`:

```
map(range(0, n), fun i ->
  let a = 360 * i / n in
  [r * cos(a), r * sin(a)])
```

**Reference-point functions** convert between top-left storage and a
reference point's display (the 3×3 anchor of the Artboard Options dialog;
`ARTBOARDS.md` §Coordinates and units). Each takes `(anchor, size)` and returns
the anchor's offset from the top-left along one axis. They return `null` unless
the anchor is a string and the size a number.

| Function | Offset |
|---|---|
| `anchor_offset_x(anchor, width)` | `0` for a `*_left` anchor, `width / 2` for `top_center`, `center` or `bottom_center`, `width` for a `*_right` anchor; `0` for any other string |
| `anchor_offset_y(anchor, height)` | `0` for a `top_*` anchor, `height / 2` for `middle_left`, `center` or `middle_right`, `height` for a `bottom_*` anchor; `0` for any other string |

**String functions** — take one text and return it changed. A text that reads as a colour (`"#abc"`) is a `color` value for these functions and for the color functions (not for `==`, see *Comparison Operators*), so these take a `color` too, and the answer is read again in the same way: `trim(" #ff0000 ")` is a colour. Any other type, and a wrong arity, gives the empty string `""`.

| Function | Description |
|---|---|
| `trim(s)` | `s` without the whitespace at its two ends. Whitespace is Unicode's `White_Space` property (25 characters: tab to carriage return, space, U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F, U+205F, U+3000), taken by the character. |
| `lower(s)` | `s` with its ASCII letters `A` to `Z` made small; every other character stays. |

Every function above is pinned across all five interpreters by the conformance
corpus (`workspace/tests/expressions.yaml`; see "Expression Conformance Tests"
below) as of the `five-port-parity` tag. Post-freeze additions to the
expression language are pinned across the active interpreters (Rust, Swift)
plus the `workspace_interpreter/` reference; the frozen ports hold the
tag-pinned corpus (`POLICY.md` §1).

**Path, tree and selection functions.** `tree_row_range` is pinned by the
conformance corpus. `path_child`, `selection_contains` and `selection_empty`
read the live document, so the corpus does not reach them. Each active port's
own arms pin those three, and the reference agrees except where the table says
otherwise. (`as_path`, `tree_rows_at` and `tree_reveal` are under "`node.*` — Row
Template Scope Variables".)

| Function | Returns | Description |
|---|---|---|
| `path_child(p, i)` | `path` | The path `p` with the child index `i` appended. `null` unless `p` is a PATH and `i` a number `≥ 0`. (The reference does not refuse a negative `i`.) |
| `element_at(p)` | object | The element at the path `p`, read from the active document's view: `p[0]` indexes `active_document.top_level_layers` (the document's top-level LAYERS in order, so a top-level element that is not a layer is not counted), and each later index a container's `children`. Every node carries `kind`, `name` and `common` {`visibility`, `locked`} (what Layer Options reads, `open_layer_options`), and a container its `children`, recursively. `null` for a non-path, an empty path, or an index out of range. All three interpreters are pinned by `test_fixtures/layers/element_tree.json` `element_at_cases`, through each one's own view. |
| `hit_test(x, y[, root])` | `path` | The `[layer, child]` path of the topmost child of a top-level layer whose PAINTED geometry is under the document point `(x, y)` (`SELECTION_TOOL.md` § Hit test); layers and children are scanned topmost first, a hidden or locked layer or element cannot be hit, and a group is hit when any of its children is. With a third argument `root`, a path (the selection tool passes the innermost isolation entry, `active_document.isolation_root`), the same scan over the children of the container AT `root`, returning `root` + `[i]`: the descent composes each ancestor's visibility and transform, and a point outside the root, a non-container root or a root that does not resolve gives `null`. A `null` root is the plain scan. `null` on a miss, when no document is registered (outside a tool dispatch), or unless both coordinates are numbers and `root` is a path or `null`. Pinned by `test_fixtures/layers/hit_test_root.json`. |
| `is_group(p)` | `bool` | Whether the registered document resolves the path `p` to a GROUP (a layer is not one). `false` for a non-path, an unresolved path, or no registered document. The selection tool's double-click enters only a group (`on_dblclick`). Pinned by `hit_test_root.json`'s `is_group_cases`. |
| `hit_test_deep(x, y[, include_locked])` | `path` | As `hit_test`, but recursing into groups: the path of the deepest painted leaf under the point, at any depth (the Interior Selection tool's pick). With a third boolean argument `include_locked` (`true` for Eyedropper source sampling), locked elements and locked containers remain hittable while hidden elements and hidden containers stay excluded; `false` or `null` is the plain scan. `null` on a miss, when no document is registered, unless both coordinates are numbers and `include_locked` (when given) is a boolean or `null`, or on wrong arity. Pinned by `test_fixtures/gestures/eyedropper_locked_and_hidden.json`. |
| `selection_contains(p)` | `bool` | Whether the path `p` is in the document's element selection; `false` for a non-path. |
| `selection_empty()` | `bool` | Whether the document's element selection is empty. |
| `tree_row_range(rows, from, to)` | `list` | The paths of the rows of `rows` from the row at `from` to the row at `to`, inclusive, in ROW order whichever end comes first, as path markers. Each end is read as `as_path` reads it. The empty list when either end is not a row. With a fourth argument, the element tree's full row list, a row in the range marked `collapsed` brings every row under it from that list, right after it, in its order (selecting a collapsed group includes its descendants). `null` unless there are 3 or 4 arguments and `rows` is a list. |

**Tool-state and library functions.** These read state a tool or a dialog
holds, not the expression's arguments alone: a named point or anchor buffer
(the gesture a tool is building), or the brush libraries in the context. The
conformance corpus does not reach them, and this paragraph does not claim that
any port pins them. A wrong argument count or type returns the fallback shown.

| Function | Returns | Description |
|---|---|---|
| `buffer_length(name)` | `number` | The number of points in the named point buffer (the Lasso's "at least three points" guard); `0` for an empty or unknown buffer, or a non-string name. |
| `anchor_buffer_length(name)` | `number` | The number of anchors in the named anchor buffer (the Pen's path so far); `0` on the same terms. |
| `anchor_buffer_close_hit(name, x, y, r)` | `bool` | Whether the named anchor buffer holds at least two anchors and `(x, y)` lies within distance `r` of its FIRST anchor (the Pen's click-near-start to close), measured with `hypot`; `false` otherwise, or unless the name is a string and the rest numbers. |
| `anchor_buffer_hit(name, x, y, r)` | `bool` | Whether a handle or an anchor of the named anchor buffer lies within distance `r` of `(x, y)` (what a press of the Pen would take hold of); a handle within 0.01 of its anchor is none. `false` on the same terms. |
| `brush_type_of(slug)` | `string` | The `type` of the brush a `"<library id>/<brush slug>"` slug names in the context's `brush_libraries` (the Blob Brush dialog's Calligraphic gate); the slug splits at its first `/`. `null` when the slug has no `/`, the library or brush is absent, or the brush has no string `type`. (Swift answers `null` for the whole library when any entry in its `brushes` is not a map; the reference and Rust skip that entry.) |
| `gradient_reversed(stops)` | `list` | The Gradient panel menu's Reverse Gradient (GRADIENT.md §Panel menu): `stops` (`{color, opacity, location, midpoint_to_next}`) in location order (ties keep their stored order), reversed, each at `100 − location`; the midpoint between new neighbours is `100 −` that pair's old midpoint, and the new last stop's is 50. `null` unless `stops` is a list of at least two stops each with a string `color` and numeric `opacity` and `location` (a missing midpoint reads as 50). Pinned by `test_fixtures/gradient_stop/menu_transform.json`. |
| `gradient_distributed(stops)` | `list` | Distribute Stops Evenly: `stops` in location order (ties keep their stored order), stop `i` of `n` at `100 × i ÷ (n − 1)`, every midpoint 50. `null` on the same inputs as `gradient_reversed`. |
| `gradient_midpoints_reset(stops)` | `list` | Reset Midpoints: every midpoint 50; stored order and locations unchanged. `null` on the same inputs as `gradient_reversed`. |

#### Comparison Operators

**`==` and `!=`** — strict typed equality.
- Both operands must be the same type; otherwise `==` is `false` and
  `!=` is `true`.
- `null == null` is `true`.
- Colors are compared as normalized six-digit lowercase hex.
- Numbers are compared by IEEE 754 equality.
- Strings are compared by Unicode codepoint sequence.
- A text in quotes stays a text for == and !=, even if it reads as a colour, so it never equals a colour; the text functions and the colour functions do read it as a colour, and what a text function gives back is a colour if it reads as one. So `trim("#00ff00")` equals `#00ff00`, and `"#00ff00"` does not.
- Lists are compared by reference identity (not deep equality).
- Bools: `true == true`, `false == false`.

**`<`, `>`, `<=`, `>=`** — numeric ordering.
- Both operands must be `number`. If either is not, the result is `false`.

**`in`** — list membership.
- `value in list_expr` returns `true` if `list_expr` evaluates to a
  `list` and any element is `== value` (strict typed).
- If the right side is not a `list`, returns `false`.

#### Logical Operators

**`and`** — short-circuit. If the left operand is falsy (see Bool
Coercion below), return it without evaluating the right operand.
Otherwise return the right operand.

**`or`** — short-circuit. If the left operand is truthy, return it
without evaluating the right operand. Otherwise return the right
operand.

**`not`** — coerce to bool, negate.

#### Ternary

`condition ? true_expr : false_expr`

Evaluate `condition`, coerce to bool. If true, evaluate and return
`true_expr`. Otherwise evaluate and return `false_expr`.
Short-circuit: only one branch is evaluated.

#### Bool Coercion

Used by `not`, `and`, `or`, ternary conditions, `bind.visible`,
`bind.disabled`, and `bind.checked`.

| Value                | Coerces to |
|----------------------|------------|
| `null`               | `false`    |
| `false`              | `false`    |
| `0` (number zero)    | `false`    |
| `""` (empty string)  | `false`    |
| empty list           | `false`    |
| Everything else      | `true`     |

Note: the string `"false"` is truthy (it is a non-empty string). The
string `"0"` is truthy. Only the actual `false` bool and numeric `0`
are falsy.

### Expression Context vs. Text Context

#### Expression Context

The YAML value is parsed directly as an `expr`. No `{{}}` wrapper.

Properties evaluated as expressions:
- `bind.*` — all binding properties
- `condition` — in behavior entries
- `enabled_when` — in actions and menu items
- `checked_when` — in menu items
- `init.*` — panel and dialog initialization
- `foreach.source` — data source for foreach directives
- Effect parameters — values inside `set:`, `if.condition:`,
  `select.target:`, etc.

Example:
```yaml
bind:
  visible: "state.fill_on_top ? state.fill_color != null : state.stroke_color != null"
  disabled: "state.fill_color == null"

init:
  h: "hsb_h(state.fill_on_top ? state.fill_color : state.stroke_color)"

checked_when: 'panel.mode == "hsb"'

enabled_when: "panel.selected_swatches.length > 0"
```

#### Text Context

The YAML value is a plain string with embedded `{{expr}}` regions.
Text outside `{{}}` is literal. Each `{{expr}}` is evaluated and its
result is coerced to a string for interpolation.

Properties evaluated as text:
- `label` / `summary` — human-readable display text
- `description` — documentation text
- `style.*` — CSS-like style values
- `content` — text element content

Example:
```yaml
label: "Library: {{data.swatch_libraries[lib.id].name}}"
style:
  background: "{{theme.colors.window_bg}}"
  border: "1px solid {{theme.colors.border}}"
```

**String coercion for interpolation:**

| Type     | String form          |
|----------|----------------------|
| `bool`   | `"true"` or `"false"`|
| `number` | Decimal notation     |
| `string` | The string itself    |
| `color`  | `"#rrggbb"`          |
| `null`   | `""`  (empty string) |
| `list`   | `"[list]"` (debug)   |

### Expression Error Handling

Expressions must never throw exceptions or crash the application.
All evaluation errors resolve to a default value silently.

| Error condition                        | Result   |
|----------------------------------------|----------|
| Unknown namespace (first path segment) | `null`   |
| Key not found in object                | `null`   |
| Index out of bounds in list            | `null`   |
| Unknown function name                  | `null`   |
| Wrong argument type for function       | `null` or `0` (per function return type) |
| Wrong type for `<`/`>`/`<=`/`>=`      | `false`  |
| Syntax error in expression             | `null`   |

Implementations SHOULD log a warning to the console/debug output for
syntax errors and type mismatches, to aid debugging. They MUST NOT
halt or throw.

### Panel State Lifecycle

Panel-local state (`panel.*`) has scoping and lifecycle rules that
differ from global state (`state.*`).

#### State Scoping

Each panel has its own state scope, keyed by the panel's `id` field
(e.g., `color_panel_content`, `swatches_panel_content`). Panel state
scopes are independent — fields in one panel's state do not collide
with fields in another panel's state, even if they share the same
field names.

When an expression references `panel.x`, the interpreter resolves
`x` from the **active panel's** state scope. The active panel is the
one currently visible in the focused dock group.

#### State Defaults

When a panel is first instantiated (workspace load, or dynamically
added to a dock), its `state` section defaults are written to its
scope. Defaults are applied **once** at creation time, not on every
tab switch.

#### Init Expressions — Reactive

The `init` section defines expressions that are **reactively
evaluated** whenever their dependencies change. They behave like
computed properties, not one-shot assignments.

```yaml
init:
  h: "hsb_h(state.fill_on_top ? state.fill_color : state.stroke_color)"
  s: "hsb_s(state.fill_on_top ? state.fill_color : state.stroke_color)"
```

**Dependency tracking:** When the interpreter evaluates an init
expression, it records every `state.*` path accessed during
evaluation. It subscribes to changes on those paths and
re-evaluates the init expression when any dependency changes.

**Re-evaluation on panel activation:** Init expressions also
re-run when the panel becomes the active tab in its dock group.

**Init does not override explicit state mutations:** If a
`set_panel_state` effect writes to a field that is also defined
in `init`, the explicit mutation takes precedence until the next
dependency change or panel activation triggers re-evaluation.
This allows sliders to override computed values during drag
without the init expression fighting back.

Example flow for the Color panel:
1. User switches to Color tab — init runs, h/s/b computed from
   active color.
2. User drags the H slider — `set_panel_state` writes `h: 180`.
   Init does NOT re-run (no dependency changed).
3. User clicks a swatch — `state.fill_color` changes — init
   re-runs, h/s/b recomputed from the new color.

#### State Persistence Across Tab Switches

Non-init state fields persist when the user switches to a
different panel tab and back. The `mode` field (set by the panel
menu) is state, not init — it survives tab switches.

#### Per-Document State

State fields declared with `per_document: true` are keyed by the
active document ID. When `panel.recent_colors` is accessed, the
interpreter reads from the sub-scope matching the active document.
When the user switches documents, `panel.recent_colors`
automatically reflects the new document's list. If no document is
active, per-document fields resolve to their default value.

At a document switch a per-document field takes the new document's
value, and an `init` row for that field does not re-run: the swap is
the switch's whole effect on it.

#### State Destruction

Panel state is destroyed when the panel is removed from the
workspace (e.g., `close_panel` effect). If the panel is later
re-added (e.g., `show_panel`), it starts fresh with defaults and
init expressions.

#### Lifecycle Summary

| Event                          | Defaults applied? | Init runs? | Non-init state preserved? |
|--------------------------------|-------------------|------------|---------------------------|
| Workspace loads (panel exists) | Yes               | Yes        | N/A (fresh)               |
| Tab switch to this panel       | No                | Yes        | Yes                       |
| Tab switch away from panel     | No                | No         | Yes                       |
| Global state dependency changes | No               | Yes (reactive) | Yes                   |
| Document switch                | No                | Yes, but not a per-document field's row | Yes (per-doc fields swap) |
| Panel closed                   | N/A               | N/A        | State destroyed            |
| Panel re-opened                | Yes               | Yes        | N/A (fresh)               |

### `list_push` Effect

A generic list manipulation effect replacing domain-specific
effects like `push_recent_color`:

```yaml
list_push:
  target: <state_path>          # list to modify (panel.* or active_document.recent_colors)
  value: <expr>                 # value to prepend
  unique: <bool>                # if true, remove existing equal value first (default false)
  max_length: <integer>         # cap list length after push (optional)
```

Semantics: prepend `value` to the front of the list at `target`.
If `unique` is true and the value already exists in the list (by
strict `==`), remove the existing occurrence before prepending.
If `max_length` is set, truncate the list to that length after
the push.

Two target forms, and only these:

* `panel.<key>` writes the ACTIVE panel's scope. With no active panel
  (a menu dispatch), nothing is written.
* `active_document.recent_colors` writes the per-document recent-colour
  list, the one writable `active_document` property
  (`runtime_contexts.yaml`). Any other `active_document.*` target writes
  nothing and is reported as not writable.

There is no `state.*` form. This section said there was until
2026-10-12, and no runner implemented it.

### Expression Conformance Tests

Every interpreter MUST pass a shared test suite. Each test case
specifies an expression string, an input state, and the expected
result value and type. See `workspace/tests/expressions.yaml`.

---

## Runtime Contexts

In addition to `state` (declared reactive variables), `theme` (visual tokens),
and `param` (action/dialog parameters), two runtime contexts provide read-only
properties computed by the renderer engine.

Runtime contexts are declared in a `runtime_contexts` workspace file so the
renderer can validate interpolation expressions at load time.

```yaml
runtime_contexts:
  <namespace>:
    description: <string>
    defaults:                        # values when context is unavailable
      <property>: <value>
    properties:
      <property>:
        type: bool | string | number
        description: <string>
```

### `active_document` — Active Document

Properties of the currently active document tab. When no tab is open
(`active_tab == -1`), all properties resolve to their declared defaults.

| Property | Type | Default | Meaning |
|---|---|---|---|
| `is_modified` | bool | `false` | The active document has unsaved changes |
| `has_filename` | bool | `false` | The active document has been saved to a file at least once |
| `filename` | string | `""` | The active document's filename (empty string if untitled) |
| `any_modified` | bool | `false` | Any open document has unsaved changes |
| `has_selection` | bool | `false` | One or more objects are selected |
| `selection_count` | number | `0` | Number of selected objects |
| `can_undo` | bool | `false` | The undo stack is non-empty |
| `can_redo` | bool | `false` | The redo stack is non-empty |
| `zoom_level` | number | `1.0` | Current zoom factor (1.0 = 100%) |

These properties are not assignable via `set` effects. They are updated
automatically by the renderer when documents are opened, edited, saved,
or closed.

### `workspace` — Workspace State

Properties of the workspace layout system. These are managed by the layout
save/load engine, not by `state` variables.

| Property | Type | Default | Meaning |
|---|---|---|---|
| `has_saved_layout` | bool | `false` | A named layout is currently active (was loaded or saved) |
| `active_layout_name` | string | `""` | Name of the currently active layout (empty if none) |

---

## Saved Layouts (Workspaces)

A workspace layout captures the positions, sizes, and associated state of all
panes, allowing the user to save, switch between, and restore named layouts.

### What gets saved

When a layout is saved (via `save_layout` effect), the following data is
captured for each pane in the container:

```yaml
# Saved layout format (stored in browser localStorage)
<layout_name>:
  panes:
    <pane_id>:
      left: <number>               # x position in pixels
      top: <number>                # y position in pixels
      width: <number>              # width in pixels
      height: <number>             # height in pixels
  state:                           # layout-specific state variables
    <state_key>: <value>
    ...
```

### `layout_state` — declaring layout-specific state

Panes and containers may declare which state variables are part of the
workspace layout using the `layout_state` property:

```yaml
- id: dock_pane
  type: pane
  layout_state: [dock_collapsed, dock_group0_active, dock_group1_active,
                 dock_group0_collapsed, dock_group1_collapsed]
```

When a layout is saved, the current values of all `layout_state` variables
(from all panes in the container) are captured alongside pane positions. When
a layout is loaded, those state variables are restored to their saved values.

State variables NOT listed in any `layout_state` property are considered
app state and are not affected by workspace save/load/reset.

### `default_layouts` — pre-defined layouts

The top-level `default_layouts` section (optional) defines named layouts
that ship with the app. These appear in the Workspace menu alongside
user-saved layouts but cannot be overwritten or deleted.

```yaml
default_layouts:
  <name>:
    panes:
      <pane_id>:
        left: <number>
        top: <number>
        width: <number>
        height: <number>
    state:
      <state_key>: <value>
```

### Storage

The storage backend for saved layouts is implementation-defined. A web
renderer may use browser `localStorage`; a desktop app may use the local
filesystem; a collaborative tool may use a database. The schema defines
only the data format — a map of layout names to layout data — not the
storage mechanism.

The active layout name is tracked by the renderer engine (not as a state
variable) and is used to show a checkmark in the Workspace menu and to
enable the "Revert to Saved" command.

### Workspace menu

The `dynamic: true` property on a submenu signals the renderer to
populate it at runtime. For the Workspace submenu, the renderer:

1. Lists all saved layout names (from localStorage + default_layouts)
2. Shows a checkmark next to the active layout
3. Appends the static menu items (Save As, Reset, Revert) from the YAML

---

## Wireframe Mode Rendering

In wireframe mode, the renderer:

1. Walks the element tree and draws each node as a labeled rectangle, using
   `summary` as the label.
2. Preserves Bootstrap grid proportions — `row`, `col`, `grid`, and `container`
   elements determine rectangle sizes and positions.
3. On click of any rectangle, shows an inspection popover containing:
   - `description` (full English)
   - `behavior` list (events and actions)
   - `style` properties
   - `bind` state bindings
   - `tier` if present

## Normal Mode Rendering

In normal mode, the renderer:

1. Translates `container`/`row`/`col`/`grid` elements to Bootstrap HTML.
2. Renders `pane_system` children as absolutely-positioned `div`s with
   drag and resize handlers.
3. Wires `behavior` entries to JavaScript event listeners that dispatch
   named `actions`.
4. Binds `state` variables to the DOM; updates propagate reactively.
5. Renders `menubar` as a Bootstrap navbar with dropdown menus.
6. Renders `dialogs` as Bootstrap modals, shown on demand.
7. Elements with `tier: 3` are rendered as placeholder boxes.
