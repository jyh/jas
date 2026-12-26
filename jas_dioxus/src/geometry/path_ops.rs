//! Path-level operations: anchor insertion, deletion, handle moves.
//!
//! L2 primitives per NATIVE_BOUNDARY.md §5 — path geometry is
//! shared across vector-illustration apps. These were originally
//! inlined in the deleted
//!   tools/delete_anchor_point_tool.rs
//!   tools/anchor_point_tool.rs
//!   tools/add_anchor_point_tool.rs
//! and moved here when those tools migrated to YAML-driven YamlTool.
//! The `interpreter::effects::doc.path.*` effects call into this
//! module.

use crate::algorithms::fit_curve::fit_curve;
use crate::geometry::element::{flatten_path_commands, path_pieces, PathCommand, FLATTEN_STEPS};

// ---------------------------------------------------------------------------
// A path as it is opened: lines and curves that say all they are
// ---------------------------------------------------------------------------

/// The same path with no command that leans on the one before it: a curve that
/// carries on from the last (`S`, `T`) with its first handle written out, and
/// an arc (`A`) as one cubic for each quarter turn, or part of one.
///
/// Every way into a document reads its paths through this (the SVG reader, and
/// the reader of work saved inside the app), so what draws, selects, dashes,
/// cuts or prints a path never meets one of the three.
pub fn plain_segments(commands: &[PathCommand]) -> Vec<PathCommand> {
    use PathCommand::*;
    let mut out = Vec::with_capacity(commands.len());
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // The last handle of the curve just drawn, if that was a cubic, or a
    // quadratic: each carries on from its own kind alone.
    let (mut cubic, mut quad) = (None, None);
    for &cmd in commands {
        let (from_cubic, from_quad) = (cubic.take(), quad.take());
        let mirrored = |h: Option<(f64, f64)>| h.map_or(at, |(x, y)| (2.0 * at.0 - x, 2.0 * at.1 - y));
        match cmd {
            SmoothCurveTo { x2, y2, x, y } => {
                let (x1, y1) = mirrored(from_cubic);
                cubic = Some((x2, y2));
                out.push(CurveTo { x1, y1, x2, y2, x, y });
            }
            SmoothQuadTo { x, y } => {
                let (x1, y1) = mirrored(from_quad);
                quad = Some((x1, y1));
                out.push(QuadTo { x1, y1, x, y });
            }
            ArcTo { rx, ry, x_rotation, large_arc, sweep, x, y } =>
                out.extend(arc_curves(at, (rx, ry), x_rotation, large_arc, sweep, (x, y))),
            CurveTo { x2, y2, .. } => { cubic = Some((x2, y2)); out.push(cmd); }
            QuadTo { x1, y1, .. } => { quad = Some((x1, y1)); out.push(cmd); }
            MoveTo { .. } | LineTo { .. } | ClosePath => out.push(cmd),
        }
        at = cmd_endpoint(&cmd).unwrap_or(start);
        if matches!(cmd, MoveTo { .. }) { start = at; }
    }
    out
}

/// An arc of an ellipse as cubic curves, one for each quarter turn or part of
/// one (SVG 2, implementation notes B.2). Sizes too small to reach from `from`
/// to `to` are grown until they do; an arc with no size, or that ends where it
/// starts, is the line to its end, as a browser draws it.
fn arc_curves(
    from: (f64, f64), radii: (f64, f64), rotation: f64, large: bool, sweep: bool, to: (f64, f64),
) -> Vec<PathCommand> {
    let line = || vec![PathCommand::LineTo { x: to.0, y: to.1 }];
    let (rx, ry) = (radii.0.abs(), radii.1.abs());
    if rx == 0.0 || ry == 0.0 || from == to { return line(); }
    let (sin, cos) = rotation.to_radians().sin_cos();
    // Half the way from end to end, where the ellipse is a circle of radius 1
    // that stands level.
    let (hx, hy) = ((to.0 - from.0) / 2.0, (to.1 - from.1) / 2.0);
    let (ux, uy) = ((cos * hx + sin * hy) / rx, (cos * hy - sin * hx) / ry);
    let reach = (ux * ux + uy * uy).sqrt();
    // The short way round so large a circle leaves the line by less than a hair
    // of it, and the sums below would lose that hair and more.
    if !large && reach < 1e-7 { return line(); }
    // The centre is `rise` half-ways off the middle, square to the way. Half a
    // turn is its own case: there the last digit of `reach`, which is not the
    // same on every computer, would move the centre by its square root. It is
    // also the arc whose sizes are grown: round the middle, through both ends.
    let half_turn = std::f64::consts::PI;
    let (rise, turn) = if reach > 1.0 - 1e-12 {
        (0.0, half_turn)
    } else {
        let short = 2.0 * reach.asin();
        ((1.0 - reach * reach).sqrt() / reach, if large { 2.0 * half_turn - short } else { short })
    };
    let rise = if large == sweep { -rise } else { rise };
    let (cx, cy) = (-rise * uy, rise * ux);
    let turn = if sweep { turn } else { -turn };
    let pieces = (turn.abs() / (half_turn / 2.0) - 1e-6).ceil().max(1.0);
    let handle = 4.0 / 3.0 * (turn / pieces / 4.0).tan();
    // The point of that circle `i` pieces on from the start, as a direction
    // from the centre, and the place on the page of a point beside it.
    let (sx, sy) = (-ux - cx, -uy - cy);
    let on = |i: f64| {
        let (s, c) = (turn * i / pieces).sin_cos();
        (sx * c - sy * s, sx * s + sy * c)
    };
    let (mx, my) = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let place = |x: f64, y: f64| {
        let (x, y) = ((cx + x) * rx, (cy + y) * ry);
        (mx + cos * x - sin * y, my + sin * x + cos * y)
    };
    let mut out = Vec::new();
    for i in 0..pieces as usize {
        let ((ax, ay), (bx, by)) = (on(i as f64), on(i as f64 + 1.0));
        let (x1, y1) = place(ax - handle * ay, ay + handle * ax);
        let (x2, y2) = place(bx + handle * by, by - handle * bx);
        let (x, y) = if i + 1 == pieces as usize { to } else { place(bx, by) };
        // Sizes past what a number holds draw nothing anyone could see bend.
        if ![x1, y1, x2, y2, x, y].iter().all(|v| v.is_finite()) { return line(); }
        out.push(PathCommand::CurveTo { x1, y1, x2, y2, x, y });
    }
    out
}

/// Return the endpoint of a path command. For `ClosePath` the endpoint
/// is the subpath's start (MoveTo), which this helper doesn't track —
/// returns `None` and lets callers decide.
pub fn cmd_endpoint(cmd: &PathCommand) -> Option<(f64, f64)> {
    match cmd {
        PathCommand::MoveTo { x, y }
        | PathCommand::LineTo { x, y }
        | PathCommand::SmoothQuadTo { x, y } => Some((*x, *y)),
        PathCommand::CurveTo { x, y, .. }
        | PathCommand::SmoothCurveTo { x, y, .. }
        | PathCommand::QuadTo { x, y, .. }
        | PathCommand::ArcTo { x, y, .. } => Some((*x, *y)),
        PathCommand::ClosePath => None,
    }
}

/// Flatten path commands into a polyline with a parallel command-
/// index map. Mirrors the deleted smooth_tool's `flatten_with_cmd_map`:
///   - MoveTo / LineTo / (SmoothQuadTo / SmoothCurveTo / ArcTo
///     treated as LineTo) → one sample at the endpoint
///   - CurveTo / QuadTo → [FLATTEN_STEPS] samples via the Bezier formula
///   - ClosePath → no sample
pub fn flatten_with_cmd_map(
    cmds: &[PathCommand],
) -> (Vec<(f64, f64)>, Vec<usize>) {
    let mut pts = Vec::new();
    let mut map = Vec::new();
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let steps = FLATTEN_STEPS;
    for (cmd_idx, cmd) in cmds.iter().enumerate() {
        match cmd {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => {
                pts.push((*x, *y));
                map.push(cmd_idx);
                cx = *x;
                cy = *y;
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let mt = 1.0 - t;
                    let px = mt.powi(3) * cx
                        + 3.0 * mt.powi(2) * t * x1
                        + 3.0 * mt * t.powi(2) * x2
                        + t.powi(3) * x;
                    let py = mt.powi(3) * cy
                        + 3.0 * mt.powi(2) * t * y1
                        + 3.0 * mt * t.powi(2) * y2
                        + t.powi(3) * y;
                    pts.push((px, py));
                    map.push(cmd_idx);
                }
                cx = *x;
                cy = *y;
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let mt = 1.0 - t;
                    let px = mt.powi(2) * cx + 2.0 * mt * t * x1 + t.powi(2) * x;
                    let py = mt.powi(2) * cy + 2.0 * mt * t * y1 + t.powi(2) * y;
                    pts.push((px, py));
                    map.push(cmd_idx);
                }
                cx = *x;
                cy = *y;
            }
            PathCommand::ClosePath => {}
            _ => {
                let (ex, ey) = cmd_endpoint(cmd).unwrap_or((cx, cy));
                pts.push((ex, ey));
                map.push(cmd_idx);
                cx = ex;
                cy = ey;
            }
        }
    }
    (pts, map)
}

