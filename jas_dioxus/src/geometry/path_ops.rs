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

use crate::geometry::element::{PathCommand, FLATTEN_STEPS};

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
/// returns `None` and lets callers decide (Eraser treats it as "no
/// more pen motion"; Smooth treats it as origin via unwrap_or).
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

/// Build a parallel array of "pen position before each command" —
/// useful when a kernel needs the start point of any command without
/// re-walking the prefix.
pub fn cmd_start_points(cmds: &[PathCommand]) -> Vec<(f64, f64)> {
    let mut starts = vec![(0.0, 0.0); cmds.len()];
    let mut cur = (0.0, 0.0);
    for (i, cmd) in cmds.iter().enumerate() {
        starts[i] = cur;
        if let Some(pt) = cmd_endpoint(cmd) {
            cur = pt;
        }
    }
    starts
}

/// Start point of the single command at `cmd_idx` — pen position
/// where that command begins. `(0, 0)` when `cmd_idx == 0` or the
/// prior command has no endpoint (ClosePath).
pub fn cmd_start_point(cmds: &[PathCommand], cmd_idx: usize) -> (f64, f64) {
    if cmd_idx == 0 {
        return (0.0, 0.0);
    }
    cmd_endpoint(&cmds[cmd_idx - 1]).unwrap_or((0.0, 0.0))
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

/// Liang-Barsky entry parameter (t_min) for line segment vs
/// axis-aligned rect.
pub fn liang_barsky_t_min(
    x1: f64, y1: f64, x2: f64, y2: f64,
    min_x: f64, min_y: f64, max_x: f64, max_y: f64,
) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let mut t_min = 0.0_f64;
    for &(p, q) in &[
        (-dx, x1 - min_x), (dx, max_x - x1),
        (-dy, y1 - min_y), (dy, max_y - y1),
    ] {
        if p.abs() >= 1e-12 && p < 0.0 {
            t_min = t_min.max(q / p);
        }
    }
    t_min.clamp(0.0, 1.0)
}

/// Liang-Barsky exit parameter (t_max) for line segment vs rect.
pub fn liang_barsky_t_max(
    x1: f64, y1: f64, x2: f64, y2: f64,
    min_x: f64, min_y: f64, max_x: f64, max_y: f64,
) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let mut t_max = 1.0_f64;
    for &(p, q) in &[
        (-dx, x1 - min_x), (dx, max_x - x1),
        (-dy, y1 - min_y), (dy, max_y - y1),
    ] {
        if p.abs() >= 1e-12 && p > 0.0 {
            t_max = t_max.min(q / p);
        }
    }
    t_max.clamp(0.0, 1.0)
}

/// True iff the line segment from (x1, y1) to (x2, y2) intersects
/// the axis-aligned rect `[min_x, max_x] × [min_y, max_y]`. Both
/// endpoints inside-the-rect count as intersecting.
pub fn line_segment_intersects_rect(
    x1: f64, y1: f64, x2: f64, y2: f64,
    min_x: f64, min_y: f64, max_x: f64, max_y: f64,
) -> bool {
    if x1 >= min_x && x1 <= max_x && y1 >= min_y && y1 <= max_y {
        return true;
    }
    if x2 >= min_x && x2 <= max_x && y2 >= min_y && y2 <= max_y {
        return true;
    }
    let mut t_min = 0.0_f64;
    let mut t_max = 1.0_f64;
    let dx = x2 - x1;
    let dy = y2 - y1;
    for &(p, q) in &[
        (-dx, x1 - min_x), (dx, max_x - x1),
        (-dy, y1 - min_y), (dy, max_y - y1),
    ] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t_min = t_min.max(t);
            } else {
                t_max = t_max.min(t);
            }
            if t_min > t_max {
                return false;
            }
        }
    }
    true
}

