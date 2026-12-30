# Anchor-point tools

> **History.** What jas does is now written in [specification/TOOLS_DRAWING.md](../specification/TOOLS_DRAWING.md). Where the two disagree, that page is right.

Three small tools edit the anchors of already-drawn paths. They
complement the Pen tool (which creates paths one anchor at a
time) and the Partial Selection tool (which moves existing
anchors and handles): these three *add*, *remove*, and *toggle*
anchors.

| Tool                  | Shortcut | Does                                   |
|-----------------------|----------|----------------------------------------|
| Add Anchor Point      | `=`      | Click on a segment → insert an anchor  |
| Delete Anchor Point   | `-`      | Click on an anchor → remove it         |
| Anchor Point (Convert)| C        | Click / drag to toggle corner ↔ smooth |

All three operate only on Path elements (not on Line / Rect /
Polygon / Star). All three walk every unlocked, visible Path at any
Group depth and hit a path where it is DRAWN, through its full frame
(see "Where a path is drawn" under the Anchor Point tool).

## Add Anchor Point tool

Click anywhere along a path segment to insert a new anchor
there. The click tolerance is 8 px on the screen, at every zoom.

**Algorithm:**

1. For every unlocked, visible Path in the document (at any Group depth),
   map its commands through the path's full frame into document
   space and compute the closest segment to the cursor there,
   using the `closest_segment_and_t` kernel. The distance is a
   document-space distance. The `t` found on the mapped segment is
   the same `t` on the path's own segment, because an affine map
   takes a segment's point at `t` to its image's point at `t`. (The
   cursor is never mapped into the path's local space instead:
   under a non-uniform scale that changes both the closest `t` and
   the radius.)
2. Keep the globally-closest (path, segment index, t, distance)
   tuple.
3. If the minimum distance exceeds `hit_radius` (8 px), no-op.
4. Otherwise, snapshot the document and call
   `insert_point_in_path` to split the hit segment at `t`. For
   a line segment the split is a straight lerp; for a cubic
   segment it's De Casteljau's algorithm (preserves the curve
   exactly — the two resulting curves trace the same path as
   the original).

**Selection:** a `.all` selection on the path stays `.all`;
partial selections are preserved as-is (the new anchor is
implicitly included since `.all` doesn't track specific CPs).
Partial-with-specific-CPs preservation across insertion is a
future enhancement.

**Scope:** click-to-insert only. the incumbent also supports
Alt+click-to-toggle (covered by the Convert tool now) and
Space+drag-to-reposition the just-inserted anchor; both are
intentionally omitted from the MVP.

## Delete Anchor Point tool

Click on an existing anchor to remove it. The click tolerance
is 8 px. Corner / smooth distinction doesn't matter — any
anchor is deletable.

**Algorithm:**

1. Find the first anchor within `hit_radius` of the cursor across
   all unlocked, visible Paths, at any Group depth, each anchor compared
   where it is drawn.
2. If no anchor is within `hit_radius` (8 px), no-op.
3. Otherwise, snapshot and call `delete_anchor_from_path`:
   - Interior deletion merges the two adjacent segments into
     one, preserving the outer handles (curve+curve → curve;
     line+line → line; mixed → curve with the kept handles).
   - First-anchor deletion promotes the second anchor's
     endpoint into a new MoveTo.
   - Last-anchor deletion trims the trailing segment and
     preserves any trailing ClosePath.
4. If the path would drop below 2 anchors, the whole Path
   element is deleted from the document instead of replaced.

## Anchor Point tool (Convert)

Toggle anchors between corner and smooth, or move a single
handle independently.

**Press-time hit priority (within 8 px):**

1. **Bezier control handle** → `pressed_handle` mode. Remembers
   the handle type (`"in"` or `"out"`) and the anchor index.
   Commit on mouseup moves that handle by the drag delta
   independently (cusp behavior — the opposite handle stays
   put). A sub-0.5-pixel drag is treated as a no-op.
2. **Smooth anchor** → `pressed_smooth` mode. A click collapses
   the smooth anchor into a corner: both handles coincide with
   the anchor position. A drag of more than 3 pixels pulls new
   handles out instead, exactly as from a corner anchor.
3. **Corner anchor** → `pressed_corner` mode. Commit converts
   the corner into a smooth anchor whose out-handle sits at
   the mouseup position; the in-handle is mirrored through the
   anchor. A sub-1-pixel drag is treated as a no-op (a plain
   click on a corner anchor is intentionally unchanged).
4. **Miss** → `idle`, mouseup is a no-op.

**Escape** before the release cancels: back to `idle`, and the
mouseup converts nothing.

**The selection stays as it was.** A conversion selects nothing and
takes nothing out: a path need not be selected to be changed.

**Where a path is drawn.** The probe visits every unlocked, visible
Path at any Group depth, in document order (the first hit is the bottom-most
path), and compares each handle and anchor where it is DRAWN: through
the path's full frame, every ancestor's transform and its own. So a
path inside a scaled or rotated Group is hit at the anchor the user
sees, and nowhere else. A Transformed live element is one element,
and the probe reaches its child only while that element is the
innermost isolation entry, under the frame the element gives its
child. A path whose frame is singular (collapsed to a line or a
point) is skipped, since a drawn point on it cannot be mapped back.
A hidden path is never hit, and neither is a path whose group or
layer is hidden: what the user cannot see, these tools cannot edit.

The commit speaks document space and edits local space. The
corner's release point is mapped back through the inverse frame
before the smooth handles are placed, which is exact because the
mirrored in-handle commutes with any affine map. The handle's drag
is a document-space delta, mapped through the inverse frame's
linear part, as the Partial Selection tool's handle move does. The
thresholds (3 px for a smooth anchor, 1 px for a corner, 0.5 px for a
handle) and the hit radius are pixels of the screen, at every zoom.

**No live preview.** The final document state is computed on
mouseup; the user doesn't see the rearranged handles while
dragging. Matching the incumbent's live-preview is a follow-up.

**State lives on the `anchor_point` tool scope:**

| Key               | Type                      | Meaning                                    |
|-------------------|---------------------------|--------------------------------------------|
| `mode`            | `idle` / `pressed_*`      | Set by `probe_anchor_hit`                  |
| `hit_path`        | Path value (__path__ dict)| Which element the latched hit belongs to  |
| `hit_anchor_idx`  | number                    | Index into `control_points(elem)`          |
| `handle_type`     | `"in"` / `"out"` / `""`   | Only meaningful in `pressed_handle` mode   |

The YAML handler for `on_mouseup` reads these and dispatches
through `doc.path.commit_anchor_edit` which maps each mode to
the matching `Element.convert_*` / `move_path_handle_independent`
kernel call.

## Related tools

- **Pen tool** — creates paths anchor-by-anchor. The three
  tools here edit the result.
- **Partial Selection tool** — moves existing anchors and
  their handles along their current vector. Anchor Point
  *changes* the handle geometry (corner ↔ smooth); Partial
  Selection *translates* whatever geometry is already there.