/// One piece of a path (`path_pieces`) as Smooth and the Paintbrush's edit ask it: its
/// commands, its flattened points where they are drawn, and which command each point is of.
pub struct FlatPiece {
    pub cmds: Vec<PathCommand>,
    pub points: Vec<(f64, f64)>,
    pub of: Vec<usize>,
}

/// The pieces of `d`, each flattened by itself. `place` says where a point of the path is
/// drawn.
pub fn flat_pieces(d: &[PathCommand], place: impl Fn((f64, f64)) -> (f64, f64)) -> Vec<FlatPiece> {
    path_pieces(d)
        .into_iter()
        .map(|cmds| {
            let (points, of) = flatten_with_cmd_map(&cmds);
            FlatPiece { points: points.into_iter().map(&place).collect(), cmds, of }
        })
        .collect()
}

impl FlatPiece {
    /// The piece with every command from the one its point `from` is of to the one its point
    /// `to` is of replaced by curves fitted to `through`. The curves begin where the first of
    /// those commands begins. The move that begins the piece is never replaced: from there, the
    /// first command is the one after it.
    ///
    /// `through` and `error` are said where the path is drawn, as `points` is; `place` leads
    /// there from the path's own coordinates, and `back` leads back.
    pub fn refit(
        &self,
        (from, to): (usize, usize),
        through: impl IntoIterator<Item = (f64, f64)>,
        error: f64,
        place: impl Fn((f64, f64)) -> (f64, f64),
        back: impl Fn((f64, f64)) -> (f64, f64),
    ) -> Vec<PathCommand> {
        let (first, last) = (self.of[from].max(1), self.of[to]);
        let mut points = vec![place(cmd_endpoint(&self.cmds[first - 1]).unwrap_or_default())];
        points.extend(through);
        let mut out = self.cmds[..first].to_vec();
        for c in fit_curve(&points, error) {
            let ((x1, y1), (x2, y2), (x, y)) = (back((c.2, c.3)), back((c.4, c.5)), back((c.6, c.7)));
            out.push(PathCommand::CurveTo { x1, y1, x2, y2, x, y });
        }
        out.extend(&self.cmds[last + 1..]);
        out
    }

    /// Whether this piece is closed (`ClosePath` at the end) and the arc
    /// crossing the seam between `lo` and `hi` (`lo <= hi`) is shorter by
    /// flattened length (closing line included) than the arc that does not
    /// cross by more than `1e-9` of the whole ring's perimeter. Ties (within
    /// `1e-9` of the perimeter) go to the non-crossing arc.
    ///
    /// Uses one running left-to-right sum (`hi..last`, closing line, `0..lo`),
    /// matching Swift `FlatPiece.shorterArcCrossesSeam`.
    pub fn shorter_arc_crosses_seam(&self, lo: usize, hi: usize) -> bool {
        if !matches!(self.cmds.last(), Some(PathCommand::ClosePath)) || self.points.len() < 2 {
            return false;
        }
        let seg = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
        let mut direct_len = 0.0;
        for i in lo..hi {
            direct_len += seg(self.points[i], self.points[i + 1]);
        }
        let last = self.points.len() - 1;
        let mut seam_len = 0.0;
        for i in hi..last {
            seam_len += seg(self.points[i], self.points[i + 1]);
        }
        seam_len += seg(self.points[last], self.points[0]);
        for i in 0..lo {
            seam_len += seg(self.points[i], self.points[i + 1]);
        }
        direct_len - seam_len > 1e-9 * (direct_len + seam_len)
    }

    /// Replace the seam-crossing arc (from `hi` across `ClosePath` to `lo`,
    /// with `lo < hi` and `self.of[lo] != self.of[hi]`) on a closed piece with
    /// curves fitted to `through` (which runs in the piece's forward direction,
    /// from `hi` across the seam to `lo`). The returned piece begins with a
    /// `MoveTo` where the kept arc begins, keeps the untouched commands of the
    /// arc from `lo` to `hi`, appends the fitted curves starting from the kept
    /// arc's end, and ends with `ClosePath`.
    pub fn refit_across_seam(
        &self,
        (lo, hi): (usize, usize),
        through: impl IntoIterator<Item = (f64, f64)>,
        error: f64,
        place: impl Fn((f64, f64)) -> (f64, f64),
        back: impl Fn((f64, f64)) -> (f64, f64),
    ) -> Vec<PathCommand> {
        let (c_lo, c_hi) = (self.of[lo], self.of[hi]);
        let at_end = hi + 1 == self.points.len() || self.of[hi + 1] != c_hi;
        let keep_start = c_lo + 1;
        let keep_end = if at_end { c_hi + 1 } else { c_hi };
        let start_pt = cmd_endpoint(&self.cmds[c_lo]).unwrap_or_default();
        let end_pt = cmd_endpoint(&self.cmds[keep_end - 1]).unwrap_or_default();
        let mut points = vec![place(end_pt)];
        points.extend(through);
        let mut out = Vec::with_capacity(1 + (keep_end - keep_start) + 4);
        out.push(PathCommand::MoveTo { x: start_pt.0, y: start_pt.1 });
        out.extend(&self.cmds[keep_start..keep_end]);
        for c in fit_curve(&points, error) {
            let ((x1, y1), (x2, y2), (x, y)) = (back((c.2, c.3)), back((c.4, c.5)), back((c.6, c.7)));
            out.push(PathCommand::CurveTo { x1, y1, x2, y2, x, y });
        }
        out.push(PathCommand::ClosePath);
        out
    }
}

/// Split a cubic Bezier at parameter `t`, producing the two half
/// curves as `PathCommand::CurveTo`. Distinguished from [`split_cubic`]
/// (which returns tuples of plain f64s for different use cases).
pub fn split_cubic_cmd_at(
    p0: (f64, f64),
    x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64,
    t: f64,
) -> (PathCommand, PathCommand) {
    let l = |a: f64, b: f64| a + t * (b - a);
    let ax = l(p0.0, x1); let ay = l(p0.1, y1);
    let bx = l(x1, x2);   let by = l(y1, y2);
    let cx = l(x2, x);    let cy = l(y2, y);
    let dx = l(ax, bx);   let dy = l(ay, by);
    let ex = l(bx, cx);   let ey = l(by, cy);
    let fx = l(dx, ex);   let fy = l(dy, ey);
    (
        PathCommand::CurveTo {
            x1: ax, y1: ay, x2: dx, y2: dy, x: fx, y: fy,
        },
        PathCommand::CurveTo {
            x1: ex, y1: ey, x2: cx, y2: cy, x, y,
        },
    )
}

/// Split a quadratic Bezier at parameter `t`. Same shape as
/// [`split_cubic_cmd_at`] but for `QuadTo`.
pub fn split_quad_cmd_at(
    p0: (f64, f64),
    qx1: f64, qy1: f64, x: f64, y: f64,
    t: f64,
) -> (PathCommand, PathCommand) {
    let l = |a: f64, b: f64| a + t * (b - a);
    let ax = l(p0.0, qx1); let ay = l(p0.1, qy1);
    let bx = l(qx1, x);    let by = l(qy1, y);
    let cx = l(ax, bx);    let cy = l(ay, by);
    (
        PathCommand::QuadTo { x1: ax, y1: ay, x: cx, y: cy },
        PathCommand::QuadTo { x1: bx, y1: by, x, y },
    )
}