/// Map a flat-segment index (from flatten_with_cmd_map / equivalent)
/// plus a t-within-that-segment to (command index, t-within-that-command).
/// Used by the Eraser kernel to convert flat hits back to path-level
/// t-values for De Casteljau splitting.
pub fn flat_index_to_cmd_and_t(
    cmds: &[PathCommand], flat_idx: usize, t_on_seg: f64,
) -> (usize, f64) {
    let mut flat_count = 0usize;
    for (cmd_idx, cmd) in cmds.iter().enumerate() {
        let segs = match cmd {
            PathCommand::MoveTo { .. } => 0,
            PathCommand::LineTo { .. } => 1,
            PathCommand::CurveTo { .. } | PathCommand::QuadTo { .. } => {
                FLATTEN_STEPS
            }
            PathCommand::ClosePath => 1,
            _ => 1,
        };
        if segs > 0 && flat_idx < flat_count + segs {
            let local = flat_idx - flat_count;
            let t = (local as f64 + t_on_seg) / segs as f64;
            return (cmd_idx, t.clamp(0.0, 1.0));
        }
        flat_count += segs;
    }
    (cmds.len().saturating_sub(1), 1.0)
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

/// Result of probing a path against an eraser rectangle.
pub struct EraserHit {
    pub first_flat_idx: usize,
    pub last_flat_idx: usize,
    pub entry_t_seg: f64,
    pub entry: (f64, f64),
    pub exit_t_seg: f64,
    pub exit: (f64, f64),
}

/// Find the contiguous range of flattened segments on `flat` that
/// intersect the eraser rect, plus precise entry/exit points via
/// Liang-Barsky. Returns `None` if the path doesn't cross the rect.
pub fn find_eraser_hit(
    flat: &[(f64, f64)],
    min_x: f64, min_y: f64, max_x: f64, max_y: f64,
) -> Option<EraserHit> {
    let mut first_hit: Option<usize> = None;
    let mut last_hit: Option<usize> = None;
    for i in 0..flat.len().saturating_sub(1) {
        let (x1, y1) = flat[i];
        let (x2, y2) = flat[i + 1];
        if line_segment_intersects_rect(
            x1, y1, x2, y2, min_x, min_y, max_x, max_y,
        ) {
            if first_hit.is_none() {
                first_hit = Some(i);
            }
            last_hit = Some(i);
        } else if first_hit.is_some() {
            break;
        }
    }
    let first = first_hit?;
    let last = last_hit.unwrap();
    let (x1, y1) = flat[first];
    let (x2, y2) = flat[first + 1];
    let entry_t_seg =
        if x1 >= min_x && x1 <= max_x && y1 >= min_y && y1 <= max_y {
            0.0
        } else {
            liang_barsky_t_min(x1, y1, x2, y2, min_x, min_y, max_x, max_y)
        };
    let entry = (x1 + entry_t_seg * (x2 - x1), y1 + entry_t_seg * (y2 - y1));
    let (x1, y1) = flat[last];
    let (x2, y2) = flat[last + 1];
    let exit_t_seg =
        if x2 >= min_x && x2 <= max_x && y2 >= min_y && y2 <= max_y {
            1.0
        } else {
            liang_barsky_t_max(x1, y1, x2, y2, min_x, min_y, max_x, max_y)
        };
    let exit = (x1 + exit_t_seg * (x2 - x1), y1 + exit_t_seg * (y2 - y1));
    Some(EraserHit {
        first_flat_idx: first,
        last_flat_idx: last,
        entry_t_seg,
        entry,
        exit_t_seg,
        exit,
    })
}

/// Split a path at the eraser hit, producing one or more sub-paths
/// whose endpoints hug the eraser boundary (curves preserved via
/// De Casteljau). Closed paths are "unwrapped" into a single open
/// path that runs from the exit point around the non-erased
/// portion back to the entry point.
/// Whether an eraser fragment has any length: some command ends away from
/// the fragment's start. A press that lands ON an open path's first point
/// enters the eraser at that point, and the "before the entry" fragment is
/// then `M p L p`, two commands and no length; keeping it left an invisible,
/// zero-length element behind every such erase (PATH_ERASER_TOOL.md
/// § Algorithm, step 6). Mirrors the reference's `_fragment_has_extent`.
fn fragment_has_extent(frag: &[PathCommand]) -> bool {
    let Some(start) = frag.first().and_then(cmd_endpoint) else { return false };
    frag.iter().skip(1).filter_map(cmd_endpoint).any(|p| p != start)
}

pub fn split_path_at_eraser(
    cmds: &[PathCommand],
    hit: &EraserHit,
    is_closed: bool,
) -> Vec<Vec<PathCommand>> {
    let (entry_cmd_idx, entry_t) = flat_index_to_cmd_and_t(
        cmds, hit.first_flat_idx, hit.entry_t_seg);
    let (exit_cmd_idx, exit_t) = flat_index_to_cmd_and_t(
        cmds, hit.last_flat_idx, hit.exit_t_seg);
    let starts = cmd_start_points(cmds);

    if is_closed {
        let drawing_cmds: Vec<(usize, &PathCommand)> = cmds
            .iter()
            .enumerate()
            .filter(|(_, c)| !matches!(c, PathCommand::ClosePath))
            .collect();
        if drawing_cmds.is_empty() {
            return vec![];
        }
        let mut open_cmds: Vec<PathCommand> = Vec::new();
        open_cmds.push(PathCommand::MoveTo { x: hit.exit.0, y: hit.exit.1 });
        if exit_t < 1.0 - 1e-9 {
            let (orig_idx, cmd) = drawing_cmds
                .iter()
                .find(|(i, _)| *i == exit_cmd_idx)
                .unwrap();
            open_cmds.push(exit_cmd(cmd, starts[*orig_idx], exit_t));
        }
        let resume_from = exit_cmd_idx + 1;
        for (orig_idx, cmd) in &drawing_cmds {
            if *orig_idx >= resume_from && *orig_idx < cmds.len() {
                open_cmds.push(**cmd);
            }
        }
        if let Some((_, PathCommand::MoveTo { x, y })) = drawing_cmds.first() {
            open_cmds.push(PathCommand::LineTo { x: *x, y: *y });
        }
        for (orig_idx, cmd) in &drawing_cmds {
            if *orig_idx >= 1 && *orig_idx < entry_cmd_idx {
                open_cmds.push(**cmd);
            }
        }
        if entry_t > 1e-9 {
            open_cmds.push(
                entry_cmd(&cmds[entry_cmd_idx], starts[entry_cmd_idx], entry_t));
        } else {
            open_cmds.push(PathCommand::LineTo {
                x: hit.entry.0, y: hit.entry.1,
            });
        }
        if open_cmds.len() >= 2 {
            vec![open_cmds]
        } else {
            vec![]
        }
    } else {
        let mut part1: Vec<PathCommand> = Vec::new();
        let mut part2: Vec<PathCommand> = Vec::new();
        for cmd in &cmds[..entry_cmd_idx] {
            part1.push(*cmd);
        }
        if entry_t > 1e-9 {
            part1.push(
                entry_cmd(&cmds[entry_cmd_idx], starts[entry_cmd_idx], entry_t));
        } else {
            part1.push(PathCommand::LineTo {
                x: hit.entry.0, y: hit.entry.1,
            });
        }
        part2.push(PathCommand::MoveTo { x: hit.exit.0, y: hit.exit.1 });
        if exit_t < 1.0 - 1e-9 {
            part2.push(
                exit_cmd(&cmds[exit_cmd_idx], starts[exit_cmd_idx], exit_t));
        }
        for cmd in &cmds[exit_cmd_idx + 1..] {
            if !matches!(cmd, PathCommand::ClosePath) {
                part2.push(*cmd);
            }
        }
        let mut result = Vec::new();
        if fragment_has_extent(&part1) {
            result.push(part1);
        }
        if fragment_has_extent(&part2) {
            result.push(part2);
        }
        result
    }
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
    for (i, cmd) in d.iter().enumerate() {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                cx = *x;
                cy = *y;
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
            _ => {}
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
/// a CurveTo, uses `split_cubic` to produce two CurveTos that match
/// the original curve shape, splitting at `t`.
pub fn insert_point_in_path(
    d: &[PathCommand], seg_idx: usize, t: f64,
) -> InsertAnchorResult {
    let mut result = Vec::new();
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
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
                _ => {}
            }
        }
        match cmd {
            PathCommand::MoveTo { x, y } => { cx = *x; cy = *y; }
            PathCommand::LineTo { x, y }
            | PathCommand::CurveTo { x, y, .. } => { cx = *x; cy = *y; }
            _ => {}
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

/// Delete the anchor at `anchor_idx` from `d`. Returns `None` if the
/// result would have < 2 anchors (caller should remove the element
/// entirely).
///
/// Interior deletion merges the two adjacent segments, preserving
/// the outer handles:
/// - curve + curve → single curve keeping (prev.out, next.in)
/// - curve + line  → curve with collapsed outgoing = next endpoint
/// - line  + curve → curve with collapsed incoming = prev endpoint
/// - line  + line  → single line
///
/// Deleting the first anchor (MoveTo) promotes the next command's
/// endpoint to the new MoveTo. Deleting the last anchor trims the
/// trailing segment and preserves any ClosePath that followed.
pub fn delete_anchor_from_path(
    d: &[PathCommand],
    anchor_idx: usize,
) -> Option<Vec<PathCommand>> {
    let anchor_count = d
        .iter()
        .filter(|cmd| {
            matches!(
                cmd,
                PathCommand::MoveTo { .. }
                    | PathCommand::LineTo { .. }
                    | PathCommand::CurveTo { .. }
            )
        })
        .count();

    if anchor_count <= 2 {
        return None;
    }

    // First anchor: promote command[1] into the new MoveTo.
    if anchor_idx == 0 {
        let mut result = Vec::new();
        if d.len() > 1 {
            let (nx, ny) = match d[1] {
                PathCommand::LineTo { x, y } => (x, y),
                PathCommand::CurveTo { x, y, .. } => (x, y),
                _ => return None,
            };
            result.push(PathCommand::MoveTo { x: nx, y: ny });
            for cmd in &d[2..] {
                result.push(*cmd);
            }
        }
        return Some(result);
    }

    // Last anchor: trim the trailing segment, keep any ClosePath.
    let last_cmd_idx = d.len() - 1;
    let effective_last = if matches!(d[last_cmd_idx], PathCommand::ClosePath) {
        if last_cmd_idx > 0 {
            last_cmd_idx - 1
        } else {
            last_cmd_idx
        }
    } else {
        last_cmd_idx
    };
    if anchor_idx == effective_last {
        let mut result: Vec<PathCommand> = d[..anchor_idx].to_vec();
        if effective_last < last_cmd_idx {
            result.push(PathCommand::ClosePath);
        }
        return Some(result);
    }

    // Interior: merge this command with the next.
    let mut result = Vec::new();
    let cmd_at = &d[anchor_idx];
    let cmd_after = &d[anchor_idx + 1];
    for (i, cmd) in d.iter().enumerate() {
        if i == anchor_idx {
            match (cmd_at, cmd_after) {
                (
                    PathCommand::CurveTo { x1, y1, .. },
                    PathCommand::CurveTo { x2, y2, x, y, .. },
                ) => {
                    result.push(PathCommand::CurveTo {
                        x1: *x1,
                        y1: *y1,
                        x2: *x2,
                        y2: *y2,
                        x: *x,
                        y: *y,
                    });
                }
                (
                    PathCommand::CurveTo { x1, y1, .. },
                    PathCommand::LineTo { x, y },
                ) => {
                    result.push(PathCommand::CurveTo {
                        x1: *x1,
                        y1: *y1,
                        x2: *x,
                        y2: *y,
                        x: *x,
                        y: *y,
                    });
                }
                (
                    PathCommand::LineTo { .. },
                    PathCommand::CurveTo { x2, y2, x, y, .. },
                ) => {
                    // Use the previous anchor's position as the new
                    // outgoing handle — matches native behavior.
                    let (px, py) = if anchor_idx > 0 {
                        match d[anchor_idx - 1] {
                            PathCommand::MoveTo { x, y }
                            | PathCommand::LineTo { x, y }
                            | PathCommand::CurveTo { x, y, .. } => (x, y),
                            _ => (0.0, 0.0),
                        }
                    } else {
                        (0.0, 0.0)
                    };
                    result.push(PathCommand::CurveTo {
                        x1: px,
                        y1: py,
                        x2: *x2,
                        y2: *y2,
                        x: *x,
                        y: *y,
                    });
                }
                (
                    PathCommand::LineTo { .. },
                    PathCommand::LineTo { x, y },
                ) => {
                    result.push(PathCommand::LineTo { x: *x, y: *y });
                }
                _ => {
                    // Unhandled pairing — leave a gap.
                }
            }
            continue;
        }
        if i == anchor_idx + 1 {
            continue;
        }
        result.push(*cmd);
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
}
