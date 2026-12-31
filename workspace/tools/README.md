# workspace/tools/

Tool specifications for the vector illustration app. Each `*.yaml` in
this directory defines one tool: its cursor, shortcut, event handlers,
local state, and render overlay.

Tool YAMLs validate against `schema/tool.schema.json`. A canonical
complete example is `selection.yaml`.

## Status

The tool-dispatcher runtime is implemented in the two active apps
(jas_dioxus, JasSwift) and in the two frozen ones (jas_ocaml, jas).
Each app has its own `tool_files` baseline of native tools (Type /
TypeOnPath per NATIVE_BOUNDARY.md §6); every other tool here is
YAML-driven.

The Flask app, the reference renderer, has a dispatcher of its own
(`jas_flask/static/js/engine/tools.mjs`): it reads these files and runs
their handlers over its canvas. It has none of the `doc.pan.*` and
`doc.zoom.*` effects, so the Hand and Zoom tools do not move the view
there.

Adding a new tool spec here does NOT automatically register the
tool — each native app must add the tool kind to its enum/registry
and place it in `workspace/toolbar.yaml`.

## Authoring a tool

1. Create `workspace/tools/<tool_name>.yaml`.
2. Declare `id: <tool_name>` matching the filename stem.
3. Declare any tool-local state slots under `state:`. State is
   namespaced `$tool.<tool_name>.*` in expressions.
4. Write event handlers under `handlers:`. Valid keys per the schema:
   `on_enter`, `on_leave`, `on_mousedown`, `on_mousemove`, `on_mouseup`,
   `on_keydown`, `on_keyup`, `on_wheel`, `on_dblclick`, `on_contextmenu`.
5. Optionally declare an `overlay:` — render spec drawn into the canvas
   overlay layer each frame the `if:` guard is truthy.

## State machine convention

Tools commonly have multiple modes (e.g. idle / drawing / dragging).
Per `FLASK_PARITY.md` §10, encode the state machine as a `mode:` state
slot plus guard conditions in each handler:

```yaml
state:
  # States: idle | drawing | complete
  mode:
    default: "idle"
    enum: [idle, drawing, complete]

handlers:
  on_mousedown:
    - if: "$tool.pen.mode == 'idle'"
      then:
        - set: $tool.pen.mode
          value: "drawing"
        - ...
```

The `# States:` comment documents the valid modes. The `enum:` field
on the state slot is validated at compile time.

## Primitives available in tool expressions

See `FLASK_PARITY.md` §4 for the full list. Tool handlers commonly use:

- `hit_test($event.x, $event.y)` — returns element path or null
- `distance(x1, y1, x2, y2)` — Euclidean distance
- `min`, `max`, `abs`, `floor`, `round` — math basics

## Effects available in tool handlers

Document mutations:
- `doc.snapshot` — start the gesture's one undo step (below)
- `doc.snapshot.restore` — cancel it: back to the document it started from
- `doc.add_element`, `doc.delete_at`, `doc.replace_at`
- `doc.set_attr`, `doc.set_fill`, `doc.set_stroke`
- `doc.translate`, `doc.rotate`, `doc.scale`
- `doc.set_selection`, `doc.toggle_selection`, `doc.clear_selection`,
  `doc.select_in_rect`

State writes: `set:` effect targets any `$state.*`, `$panel.*.*`, or
`$tool.*.*` path.

See `FLASK_PARITY.md` §4 for the complete catalog.

## A pointer gesture is one transaction

A gesture runs from a press to its release. Once one of its handlers has run
`doc.snapshot`, everything the gesture does to the document, over however many
mousemoves, is ONE undo step, committed when the release has run. It is named
for the handler that ran `doc.snapshot`, and it is no step at all when the
document comes out unchanged.

- **Run `doc.snapshot` before the first write**, at the press or at the first
  move that counts as a drag. Without it each write is an undo step of its own.
- **Cancel with `doc.snapshot.restore`**, on Escape and in `on_leave`: the
  document is back as it was at `doc.snapshot`, selection included, and there is
  nothing to undo. Reset the tool's own state beside it, so that the moves and
  the release that follow do nothing. Every tool that writes during the drag
  does this, except Smooth, whose Escape keeps the work (`SMOOTH_TOOL.md`).
- **Leaving the tool ends the gesture** after `on_leave` has run.
- **An edit or a save that arrives during the drag** (a key, a menu) finds the
  drag so far committed as a step and goes after it. The rest of the drag is one
  more step.
- **An undo that arrives during the drag** takes back the drag so far and ends
  it: the handlers still run to the release, for the tool's own state, and what
  they write to the document is taken back.
- A gesture never joins the undo step before it, so two drags are two steps.
- The journal records a drag's moves as one op, their sum.

`test_fixtures/gestures/one_drag_one_step.json` has the cases, and both ports'
gesture runners drive every drag of the gesture corpus in several frames and
check the rule.

## `$event` scope

Populated by the dispatcher before each handler runs:

| Field | Notes |
|---|---|
| `type` | `"mousedown"`, `"mousemove"`, etc. |
| `client_x`, `client_y` | Raw browser coords |
| `x`, `y` | Document coords (after zoom + pan) |
| `target_x`, `target_y` | Local to element under the event |
| `button` | `0` / `1` / `2` for left / middle / right |
| `modifiers` | `.shift`, `.ctrl`, `.alt`, `.meta` booleans |
| `key` | For keyboard events |
| `wheel_delta_x`, `wheel_delta_y` | For wheel events |

Absent fields are `null`; a handler reading `$event.key` during a
mousemove just gets null, not an error.