/// "First half" of a command truncated at t — used when erasing the
/// tail of a segment.
pub fn entry_cmd(cmd: &PathCommand, start: (f64, f64), t: f64) -> PathCommand {
    match cmd {
        PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
            split_cubic_cmd_at(start, *x1, *y1, *x2, *y2, *x, *y, t).0
        }
        PathCommand::QuadTo { x1, y1, x, y } => {
            split_quad_cmd_at(start, *x1, *y1, *x, *y, t).0
        }
        _ => {
            let end = cmd_endpoint(cmd).unwrap_or(start);
            PathCommand::LineTo {
                x: start.0 + t * (end.0 - start.0),
                y: start.1 + t * (end.1 - start.1),
            }
        }
    }
}

/// "Second half" of a command starting at t — used when resuming
/// path tracing after an erase.
pub fn exit_cmd(cmd: &PathCommand, start: (f64, f64), t: f64) -> PathCommand {
    match cmd {
        PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
            split_cubic_cmd_at(start, *x1, *y1, *x2, *y2, *x, *y, t).1
        }
        PathCommand::QuadTo { x1, y1, x, y } => {
            split_quad_cmd_at(start, *x1, *y1, *x, *y, t).1
        }
        _ => {
            let end = cmd_endpoint(cmd).unwrap_or(start);
            PathCommand::LineTo { x: end.0, y: end.1 }
        }
    }
}

/// The part of the line from `a` to `b` that is inside `rect` (left, top, right, bottom;
/// its edges are inside), as how far along the line it begins and ends. None for a line
/// that misses `rect`, and for one that only touches it in a point.
fn line_inside(a: (f64, f64), b: (f64, f64), rect: (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, a.0 - rect.0), (dx, rect.2 - a.0), (-dy, a.1 - rect.1), (dy, rect.3 - a.1)] {
        if p == 0.0 {
            // The line runs beside this edge: all of it is on one side.
            if q < 0.0 { return None; }
        } else if p < 0.0 {
            from = from.max(q / p);
        } else {
            to = to.min(q / p);
        }
    }
    (from < to).then_some((from, to))
}

/// The commands of a path between two places on it, each place a command and how far
/// along it, as a path that begins with a move.
fn stretch(cmds: &[PathCommand], from: (usize, f64), to: (usize, f64)) -> Vec<PathCommand> {
    let part = |k: usize, a: f64, b: f64| {
        let start = cmd_endpoint(&cmds[k - 1]).unwrap_or_default();
        let cut = if b < 1.0 { entry_cmd(&cmds[k], start, b) } else { cmds[k] };
        if a > 0.0 { exit_cmd(&cut, start, a / b) } else { cut }
    };
    let (x, y) = cmd_endpoint(&part(from.0, 0.0, from.1)).unwrap_or_default();
    let mut out = vec![PathCommand::MoveTo { x, y }];
    for k in from.0..=to.0 {
        let a = if k == from.0 { from.1 } else { 0.0 };
        let b = if k == to.0 { to.1 } else { 1.0 };
        if a < b {
            out.push(part(k, a, b));
        }
    }
    out
}

/// What the eraser leaves of one piece of a path (`path_pieces`): the stretches that were
/// not inside `rect`, each an open path, in the piece's own order. None when nothing of the
/// piece was inside. A stretch no larger than `size`, the eraser at rest, across and down,
/// goes as well: nobody wants the specks beside a cut.
///
/// `place` says where a point of the piece is drawn; `rect` and `size` are said there. A closed piece is
/// cut as a line that comes back to its start, the side its close draws included: the stretch
/// that goes over the start is one stretch, and the last. Where a curve is cut is read off its
/// flattened parts; the curve itself is split, so what is left of it bends as it did.
pub fn erase_piece(
    piece: &[PathCommand],
    place: impl Fn(f64, f64) -> (f64, f64),
    rect: (f64, f64, f64, f64),
    size: f64,
) -> Option<Vec<Vec<PathCommand>>> {
    let start = cmd_endpoint(piece.first()?)?;
    let begin = PathCommand::MoveTo { x: start.0, y: start.1 };
    let mut cmds = piece.to_vec();
    cmds[0] = begin;
    let closed = matches!(cmds.last(), Some(PathCommand::ClosePath));
    if closed {
        cmds.pop();
        // The side the close draws, if it draws one; a move and a close alone are a dot.
        if cmds.len() == 1 || cmds.last().and_then(cmd_endpoint) != Some(start) {
            cmds.push(PathCommand::LineTo { x: start.0, y: start.1 });
        }
    }
    let drawn = |d: &[PathCommand]| -> Vec<(f64, f64)> {
        flatten_path_commands(d).into_iter().map(|(x, y)| place(x, y)).collect()
    };
    let flat = drawn(&cmds);
    // What is under the eraser, line by line, from one place on the piece to another. Where one
    // goes on from the one before, nothing is between them, and that goes below as a speck.
    let mut under: Vec<[(usize, f64); 2]> = Vec::new();
    let mut lines = flat.windows(2);
    for (k, cmd) in cmds.iter().enumerate().skip(1) {
        let parts = match cmd {
            PathCommand::CurveTo { .. } | PathCommand::QuadTo { .. } => FLATTEN_STEPS,
            _ => 1,
        };
        for (i, line) in lines.by_ref().take(parts).enumerate() {
            if let Some((a, b)) = line_inside(line[0], line[1], rect) {
                under.push([a, b].map(|t| (k, (i as f64 + t) / parts as f64)));
            }
        }
    }
    let (first, last) = (under.first()?[0], under.last()?[1]);
    let head = stretch(&cmds, (1, 0.0), first);
    let mut tail = stretch(&cmds, last, (cmds.len() - 1, 1.0));
    let mut kept: Vec<Vec<PathCommand>> =
        under.windows(2).map(|two| stretch(&cmds, two[0][1], two[1][0])).collect();
    if closed {
        tail.extend(&head[1..]);
    } else {
        kept.insert(0, head);
    }
    kept.push(tail);
    kept.retain(|d| {
        let points = drawn(d);
        points.iter().any(|a| points.iter().any(|b| a.0 - b.0 > size || a.1 - b.1 > size))
    });
    Some(kept)
}

/// Linear interpolation — helper used by split_cubic /
/// insert_point_in_path.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + t * (b - a)
}

/// Evaluate a cubic Bezier at parameter `t ∈ [0, 1]`. Returns the
/// (x, y) point on the curve.
pub fn eval_cubic(
    x0: f64, y0: f64,
    x1: f64, y1: f64,
    x2: f64, y2: f64,
    x3: f64, y3: f64,
    t: f64,
) -> (f64, f64) {
    let mt = 1.0 - t;
    let x = mt.powi(3) * x0
        + 3.0 * mt.powi(2) * t * x1
        + 3.0 * mt * t.powi(2) * x2
        + t.powi(3) * x3;
    let y = mt.powi(3) * y0
        + 3.0 * mt.powi(2) * t * y1
        + 3.0 * mt * t.powi(2) * y2
        + t.powi(3) * y3;
    (x, y)
}

/// Evaluate a quadratic Bezier at parameter `t`.
pub fn eval_quad(
    x0: f64, y0: f64,
    x1: f64, y1: f64,
    x2: f64, y2: f64,
    t: f64,
) -> (f64, f64) {
    let mt = 1.0 - t;
    let x = mt * mt * x0 + 2.0 * mt * t * x1 + t * t * x2;
    let y = mt * mt * y0 + 2.0 * mt * t * y1 + t * t * y2;
    (x, y)
}

/// Closest-point projection onto a line segment from (x0, y0) to
/// (x1, y1). Returns (distance, t) where t is clamped to [0, 1].
pub fn closest_on_line(
    x0: f64, y0: f64, x1: f64, y1: f64, px: f64, py: f64,
) -> (f64, f64) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    if len_sq == 0.0 {
        let d = (px - x0).hypot(py - y0);
        return (d, 0.0);
    }
    let t = ((px - x0) * dx + (py - y0) * dy) / len_sq;
    let t = t.clamp(0.0, 1.0);
    let qx = x0 + t * dx;
    let qy = y0 + t * dy;
    let d = (px - qx).hypot(py - qy);
    (d, t)
}

