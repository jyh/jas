# Smooth tool

> **History.** What jas does is now written in [specification/TOOLS_DRAWING.md](../specification/TOOLS_DRAWING.md). Where the two disagree, that page is right.

The Smooth tool re-fits a segment range of the *selected*
paths through a smoother curve. Drag across a path and the
portion of the path within the influence circle is replaced
with a cubic Bezier spline fitted with a larger error
tolerance (more forgiving than the Pencil tool's default).

**Shortcut:** none by default; invoked from the toolbar.

**Cursor:** crosshair.

## Gestures

- **Press** — snapshots the document. The first smooth pass
  happens immediately at the press location.
- **Drag** — each mousemove re-runs the smooth pass at the
  current cursor position. Continuous dragging incrementally
  refits overlapping regions.
- **Release** — returns to idle; no extra commit needed (the
  drag has been mutating the document in place).
- **Escape** — ends the gesture without undoing. (To undo the
  smoothing, use the app's Undo command — the snapshot from
  mousedown makes this one Undo step.) Choosing another tool
  during the drag does the same.

## Algorithm

A path may be of several pieces: each move begins one, and so does
whatever is drawn right after a close, at the point where the closed
piece began. Steps 1 to 6 are done for each piece by itself, for each
selected unlocked Path element. A piece the cursor does not reach stays
as it is, but for its first move: what is drawn right after a close gets
a move of its own, to the point where the closed piece began, whenever
Smooth, the edit of the Paintbrush or the Path Eraser writes the path
anew, also when that piece itself was not touched. Where the tool
changes nothing, the path stays as it was written.

1. Flatten the piece's commands into a polyline with
   `flatten_with_cmd_map` — one flat point per LineTo,
   `FLATTEN_STEPS` (20) samples per CurveTo / QuadTo — and map
   every flat point through the path's full frame (every
   ancestor's transform and its own), so steps 2–5 run in
   document space, where the path is drawn. The samples are
   uniform in `t`, so the command map carries over unchanged. A
   path whose frame is singular is skipped.
2. Find the piece's first and its last flat point within
   `SMOOTH_SIZE` (default 100 px) of the cursor. The range is
   everything between them, points outside the cursor too.
3. Map the two flat indices back to command indices via the
   parallel cmap. The range never includes the piece's MoveTo:
   it starts at the command after it at the earliest. With
   fewer than two commands in the range there is nothing to do.
4. Collect the flat points of the affected command range,
   prepended with the start-point of the first affected
   command so the refit curve connects seamlessly with the
   prefix.
5. Run `fit_curve(points, SMOOTH_ERROR)`. SMOOTH_ERROR is 8.0,
   a bound for the square of the distance (TOOLS.md, Pencil Tool)
   (twice the Pencil default — Smooth is about simplification,
   not faithful reproduction).
6. Map every control point the fit produced back through the
   frame's inverse (a Bezier's image under an affine map is the
   Bezier of the mapped control points), and replace the
   affected range of commands with that CurveTo chain. The
   piece stays as it was if the refit did not take fewer
   commands than it had (avoids infinite "smoothing" loops on
   already-smooth paths).

Step 3's piece and its move are pinned by
`test_fixtures/gestures/smooth_pieces.json`.

The smooth radius and fit error are both exposed as YAML
parameters so a future panel could wire them to sliders. Both
are document-space distances: a path inside a scaled group is
smoothed with the same tolerance as one at the top level, not
with a tolerance stretched by the group's scale.

## Selection requirement

Smooth only affects paths in the current selection. With no
selection, the tool does nothing — matching the incumbent. This
makes Smooth a targeted tool rather than a "smooth everything
the cursor crosses" free-for-all.

## No overlay

Smooth has no overlay render: the effect is applied directly
to the document so the user sees the geometry update live.

## Known gaps

- **Cursor ring** — the incumbent draws a visible circle around
  the cursor showing the smooth radius. Not currently wired,
  though the workspace state already has `SMOOTH_SIZE` available.
- **Smoothness parameter UI** — SMOOTH_SIZE / SMOOTH_ERROR are
  hard-coded in the YAML's `doc.path.smooth_at_cursor` call.
  A Smooth Tool Options dialog (like the Pencil's) is the
  natural UX but not specified yet.