/// Closest-point projection onto a cubic Bezier. Returns
/// (distance, t). Uses a coarse 50-sample pass followed by a
/// trisection refinement over ~20 iterations — sufficient accuracy
/// for interactive-hit-test purposes (native-equivalent).
pub fn closest_on_cubic(
    x0: f64, y0: f64,
    x1: f64, y1: f64,
    x2: f64, y2: f64,
    x3: f64, y3: f64,
    px: f64, py: f64,
) -> (f64, f64) {
    let steps = 50;
    let mut best_dist = f64::INFINITY;
    let mut best_t = 0.0;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let (bx, by) = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t);
        let d = (px - bx).hypot(py - by);
        if d < best_dist {
            best_dist = d;
            best_t = t;
        }
    }
    let mut lo = (best_t - 1.0 / steps as f64).max(0.0);
    let mut hi = (best_t + 1.0 / steps as f64).min(1.0);
    for _ in 0..20 {
        let t1 = lo + (hi - lo) / 3.0;
        let t2 = hi - (hi - lo) / 3.0;
        let (bx1, by1) = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t1);
        let (bx2, by2) = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t2);
        let d1 = (px - bx1).hypot(py - by1);
        let d2 = (px - bx2).hypot(py - by2);
        if d1 < d2 {
            hi = t2;
        } else {
            lo = t1;
        }
    }
    best_t = (lo + hi) / 2.0;
    let (bx, by) = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, best_t);
    best_dist = (px - bx).hypot(py - by);
    (best_dist, best_t)
}

/// Closest-point projection onto a quadratic Bezier. Returns
/// `(distance, t)`. Uses a coarse 50-sample pass followed by 20-iter
/// trisection refinement, matching [`closest_on_cubic`].
pub fn closest_on_quad(
    x0: f64, y0: f64,
    x1: f64, y1: f64,
    x2: f64, y2: f64,
    px: f64, py: f64,
) -> (f64, f64) {
    let steps = 50;
    let mut best_dist = f64::INFINITY;
    let mut best_t = 0.0;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let (bx, by) = eval_quad(x0, y0, x1, y1, x2, y2, t);
        let d = (px - bx).hypot(py - by);
        if d < best_dist {
            best_dist = d;
            best_t = t;
        }
    }
    let mut lo = (best_t - 1.0 / steps as f64).max(0.0);
    let mut hi = (best_t + 1.0 / steps as f64).min(1.0);
    for _ in 0..20 {
        let t1 = lo + (hi - lo) / 3.0;
        let t2 = hi - (hi - lo) / 3.0;
        let (bx1, by1) = eval_quad(x0, y0, x1, y1, x2, y2, t1);
        let (bx2, by2) = eval_quad(x0, y0, x1, y1, x2, y2, t2);
        let d1 = (px - bx1).hypot(py - by1);
        let d2 = (px - bx2).hypot(py - by2);
        if d1 < d2 {
            hi = t2;
        } else {
            lo = t1;
        }
    }
    best_t = (lo + hi) / 2.0;
    let (bx, by) = eval_quad(x0, y0, x1, y1, x2, y2, best_t);
    best_dist = (px - bx).hypot(py - by);
    (best_dist, best_t)
}

/// Split a cubic Bezier at parameter `t`. Returns the two half-cubics
/// as `((a1x, a1y, b1x, b1y, mx, my), (b2x, b2y, a3x, a3y, endX, endY))`
/// — control handles of the first half, then control handles and
/// endpoint of the second half. Start point P0 is implicit.
pub fn split_cubic(
    x0: f64, y0: f64,
    x1: f64, y1: f64,
    x2: f64, y2: f64,
    x3: f64, y3: f64,
    t: f64,
) -> (
    (f64, f64, f64, f64, f64, f64),
    (f64, f64, f64, f64, f64, f64),
) {
    let a1x = lerp(x0, x1, t);
    let a1y = lerp(y0, y1, t);
    let a2x = lerp(x1, x2, t);
    let a2y = lerp(y1, y2, t);
    let a3x = lerp(x2, x3, t);
    let a3y = lerp(y2, y3, t);
    let b1x = lerp(a1x, a2x, t);
    let b1y = lerp(a1y, a2y, t);
    let b2x = lerp(a2x, a3x, t);
    let b2y = lerp(a2y, a3y, t);
    let mx = lerp(b1x, b2x, t);
    let my = lerp(b1y, b2y, t);
    (
        (a1x, a1y, b1x, b1y, mx, my),
        (b2x, b2y, a3x, a3y, x3, y3),
    )
}

/// Find which path segment `(px, py)` is closest to, and the
/// parameter `t` on that segment. Returns `(command_index, t)` — the
/// index refers to the command list position of the LineTo / CurveTo
/// that owns the segment.
pub fn closest_segment_and_t(
    d: &[PathCommand], px: f64, py: f64,
) -> Option<(usize, f64)> {
    let mut best_dist = f64::INFINITY;
    let mut best_seg: usize = 0;
    let mut best_t: f64 = 0.0;
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    for (i, cmd) in d.iter().enumerate() {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                cx = *x;
                cy = *y;
                sx = *x;
                sy = *y;
            }
            PathCommand::LineTo { x, y } => {
                let (dist, t) = closest_on_line(cx, cy, *x, *y, px, py);
                if dist < best_dist {
                    best_dist = dist;
                    best_seg = i;
                    best_t = t;
                }
                cx = *x;
                cy = *y;
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                let (dist, t) = closest_on_cubic(
                    cx, cy, *x1, *y1, *x2, *y2, *x, *y, px, py);
                if dist < best_dist {
                    best_dist = dist;
                    best_seg = i;
                    best_t = t;
                }
                cx = *x;
                cy = *y;
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                let (dist, t) = closest_on_quad(cx, cy, *x1, *y1, *x, *y, px, py);
                if dist < best_dist {
                    best_dist = dist;
                    best_seg = i;
                    best_t = t;
                }
                cx = *x;
                cy = *y;
            }
            PathCommand::ClosePath => {
                if (sx - cx).hypot(sy - cy) > 1e-12 {
                    let (dist, t) = closest_on_line(cx, cy, sx, sy, px, py);
                    if dist < best_dist {
                        best_dist = dist;
                        best_seg = i;
                        best_t = t;
                    }
                }
                cx = sx;
                cy = sy;
            }
            other => {
                if let Some((ex, ey)) = cmd_endpoint(other) {
                    cx = ex;
                    cy = ey;
                }
            }
        }
    }
    if best_dist.is_finite() {
        Some((best_seg, best_t))
    } else {
        None
    }
}

/// Result of [`insert_point_in_path`] — the new command list, the
/// command index of the first half of the split, and the new anchor
/// position.
#[derive(Debug, Clone, PartialEq)]
pub struct InsertAnchorResult {
    pub commands: Vec<PathCommand>,
    pub first_new_idx: usize,
    pub anchor_x: f64,
    pub anchor_y: f64,
}

/// Insert an anchor at parameter `t` along the segment at
/// `seg_idx`. Returns the new command list plus metadata. For a
/// LineTo segment, inserts a LineTo + LineTo (splits at lerp). For
/// a CurveTo, uses `split_cubic`; for a QuadTo, uses `split_quad_cmd_at`;
/// for a ClosePath, inserts a LineTo at the split point before ClosePath.
pub fn insert_point_in_path(
    d: &[PathCommand], seg_idx: usize, t: f64,
) -> InsertAnchorResult {
    let mut result = Vec::new();
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut first_new_idx = 0;
    let mut anchor_x = 0.0;
    let mut anchor_y = 0.0;
    for (i, cmd) in d.iter().enumerate() {
        if i == seg_idx {
            match cmd {
                PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                    let (
                        (a1x, a1y, b1x, b1y, mx, my),
                        (b2x, b2y, a3x, a3y, ex, ey),
                    ) = split_cubic(cx, cy, *x1, *y1, *x2, *y2, *x, *y, t);
                    first_new_idx = result.len();
                    anchor_x = mx;
                    anchor_y = my;
                    result.push(PathCommand::CurveTo {
                        x1: a1x, y1: a1y, x2: b1x, y2: b1y,
                        x: mx, y: my,
                    });
                    result.push(PathCommand::CurveTo {
                        x1: b2x, y1: b2y, x2: a3x, y2: a3y,
                        x: ex, y: ey,
                    });
                    cx = *x;
                    cy = *y;
                    continue;
                }
                PathCommand::QuadTo { x1, y1, x, y } => {
                    let (q1, q2) = split_quad_cmd_at((cx, cy), *x1, *y1, *x, *y, t);
                    first_new_idx = result.len();
                    if let Some((mx, my)) = cmd_endpoint(&q1) {
                        anchor_x = mx;
                        anchor_y = my;
                    }
                    result.push(q1);
                    result.push(q2);
                    cx = *x;
                    cy = *y;
                    continue;
                }
                PathCommand::LineTo { x, y } => {
                    let mx = lerp(cx, *x, t);
                    let my = lerp(cy, *y, t);
                    first_new_idx = result.len();
                    anchor_x = mx;
                    anchor_y = my;
                    result.push(PathCommand::LineTo { x: mx, y: my });
                    result.push(PathCommand::LineTo { x: *x, y: *y });
                    cx = *x;
                    cy = *y;
                    continue;
                }
                PathCommand::ClosePath => {
                    let mx = lerp(cx, sx, t);
                    let my = lerp(cy, sy, t);
                    first_new_idx = result.len();
                    anchor_x = mx;
                    anchor_y = my;
                    result.push(PathCommand::LineTo { x: mx, y: my });
                    result.push(PathCommand::ClosePath);
                    cx = sx;
                    cy = sy;
                    continue;
                }
                _ => {}
            }
        }
        match cmd {
            PathCommand::MoveTo { x, y } => { cx = *x; cy = *y; sx = *x; sy = *y; }
            PathCommand::ClosePath => { cx = sx; cy = sy; }
            other => {
                if let Some((ex, ey)) = cmd_endpoint(other) {
                    cx = ex;
                    cy = ey;
                }
            }
        }
        result.push(*cmd);
    }
    InsertAnchorResult {
        commands: result,
        first_new_idx,
        anchor_x,
        anchor_y,
    }
}

fn is_anchor_cmd(cmd: &PathCommand) -> bool {
    matches!(
        cmd,
        PathCommand::MoveTo { .. }
            | PathCommand::LineTo { .. }
            | PathCommand::CurveTo { .. }
            | PathCommand::QuadTo { .. }
    )
}

fn pen_before(d: &[PathCommand], idx: usize) -> (f64, f64) {
    let (mut px, mut py) = (0.0_f64, 0.0_f64);
    let (mut sx, mut sy) = (0.0_f64, 0.0_f64);
    for c in &d[..idx] {
        match c {
            PathCommand::MoveTo { x, y } => { px = *x; py = *y; sx = *x; sy = *y; }
            PathCommand::ClosePath => { px = sx; py = sy; }
            other => {
                if let Some((ex, ey)) = cmd_endpoint(other) {
                    px = ex;
                    py = ey;
                }
            }
        }
    }
    (px, py)
}

fn merge_segments(
    prev_pt: (f64, f64),
    cmd_at: &PathCommand,
    cmd_after: &PathCommand,
) -> PathCommand {
    if let (PathCommand::LineTo { .. }, PathCommand::LineTo { x, y }) = (cmd_at, cmd_after) {
        return PathCommand::LineTo { x: *x, y: *y };
    }
    let (px, py) = prev_pt;
    let (c1x, c1y) = match cmd_at {
        PathCommand::CurveTo { x1, y1, .. } => (*x1, *y1),
        PathCommand::QuadTo { x1, y1, .. } => (
            px + (2.0 / 3.0) * (*x1 - px),
            py + (2.0 / 3.0) * (*y1 - py),
        ),
        _ => (px, py),
    };
    let (c2x, c2y, ex, ey) = match cmd_after {
        PathCommand::CurveTo { x2, y2, x, y, .. } => (*x2, *y2, *x, *y),
        PathCommand::QuadTo { x1, y1, x, y } => (
            *x + (2.0 / 3.0) * (*x1 - *x),
            *y + (2.0 / 3.0) * (*y1 - *y),
            *x,
            *y,
        ),
        PathCommand::LineTo { x, y } => (*x, *y, *x, *y),
        _ => (px, py, px, py),
    };
    PathCommand::CurveTo {
        x1: c1x,
        y1: c1y,
        x2: c2x,
        y2: c2y,
        x: ex,
        y: ey,
    }
}

fn is_segment_cmd(cmd: &PathCommand) -> bool {
    matches!(
        cmd,
        PathCommand::LineTo { .. }
            | PathCommand::CurveTo { .. }
            | PathCommand::QuadTo { .. }
    )
}

/// Delete the anchor at `anchor_idx` from `d`. Returns `None` if the
/// result would have < 2 anchors (caller should remove the element
/// entirely).
///
/// A subpath that falls below 2 distinct anchors is removed whole (with its
/// `ClosePath`), leaving other subpaths intact. In a closed subpath whose
/// closing segment returns to the starting `MoveTo`, start and closing
/// return count as one anchor and deleting either joins the last segment
/// to the first by their outer handles.
pub fn delete_anchor_from_path(
    d: &[PathCommand],
    anchor_idx: usize,
) -> Option<Vec<PathCommand>> {
    if anchor_idx >= d.len() || !is_anchor_cmd(&d[anchor_idx]) {
        return Some(d.to_vec());
    }

    let mut s_start = anchor_idx;
    while s_start > 0 && !matches!(d[s_start], PathCommand::MoveTo { .. }) {
        s_start -= 1;
    }
    let mut s_end = anchor_idx + 1;
    while s_end < d.len() && !matches!(d[s_end], PathCommand::MoveTo { .. }) {
        s_end += 1;
    }

    let sub = &d[s_start..s_end];
    let local_idx = anchor_idx - s_start;
    let sub_anchors: Vec<usize> = sub
        .iter()
        .enumerate()
        .filter_map(|(i, c)| if is_anchor_cmd(c) { Some(i) } else { None })
        .collect();

    let has_close = matches!(sub.last(), Some(PathCommand::ClosePath));
    let mut closed_return = false;
    if has_close && sub_anchors.len() >= 2 && sub_anchors[sub_anchors.len() - 1] == sub.len() - 2 {
        if let PathCommand::MoveTo { x: sx, y: sy } = sub[0] {
            let last_cmd = &sub[sub_anchors[sub_anchors.len() - 1]];
            if is_segment_cmd(last_cmd) {
                if let Some((lx, ly)) = cmd_endpoint(last_cmd) {
                    if (lx - sx).hypot(ly - sy) <= 1e-6 {
                        closed_return = true;
                    }
                }
            }
        }
    }

    let effective_count = sub_anchors.len() - usize::from(closed_return);
    let last_anchor_idx = *sub_anchors.last().unwrap_or(&0);
    let new_sub: Vec<PathCommand> = if effective_count <= 2 {
        Vec::new()
    } else if closed_return && (local_idx == 0 || local_idx == last_anchor_idx) {
        let first_seg = &sub[1];
        let last_seg = &sub[last_anchor_idx];
        if is_segment_cmd(first_seg) {
            if let Some((nx, ny)) = cmd_endpoint(first_seg) {
                let prev_pt = pen_before(sub, last_anchor_idx);
                let merged_close = merge_segments(prev_pt, last_seg, first_seg);
                let mut out = Vec::with_capacity(sub.len().saturating_sub(1));
                out.push(PathCommand::MoveTo { x: nx, y: ny });
                out.extend_from_slice(&sub[2..last_anchor_idx]);
                out.push(merged_close);
                out.extend_from_slice(&sub[last_anchor_idx + 1..]);
                out
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    } else if local_idx == 0 && matches!(sub[0], PathCommand::MoveTo { .. }) {
        if sub.len() > 1 && is_segment_cmd(&sub[1]) {
            if let Some((nx, ny)) = cmd_endpoint(&sub[1]) {
                let mut out = Vec::with_capacity(sub.len() - 1);
                out.push(PathCommand::MoveTo { x: nx, y: ny });
                out.extend_from_slice(&sub[2..]);
                out
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    } else if local_idx == last_anchor_idx
        || (local_idx + 1 < sub.len()
            && matches!(
                sub[local_idx + 1],
                PathCommand::ClosePath | PathCommand::MoveTo { .. }
            ))
    {
        let mut out = sub[..local_idx].to_vec();
        out.extend_from_slice(&sub[local_idx + 1..]);
        out
    } else {
        let cmd_at = &sub[local_idx];
        let cmd_after = &sub[local_idx + 1];
        if is_segment_cmd(cmd_at) && is_segment_cmd(cmd_after) {
            let merged = merge_segments(pen_before(sub, local_idx), cmd_at, cmd_after);
            let mut out = sub[..local_idx].to_vec();
            out.push(merged);
            out.extend_from_slice(&sub[local_idx + 2..]);
            out
        } else {
            let mut out = sub[..local_idx].to_vec();
            out.extend_from_slice(&sub[local_idx + 1..]);
            out
        }
    };

    let mut result = Vec::with_capacity(s_start + new_sub.len() + (d.len() - s_end));
    result.extend_from_slice(&d[..s_start]);
    result.extend_from_slice(&new_sub);
    result.extend_from_slice(&d[s_end..]);
    if result.iter().filter(|cmd| is_anchor_cmd(cmd)).count() < 2 {
        return None;
    }
    Some(result)
}

// ── Path ↔ PolygonSet adapters ──
//
// Blob Brush's commit path needs to hand PathElem geometry to the
// `algorithms/boolean` module (which speaks in `PolygonSet` / `Ring`
// terms) and then convert the unioned / subtracted result back to
// `Vec<PathCommand>` for the new element's `d` field. The algorithm
// module is deliberately geometry-only (per its own doc comment);
// this pair is the element-level bridge.
//
// `PolygonSet` is `Vec<Ring>`, `Ring` is `Vec<(f64, f64)>` — same
// shape as `flatten_path_to_rings`, which we reuse verbatim for the
// forward direction. The reverse direction emits
// `MoveTo` + LineTos + `ClosePath` per ring.

/// Flatten a `PathCommand` list to the `PolygonSet` shape expected by
/// `algorithms::boolean`. Alias for `flatten_path_to_rings`, named to
/// match BLOB_BRUSH_TOOL.md §Commit pipeline.
pub fn path_to_polygon_set(
    d: &[PathCommand],
) -> Vec<Vec<(f64, f64)>> {
    crate::geometry::element::flatten_path_to_rings(d)
}

/// Emit a `PathCommand` list from a `PolygonSet`. One
/// `MoveTo` + LineTos + `ClosePath` subpath per ring. Rings with
/// fewer than 3 vertices are dropped (a 1- or 2-vertex "ring" has
/// no interior).
pub fn polygon_set_to_path(
    ps: &[Vec<(f64, f64)>],
) -> Vec<PathCommand> {
    let mut out = Vec::new();
    for ring in ps {
        if ring.len() < 3 {
            continue;
        }
        out.push(PathCommand::MoveTo { x: ring[0].0, y: ring[0].1 });
        for &(x, y) in &ring[1..] {
            out.push(PathCommand::LineTo { x, y });
        }
        out.push(PathCommand::ClosePath);
    }
    out
}

/// Push a `PolygonSet` through an affine matrix, vertex by vertex.
///
/// The Blob Brush merge needs this because its two inputs live in different
/// spaces: the swept region arrives in DOCUMENT space from the point buffer,
/// while an element's `d` is in the element's own LOCAL space, related to the
/// document by `common.transform`. Comparing them raw makes the merge match
/// on where the artwork is STORED rather than where it is DRAWN.
/// Ring order and vertex order are preserved; a mirroring matrix flips
/// winding, which the boolean layer re-derives, so nothing here depends on it.
/// See BLOB_BRUSH_TOOL.md §Transform.
pub fn transform_polygon_set(
    ps: &[Vec<(f64, f64)>],
    t: &crate::geometry::element::Transform,
) -> Vec<Vec<(f64, f64)>> {
    ps.iter()
        .map(|ring| ring.iter().map(|&(x, y)| t.apply_point(x, y)).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[(f64, f64)]) -> Vec<PathCommand> {
        points.iter().enumerate()
            .map(|(i, &(x, y))| if i == 0 { PathCommand::MoveTo { x, y } } else { PathCommand::LineTo { x, y } })
            .collect()
    }

    fn erase(d: &[PathCommand], rect: (f64, f64, f64, f64)) -> Option<Vec<Vec<PathCommand>>> {
        erase_piece(d, |x, y| (x, y), rect, 4.0)
    }

    /// The edges of the eraser are inside it; a point on one is not enough to cut there.
    /// Twin of Swift `theEraserCutsBesideItsEdgeAndNotAtACorner`.
    #[test]
    fn the_eraser_cuts_beside_its_edge_and_not_at_a_corner() {
        let l = line(&[(0.0, 10.0), (30.0, 10.0)]);
        let cut = Some(vec![line(&[(0.0, 10.0), (10.0, 10.0)]), line(&[(20.0, 10.0), (30.0, 10.0)])]);
        assert_eq!(erase(&l, (10.0, 10.0, 20.0, 14.0)), cut);
        assert_eq!(erase(&l, (10.0, 6.0, 20.0, 10.0)), cut);
        assert_eq!(erase(&l, (10.0, 10.5, 20.0, 14.0)), None);
        assert_eq!(erase(&l, (10.0, 6.0, 20.0, 9.5)), None);
        assert_eq!(erase(&l, (30.0, 6.0, 34.0, 14.0)), None, "the line's end is on the eraser's edge, and nothing of it inside");
        assert_eq!(erase(&line(&[(0.0, 0.0), (20.0, 20.0)]), (10.0, 0.0, 20.0, 10.0)), None, "the line goes through the eraser's corner alone");
        // A cut that ends at a corner of the path: the corner is said once, whichever way the path runs.
        let corner = (10.0, 8.0, 20.0, 12.0);
        assert_eq!(erase(&line(&[(0.0, 10.0), (20.0, 10.0), (40.0, 30.0)]), corner),
            Some(vec![line(&[(0.0, 10.0), (10.0, 10.0)]), line(&[(20.0, 10.0), (40.0, 30.0)])]));
        assert_eq!(erase(&line(&[(40.0, 30.0), (20.0, 10.0), (0.0, 10.0)]), corner),
            Some(vec![line(&[(40.0, 30.0), (20.0, 10.0)]), line(&[(10.0, 10.0), (0.0, 10.0)])]));
    }

    /// What is left of a touched piece and is no larger than the eraser, across and down, goes with
    /// the cut. Twin of Swift `theEraserLeavesNothingSmallerThanItself`.
    #[test]
    fn the_eraser_leaves_nothing_smaller_than_itself() {
        let (across, down) = (line(&[(0.0, 0.0), (30.0, 0.0)]), line(&[(0.0, 0.0), (0.0, 30.0)]));
        assert_eq!(erase(&across, (4.0, -2.0, 8.0, 2.0)), Some(vec![line(&[(8.0, 0.0), (30.0, 0.0)])]));
        assert_eq!(erase(&down, (-2.0, 4.0, 2.0, 8.0)), Some(vec![line(&[(0.0, 8.0), (0.0, 30.0)])]));
        assert_eq!(erase(&across, (4.5, -2.0, 8.5, 2.0)), Some(vec![line(&[(0.0, 0.0), (4.5, 0.0)]), line(&[(8.5, 0.0), (30.0, 0.0)])]));
        assert_eq!(erase(&down, (-2.0, 4.5, 2.0, 8.5)), Some(vec![line(&[(0.0, 0.0), (0.0, 4.5)]), line(&[(0.0, 8.5), (0.0, 30.0)])]));
        assert_eq!(erase(&line(&[(30.0, 0.0), (0.0, 0.0)]), (4.5, -2.0, 8.5, 2.0)),
            Some(vec![line(&[(30.0, 0.0), (8.5, 0.0)]), line(&[(4.5, 0.0), (0.0, 0.0)])]), "the size is asked both ways along a line");
        // Two cuts, and the speck between them.
        assert_eq!(erase(&line(&[(0.0, 20.0), (21.0, -1.0), (42.0, 20.0)]), (0.0, 0.0, 42.0, 4.0)),
            Some(vec![line(&[(0.0, 20.0), (16.0, 4.0)]), line(&[(26.0, 4.0), (42.0, 20.0)])]));
        assert_eq!(erase(&across, (-2.0, -2.0, 32.0, 2.0)), Some(vec![]), "all of it");
    }

    /// A dot, a move and a close alone, is taken by an eraser over it. Commands that do not begin
    /// with a move, and a close alone, are no reason to stop. Twin of Swift `theEraserTakesADot`.
    #[test]
    fn the_eraser_takes_a_dot() {
        let close = PathCommand::ClosePath;
        let over = (3.0, 3.0, 7.0, 7.0);
        assert_eq!(erase(&[PathCommand::MoveTo { x: 5.0, y: 5.0 }, close], over), Some(vec![]));
        assert_eq!(erase(&[PathCommand::MoveTo { x: 9.0, y: 9.0 }, close], over), None);
        assert_eq!(erase(&[close], over), None);
        let curve = PathCommand::CurveTo { x1: -1.0, y1: 1.0, x2: -3.0, y2: 3.0, x: -5.0, y: 5.0 };
        for first in [PathCommand::LineTo { x: -5.0, y: 5.0 }, curve] {
            assert_eq!(erase(&[first, PathCommand::LineTo { x: 15.0, y: 5.0 }], over),
                Some(vec![line(&[(-5.0, 5.0), (3.0, 5.0)]), line(&[(7.0, 5.0), (15.0, 5.0)])]));
        }
    }

    fn cubic_chain() -> Vec<PathCommand> {
        vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::CurveTo {
                x1: 10.0, y1: 0.0, x2: 20.0, y2: 0.0, x: 30.0, y: 0.0,
            },
            PathCommand::CurveTo {
                x1: 40.0, y1: 0.0, x2: 50.0, y2: 0.0, x: 60.0, y: 0.0,
            },
            PathCommand::CurveTo {
                x1: 70.0, y1: 0.0, x2: 80.0, y2: 0.0, x: 90.0, y: 0.0,
            },
        ]
    }

    // ---- Projection distances must not overflow ----
    //
    // All SIX projection distances in this file come from `f64::hypot`
    // (`grep -c hypot` over the non-comment lines of geometry/path_ops.rs = 6:
    // two in `closest_on_line`, four in `closest_on_cubic`). The naive
    // `(dx*dx + dy*dy).sqrt()` squares first, so at coordinates above ~1e154
    // every distance saturates to +inf — and `closest_on_cubic` then compares
    // +inf against +inf, which makes its coarse-scan and trisection branches
    // take the wrong side. Mirrored by JasSwift's
    // `closestOnLine*DoesNotOverflow` / `closestOnCubic*DoesNotOverflow`.
    //
    // These four tests are the FAST-suite copy; the cross-language pin is the
    // `path_project` corpus family (test_fixtures/algorithms/path_project.json),
    // whose `cubic_overflow_point_above_middle` vector is what individually
    // discriminates each of the six sites in both ports.
    //
    // `closest_on_cubic_does_not_overflow` alone pins only two of the four
    // cubic sites, and that is worth remembering: it puts the true answer at
    // t = 0, which is also where two of the saturating failure modes land
    // (`best_t` starts at 0.0, so a saturating coarse scan never updates it,
    // and a saturating `d2` collapses the trisection onto lo = 0). Hence
    // `closest_on_cubic_point_above_middle_does_not_overflow` below, whose
    // answer is t = 0.5 — far from both.

    #[test]
    fn closest_on_line_degenerate_segment_does_not_overflow() {
        // Zero-length segment at the origin: distance is |p| = 1.414e200.
        let (d, t) = closest_on_line(0.0, 0.0, 0.0, 0.0, 1e200, 1e200);
        assert!(d.is_finite());
        assert!((d - 1.4142135623730951e200).abs() / 1.4142135623730951e200 < 1e-12);
        assert_eq!(t, 0.0);
    }

    #[test]
    fn closest_on_line_projected_distance_does_not_overflow() {
        // Segment (0,0)-(1e100,0); the point sits above its midpoint, 1e200 away.
        let (d, t) = closest_on_line(0.0, 0.0, 1e100, 0.0, 5e99, 1e200);
        assert!(d.is_finite());
        assert!((d - 1e200).abs() / 1e200 < 1e-12);
        assert!((t - 0.5).abs() < 1e-9);
    }

    #[test]
    fn closest_on_cubic_does_not_overflow() {
        // A cubic tracing the straight line (0,0)-(1e200,0). The point is
        // 1e200 directly above the START, so the closest t is 0 and the
        // distance is 1e200. With saturating distances, no coarse sample beats
        // the initial +inf and the trisection walks `lo` up instead of pulling
        // `hi` down, so t lands near the far end of the first bracket (0.02).
        let (d, t) = closest_on_cubic(
            0.0, 0.0, 1e200 / 3.0, 0.0, 2e200 / 3.0, 0.0, 1e200, 0.0, 0.0, 1e200,
        );
        assert!(d.is_finite());
        assert!((d - 1e200).abs() / 1e200 < 1e-6);
        assert!(t < 1e-5);
    }

    #[test]
    fn closest_on_cubic_point_above_middle_does_not_overflow() {
        // Same cubic, but the point sits 1e200 above the MIDDLE, so the answer
        // is t = 0.5 and the distance is 1e200. Observed values with one
        // saturating site at a time (each reverted on its own):
        //   coarse-scan `d`  -> t = 0.0199969927, d = 1.1092e200 (11% high)
        //   trisection `d1`  -> t = 0.5199939854
        //   trisection `d2`  -> t = 0.4800060146
        //   final `best_dist`-> d = +inf
        // The `t` assertion is what catches the first three: its 1e-4 bound is
        // 200x tighter than the smallest of their t deviations (0.0199939854).
        // The fourth is caught by `is_finite`. Do not lean on the distance
        // bound alone — for the `d1`/`d2` mutations the relative distance error
        // is only 1.9986e-4, barely past 1e-4.
        let (d, t) = closest_on_cubic(
            0.0, 0.0, 1e200 / 3.0, 0.0, 2e200 / 3.0, 0.0, 1e200, 0.0, 5e199, 1e200,
        );
        assert!(d.is_finite());
        assert!((d - 1e200).abs() / 1e200 < 1e-4);
        assert!((t - 0.5).abs() < 1e-4);
    }

    #[test]
    fn delete_interior_anchor_merges_curves() {
        let result = delete_anchor_from_path(&cubic_chain(), 2).unwrap();
        assert_eq!(result.len(), 3);
        if let PathCommand::CurveTo { x1, y1, x2, y2, x, y } = result[2] {
            assert_eq!(x1, 40.0);
            assert_eq!(y1, 0.0);
            assert_eq!(x2, 80.0);
            assert_eq!(y2, 0.0);
            assert_eq!(x, 90.0);
            assert_eq!(y, 0.0);
        } else {
            panic!("expected CurveTo");
        }
    }

    #[test]
    fn delete_first_anchor_promotes_next() {
        let result = delete_anchor_from_path(&cubic_chain(), 0).unwrap();
        assert_eq!(result.len(), 3);
        if let PathCommand::MoveTo { x, y } = result[0] {
            assert_eq!(x, 30.0);
            assert_eq!(y, 0.0);
        } else {
            panic!("expected MoveTo");
        }
    }

    #[test]
    fn delete_last_anchor_trims_tail() {
        let result = delete_anchor_from_path(&cubic_chain(), 3).unwrap();
        assert_eq!(result.len(), 3);
        if let PathCommand::CurveTo { x, y, .. } = result[2] {
            assert_eq!(x, 60.0);
            assert_eq!(y, 0.0);
        } else {
            panic!("expected CurveTo");
        }
    }

    #[test]
    fn delete_rejects_two_anchor_path() {
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::CurveTo {
                x1: 10.0, y1: 0.0, x2: 20.0, y2: 0.0, x: 30.0, y: 0.0,
            },
        ];
        assert!(delete_anchor_from_path(&cmds, 0).is_none());
        assert!(delete_anchor_from_path(&cmds, 1).is_none());
    }

    #[test]
    fn delete_interior_lines_merges_to_single_line() {
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 50.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ];
        let result = delete_anchor_from_path(&cmds, 1).unwrap();
        assert_eq!(result.len(), 2);
        if let PathCommand::LineTo { x, y } = result[1] {
            assert_eq!(x, 100.0);
            assert_eq!(y, 0.0);
        }
    }

    #[test]
    fn delete_preserves_closepath_after_last_trim() {
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 10.0 },
            PathCommand::LineTo { x: 0.0, y: 10.0 },
            PathCommand::ClosePath,
        ];
        // Delete the third anchor (index 3, LineTo to 0,10).
        let result = delete_anchor_from_path(&cmds, 3).unwrap();
        // Should still be closed.
        assert!(matches!(result.last().unwrap(), PathCommand::ClosePath));
    }

    // ── Path ↔ PolygonSet adapter tests ──

    #[test]
    fn path_to_polygon_set_single_square() {
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 10.0 },
            PathCommand::LineTo { x: 0.0, y: 10.0 },
            PathCommand::ClosePath,
        ];
        let ps = path_to_polygon_set(&cmds);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].len(), 4);
        assert_eq!(ps[0][0], (0.0, 0.0));
        assert_eq!(ps[0][2], (10.0, 10.0));
    }

    #[test]
    fn path_to_polygon_set_multiple_subpaths() {
        // Two disjoint triangles.
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 0.0 },
            PathCommand::LineTo { x: 5.0, y: 10.0 },
            PathCommand::ClosePath,
            PathCommand::MoveTo { x: 20.0, y: 0.0 },
            PathCommand::LineTo { x: 30.0, y: 0.0 },
            PathCommand::LineTo { x: 25.0, y: 10.0 },
            PathCommand::ClosePath,
        ];
        let ps = path_to_polygon_set(&cmds);
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].len(), 3);
        assert_eq!(ps[1].len(), 3);
        assert_eq!(ps[0][0], (0.0, 0.0));
        assert_eq!(ps[1][0], (20.0, 0.0));
    }

    #[test]
    fn polygon_set_to_path_single_ring() {
        let ps = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]];
        let cmds = polygon_set_to_path(&ps);
        // 4-vertex ring → MoveTo + 3 LineTo + ClosePath = 5 commands.
        assert_eq!(cmds.len(), 5);
        assert!(matches!(cmds[0], PathCommand::MoveTo { x, y } if x == 0.0 && y == 0.0));
        assert!(matches!(cmds[4], PathCommand::ClosePath));
    }

    /// What a path opens as is the shared pair's (`foreign_curves.svg` and its
    /// twin). An arc past what a number holds is in no file a browser reads.
    #[test]
    fn an_arc_past_what_a_number_holds_is_the_line_to_its_end() {
        let from = PathCommand::MoveTo { x: 0.0, y: 0.0 };
        for r in [1e200, 1e308, f64::INFINITY, f64::NAN] {
            for large_arc in [false, true] {
                let arc = PathCommand::ArcTo { rx: r, ry: r, x_rotation: 0.0, large_arc, sweep: true, x: 10.0, y: 0.0 };
                assert_eq!(plain_segments(&[from, arc]), [from, PathCommand::LineTo { x: 10.0, y: 0.0 }], "{r} {large_arc}");
            }
        }
    }

    #[test]
    fn polygon_set_to_path_drops_degenerate_rings() {
        // Two rings: one valid, one 2-point (degenerate).
        let ps = vec![
            vec![(0.0, 0.0), (10.0, 0.0), (5.0, 10.0)],
            vec![(20.0, 0.0), (30.0, 0.0)], // only 2 points
        ];
        let cmds = polygon_set_to_path(&ps);
        // Only the valid ring should emit commands: MoveTo + 2 LineTo + Close.
        assert_eq!(cmds.len(), 4);
    }

    #[test]
    fn polygon_set_roundtrip_through_path() {
        // Square → polygon → path → polygon should survive intact.
        let cmds = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 10.0 },
            PathCommand::LineTo { x: 0.0, y: 10.0 },
            PathCommand::ClosePath,
        ];
        let ps1 = path_to_polygon_set(&cmds);
        let cmds2 = polygon_set_to_path(&ps1);
        let ps2 = path_to_polygon_set(&cmds2);
        assert_eq!(ps1, ps2);
    }

    fn cmd_from_json(c: &serde_json::Value) -> PathCommand {
        match c["op"].as_str().unwrap() {
            "M" => PathCommand::MoveTo {
                x: c["x"].as_f64().unwrap(),
                y: c["y"].as_f64().unwrap(),
            },
            "L" => PathCommand::LineTo {
                x: c["x"].as_f64().unwrap(),
                y: c["y"].as_f64().unwrap(),
            },
            "C" => PathCommand::CurveTo {
                x1: c["x1"].as_f64().unwrap(),
                y1: c["y1"].as_f64().unwrap(),
                x2: c["x2"].as_f64().unwrap(),
                y2: c["y2"].as_f64().unwrap(),
                x: c["x"].as_f64().unwrap(),
                y: c["y"].as_f64().unwrap(),
            },
            "Q" => PathCommand::QuadTo {
                x1: c["x1"].as_f64().unwrap(),
                y1: c["y1"].as_f64().unwrap(),
                x: c["x"].as_f64().unwrap(),
                y: c["y"].as_f64().unwrap(),
            },
            "Z" => PathCommand::ClosePath,
            other => panic!("unexpected op {other:?}"),
        }
    }

    fn assert_cmds_close(got: &[PathCommand], want: &[PathCommand], label: &str, tol: f64) {
        assert_eq!(got.len(), want.len(), "{label}: len {} != {}", got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            match (g, w) {
                (PathCommand::MoveTo { x: gx, y: gy }, PathCommand::MoveTo { x: wx, y: wy })
                | (PathCommand::LineTo { x: gx, y: gy }, PathCommand::LineTo { x: wx, y: wy }) => {
                    assert!((gx - wx).abs() < tol && (gy - wy).abs() < tol, "{label}[{i}]: {g:?} != {w:?}");
                }
                (
                    PathCommand::QuadTo { x1: gx1, y1: gy1, x: gx, y: gy },
                    PathCommand::QuadTo { x1: wx1, y1: wy1, x: wx, y: wy },
                ) => {
                    assert!(
                        (gx1 - wx1).abs() < tol && (gy1 - wy1).abs() < tol
                            && (gx - wx).abs() < tol && (gy - wy).abs() < tol,
                        "{label}[{i}]: {g:?} != {w:?}"
                    );
                }
                (
                    PathCommand::CurveTo { x1: gx1, y1: gy1, x2: gx2, y2: gy2, x: gx, y: gy },
                    PathCommand::CurveTo { x1: wx1, y1: wy1, x2: wx2, y2: wy2, x: wx, y: wy },
                ) => {
                    assert!(
                        (gx1 - wx1).abs() < tol && (gy1 - wy1).abs() < tol
                            && (gx2 - wx2).abs() < tol && (gy2 - wy2).abs() < tol
                            && (gx - wx).abs() < tol && (gy - wy).abs() < tol,
                        "{label}[{i}]: {g:?} != {w:?}"
                    );
                }
                (PathCommand::ClosePath, PathCommand::ClosePath) => {}
                _ => panic!("{label}[{i}]: {g:?} != {w:?}"),
            }
        }
    }

    #[test]
    fn path_anchor_ops_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/path_anchor_ops.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid path_anchor_ops.json");

        for case in data["delete_cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let cmds: Vec<PathCommand> = case["commands"].as_array().unwrap().iter().map(cmd_from_json).collect();
            let anchor_idx = case["anchor_idx"].as_u64().unwrap() as usize;
            let got = delete_anchor_from_path(&cmds, anchor_idx);
            if case["expect"].is_null() {
                assert!(got.is_none(), "{name}: expected None, got {got:?}");
            } else {
                let got_cmds = got.unwrap_or_else(|| panic!("{name}: unexpectedly returned None"));
                let want: Vec<PathCommand> = case["expect"].as_array().unwrap().iter().map(cmd_from_json).collect();
                assert_cmds_close(&got_cmds, &want, name, 1e-6);
            }
        }

        for case in data["closest_and_insert_cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let cmds: Vec<PathCommand> = case["commands"].as_array().unwrap().iter().map(cmd_from_json).collect();
            let click = case["click"].as_array().unwrap();
            let (px, py) = (click[0].as_f64().unwrap(), click[1].as_f64().unwrap());
            let (seg_idx, t) = closest_segment_and_t(&cmds, px, py)
                .unwrap_or_else(|| panic!("{name}: closest_segment_and_t returned None"));
            let want_seg = case["expect_seg_idx"].as_u64().unwrap() as usize;
            let want_t = case["expect_t"].as_f64().unwrap();
            assert_eq!(seg_idx, want_seg, "{name}: seg_idx");
            assert!((t - want_t).abs() < 1e-4, "{name}: t={t}, expected {want_t}");
            let ins = insert_point_in_path(&cmds, seg_idx, t);
            let want_first = case["expect_first_new_idx"].as_u64().unwrap() as usize;
            assert_eq!(ins.first_new_idx, want_first, "{name}: first_new_idx");
            let wa = case["expect_anchor"].as_array().unwrap();
            let (wx, wy) = (wa[0].as_f64().unwrap(), wa[1].as_f64().unwrap());
            assert!(
                (ins.anchor_x - wx).abs() < 1e-2 && (ins.anchor_y - wy).abs() < 1e-2,
                "{name}: anchor=({}, {}), expected ({wx}, {wy})",
                ins.anchor_x,
                ins.anchor_y
            );
            let want: Vec<PathCommand> = case["expect_commands"].as_array().unwrap().iter().map(cmd_from_json).collect();
            assert_cmds_close(&ins.commands, &want, name, 1e-2);
        }
    }
}
