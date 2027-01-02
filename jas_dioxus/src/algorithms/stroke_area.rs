//! The area that a line covers when it is stroked, as an outline whose curves
//! are curves (specification/STROKES.md, *Outline Stroke*).
//!
//! Each side of the line gives a strip, each corner a wedge, each free end a
//! cap. The area is the union of them all, which `outline_boolean` makes. The
//! two long edges of a curve's strip are no cubics; they are drawn as cubics
//! that leave them nowhere further than [`FINE`], or a fiftieth of half the
//! width if that is less.
//!
//! Mirrors `JasSwift/Sources/Algorithms/StrokeArea.swift`.

use super::boolean::PolyFillRule;
use super::outline::*;
use super::outline_boolean::{region, Whose, TOUCH};
use super::outline_tidy::without_idle;
use crate::geometry::element::{path_pieces, LineCap, LineJoin, PathCommand, Transform};

/// How far the edge of a strip may lie from where it should, in points.
const FINE: f64 = 0.01;

/// What a line is drawn with.
#[derive(Debug, Clone, Copy)]
pub struct Pen {
    pub width: f64,
    pub join: LineJoin,
    pub miter: f64,
}

/// A line: its sides, whether the last is joined to the first, and the cap of
/// its two ends, which a closed one does not use. One without sides is a dot
/// `at` a place, turned `way`.
#[derive(Debug, Clone)]
pub struct Drawn {
    pub sides: Vec<Side>,
    pub closed: bool,
    pub cap: LineCap,
    pub at: Pt,
    pub way: Pt,
}

/// The lines of a path, a line for each piece. A piece that goes nowhere is a
/// dot; a mere `M` is nothing.
pub fn lines_of(path: &[PathCommand], cap: LineCap) -> Vec<Drawn> {
    path_pieces(path).iter().filter(|piece| piece.len() > 1).filter_map(|piece| {
        let (sides, closed) = piece_sides(piece);
        let at = match piece[0] {
            PathCommand::MoveTo { x, y } => (x, y),
            _ => sides.first()?.a,
        };
        Some(Drawn { sides: if closed { closed_ring(sides) } else { sides }, closed, cap, at, way: (1.0, 0.0) })
    }).collect()
}

/// How long a side is: a line exactly, a curve as its 20 chords (STROKES.md,
/// *How a path is measured*).
struct Measured {
    side: Side,
    /// The length up to the end of each chord.
    upto: Vec<f64>,
}

impl Measured {
    fn new(side: Side) -> Self {
        let n = if side.is_straight() { 1 } else { 20 };
        let mut upto = Vec::with_capacity(n);
        let (mut from, mut long) = (side.a, 0.0);
        for i in 1..=n {
            let to = if i == n { side.b } else { side.at(i as f64 / n as f64) };
            long += dist(from, to);
            upto.push(long);
            from = to;
        }
        Measured { side, upto }
    }
    fn long(&self) -> f64 {
        self.upto[self.upto.len() - 1]
    }
    /// The t of the place `s` along it.
    fn place(&self, s: f64) -> f64 {
        let i = self.upto.iter().position(|u| *u > s).unwrap_or(self.upto.len() - 1);
        let before = if i == 0 { 0.0 } else { self.upto[i - 1] };
        let share = if self.upto[i] > before { ((s - before) / (self.upto[i] - before)).clamp(0.0, 1.0) } else { 0.0 };
        (i as f64 + share) / self.upto.len() as f64
    }
}

/// More dashes or stamps of a brush than this are not joined: the time grows
/// with their square, and these take some seconds (STROKES.md, Outline Stroke).
pub(crate) const MOST_PIECES: usize = 5_000;

/// About how many dashes `pattern` makes of `lines`.
pub fn dash_count(lines: &[Drawn], pattern: &[f64]) -> f64 {
    let long: f64 = lines.iter().flat_map(|l| &l.sides).map(|s| Measured::new(*s).long()).sum();
    let period: f64 = pattern.iter().sum();
    if period > 1e-9 { long / period * pattern.len() as f64 / 2.0 } else { 0.0 }
}

/// The dashes of `line`, whose pattern begins `offset` inside itself. A dash of
/// length 0 is a dot, turned along the line. On a closed line a dash that
/// reaches the end goes on in the one that begins there.
pub fn dashes(line: &Drawn, pattern: &[f64], offset: f64) -> Vec<Drawn> {
    const NONE: f64 = 1e-9;
    let pattern = if pattern.len() % 2 == 1 { [pattern, pattern].concat() } else { pattern.to_vec() };
    let period: f64 = pattern.iter().sum();
    if !(period > NONE) || !offset.is_finite() || line.sides.is_empty() {
        return vec![line.clone()];
    }
    let parts: Vec<Measured> = line.sides.iter().map(|s| Measured::new(*s)).filter(|m| m.long() > NONE).collect();
    if parts.is_empty() {
        return vec![line.clone()];
    }
    let mut begins = vec![0.0];
    for m in &parts {
        begins.push(begins[begins.len() - 1] + m.long());
    }
    let total = begins[parts.len()];
    let (mut i, mut left) = (0, offset.rem_euclid(period));
    while left >= pattern[i] && left > 0.0 {
        left -= pattern[i];
        i = (i + 1) % pattern.len();
    }
    let mut spans: Vec<(f64, f64)> = Vec::new();
    let mut at = -left;
    while at < total - NONE {
        let end = at + pattern[i];
        if i % 2 == 0 {
            spans.push((at.max(0.0), end.min(total)));
        }
        at = end;
        i = (i + 1) % pattern.len();
    }
    let between = |from: f64, to: f64| -> Vec<Side> {
        parts.iter().zip(&begins).filter_map(|(m, b)| {
            let (s0, s1) = ((from - b).max(0.0), (to - b).min(m.long()));
            if s1 - s0 <= NONE {
                return None;
            }
            let (t0, t1) = (if s0 <= NONE { 0.0 } else { m.place(s0) }, if s1 >= m.long() - NONE { 1.0 } else { m.place(s1) });
            Some(if t0 == 0.0 && t1 == 1.0 { m.side } else { m.side.part(t0, t1) })
        }).collect()
    };
    let whole = spans.len() == 1 && spans[0].0 <= NONE && spans[0].1 >= total - NONE;
    if whole {
        return vec![line.clone()];
    }
    let mut out: Vec<Drawn> = spans.iter().map(|&(from, to)| {
        let sides = between(from, to);
        let (at, way) = sides.first().map(|s| (s.a, (1.0, 0.0))).unwrap_or_else(|| {
            let k = begins.iter().rposition(|b| *b <= from).unwrap_or(0).min(parts.len() - 1);
            let t = parts[k].place(from - begins[k]);
            let v = parts[k].side.speed(t);
            let fast = dot(v, v).sqrt();
            (parts[k].side.at(t), if fast > 0.0 { scaled(v, 1.0 / fast) } else { (1.0, 0.0) })
        });
        Drawn { sides, closed: false, cap: line.cap, at, way }
    }).collect();
    if line.closed && out.len() > 1 && spans[0].0 <= NONE && spans[spans.len() - 1].1 >= total - NONE
        && !out[0].sides.is_empty() && !out[out.len() - 1].sides.is_empty()
    {
        let first = out.remove(0);
        let last = out.len() - 1;
        out[last].sides.extend(first.sides);
    }
    out
}

fn scaled(p: Pt, by: f64) -> Pt {
    (p.0 * by, p.1 * by)
}

/// (−sin θ, cos θ) for the direction θ of `d`, which has length 1.
fn normal(d: Pt) -> Pt {
    (-d.1, d.0)
}

/// The direction in which a side leaves its beginning. None for a side whose
/// points are all one.
fn way_out(s: &Side) -> Option<Pt> {
    let near = 1e-9 * (1.0 + s.hull().size());
    let seen = s.h.map_or([s.b, s.b, s.b], |(h1, h2)| [h1, h2, s.b]);
    seen.into_iter().find(|p| dist(*p, s.a) > near).map(|p| scaled(sub(p, s.a), 1.0 / dist(p, s.a)))
}

/// The direction in which it arrives at its end.
fn way_in(s: &Side) -> Option<Pt> {
    way_out(&s.reversed()).map(|d| scaled(d, -1.0))
}

/// The second derivative of a curve at `t`.
fn bend(s: &Side, t: f64) -> Pt {
    let Some((h1, h2)) = s.h else { return (0.0, 0.0) };
    let (p, q) = (add(sub(h2, scaled(h1, 2.0)), s.a), add(sub(s.b, scaled(h2, 2.0)), h1));
    scaled(lerp(p, q, t), 6.0)
}

/// How fast the edge at the distance `by` runs along with the curve, times the
/// square of the curve's speed: below 0 where the curve turns so tightly that
/// the edge runs backwards.
fn pace(s: &Side, t: f64, by: f64) -> f64 {
    let v = s.speed(t);
    dot(v, v) - by * cross(v, bend(s, t)) / dot(v, v).sqrt().max(1e-300)
}

/// The places between its ends where a curve turns as tightly as the pen is
/// wide to one side: there its edge has a point, and no cubic goes over it.
fn points_of_the_edge(s: &Side, half: f64) -> Vec<f64> {
    const N: usize = 32;
    let mut found = Vec::new();
    for by in [half, -half] {
        let at = |i: usize| i as f64 / N as f64;
        for i in 0..N {
            let (mut lo, mut hi) = (at(i), at(i + 1));
            let low = pace(s, lo, by) < 0.0;
            if low == (pace(s, hi, by) < 0.0) {
                continue;
            }
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                if (pace(s, mid, by) < 0.0) == low { lo = mid } else { hi = mid }
            }
            found.push((lo + hi) / 2.0);
        }
    }
    found.retain(|t| *t > 1e-6 && *t < 1.0 - 1e-6);
    found.sort_by(f64::total_cmp);
    found.dedup_by(|a, b| *a - *b < 1e-6);
    found
}

/// The edge of a curve at the distance `by` along its normal, as one cubic,
/// and how far it strays. It leaves and arrives as the edge does; how far its
/// handles reach is told by the curvature there, and then both are stretched
/// alike until the middle is right.
fn edge(s: &Side, by: f64, out: Pt, into: Pt) -> (Side, f64) {
    let (a, b) = (add(s.a, scaled(normal(out), by)), add(s.b, scaled(normal(into), by)));
    let chord = dist(a, b) / 3.0;
    let reach = |t: f64, d: Pt| {
        let v = s.speed(t);
        let fast = dot(v, v);
        if fast.sqrt() <= 1e-9 * (1.0 + chord) { scaled(d, chord) } else { scaled(d, pace(s, t, by) / fast.sqrt() / 3.0) }
    };
    let (d0, d1) = (reach(0.0, out), reach(1.0, into));
    let true_at = |t: f64| {
        let v = s.speed(t);
        let fast = dot(v, v).sqrt();
        let way = if fast > 0.0 { scaled(v, 1.0 / fast) } else { out };
        (add(s.at(t), scaled(normal(way), by)), way)
    };
    let pull = sub(d0, d1);
    let long = dot(pull, pull);
    let mut stretch = 1.0;
    if long > 1e-12 {
        let wanted = dot(sub(true_at(0.5).0, lerp(a, b, 0.5)), pull) / (0.375 * long);
        if (0.5..=2.0).contains(&wanted) {
            stretch = wanted;
        }
    }
    let made = Side::curve(a, add(a, scaled(d0, stretch)), sub(b, scaled(d1, stretch)), b);
    let strays = [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875].into_iter().fold(0.0, |w: f64, t| {
        let (p, way) = true_at(t);
        w.max(dot(sub(made.at(t), p), normal(way)).abs())
    });
    (made, strays)
}

/// The ring round what the pen covers along a side, without its ends.
fn strips(s: &Side, half: f64, out: &mut Vec<Outline>) {
    let (Some(d0), Some(d1)) = (way_out(s), way_in(s)) else { return };
    if s.is_straight() {
        let n = scaled(normal(d0), half);
        out.push(Outline::from_points(&[add(s.a, n), add(s.b, n), sub(s.b, n), sub(s.a, n)], PolyFillRule::NonZero));
        return;
    }
    let mut cuts = vec![0.0];
    cuts.extend(points_of_the_edge(s, half));
    cuts.push(1.0);
    for w in cuts.windows(2) {
        let whole = w[0] == 0.0 && w[1] == 1.0;
        let part = if whole { *s } else { s.part(w[0], w[1]) };
        strip(&part, half, if w[0] == 0.0 { Some(d0) } else { None }, if w[1] == 1.0 { Some(d1) } else { None }, 0, out);
    }
}

fn strip(s: &Side, half: f64, out: Option<Pt>, into: Option<Pt>, depth: usize, found: &mut Vec<Outline>) {
    let (Some(d0), Some(d1)) = (out.or_else(|| way_out(s)), into.or_else(|| way_in(s))) else { return };
    let ((right, r), (left, l)) = (edge(s, half, d0, d1), edge(s, -half, d0, d1));
    // Not more than a little over a quarter of the way round in one piece.
    if depth < 10 && (r.max(l) > FINE.min(half / 50.0) || dot(d0, d1) < -0.1) {
        let (first, second) = s.split(0.5);
        let v = s.speed(0.5);
        let fast = dot(v, v).sqrt();
        let between = (fast > 1e-9).then(|| scaled(v, 1.0 / fast));
        strip(&first, half, Some(d0), between, depth + 1, found);
        strip(&second, half, between, Some(d1), depth + 1, found);
        return;
    }
    let ring = [right, Side::line(right.b, left.b), left.reversed(), Side::line(left.a, right.a)];
    found.push(Outline::non_zero(vec![ring.into_iter().filter(|s| !s.is_nothing()).collect()]));
}

/// The arc round `c` from `c` + `from` to `c` + `to`, the way that is not
/// longer than half a turn; `turn` says which when both are as long.
fn arc(c: Pt, from: Pt, to: Pt, turn: f64) -> Vec<Side> {
    let (sin, cos) = (cross(from, to), dot(from, to));
    let mut angle = sin.atan2(cos);
    if angle.abs() > std::f64::consts::PI - 1e-9 {
        angle = std::f64::consts::PI.copysign(turn);
    }
    let n = (angle.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
    let step = angle / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |i: usize| {
        if i == n {
            return to;
        }
        let (s, c) = (step * i as f64).sin_cos();
        (from.0 * c - from.1 * s, from.0 * s + from.1 * c)
    };
    (0..n).map(|i| {
        let (p, q) = (at(i), at(i + 1));
        Side::curve(add(c, p), add(c, add(p, scaled(normal(p), k))), add(c, sub(q, scaled(normal(q), k))), add(c, q))
    }).collect()
}

/// What fills the corner at `p` between a side that arrives along `d0` and one
/// that leaves along `d1`.
fn corner(p: Pt, d0: Pt, d1: Pt, pen: &Pen, out: &mut Vec<Outline>) {
    let half = pen.width / 2.0;
    let (sin, cos) = (cross(d0, d1), dot(d0, d1));
    if sin.abs() < 1e-7 && cos > 0.0 {
        return;
    }
    // The open side of the corner is the one that the line turns away from.
    let side = if sin > 0.0 { -half } else { half };
    let (u0, u1) = (scaled(normal(d0), side), scaled(normal(d1), side));
    let (a, b) = (add(p, u0), add(p, u1));
    match pen.join {
        LineJoin::Round => {
            let mut ring = arc(p, u0, u1, -side);
            ring.push(Side::line(b, p));
            ring.push(Side::line(p, a));
            out.push(Outline::non_zero(vec![ring]));
        }
        // The point of a mitre is 1/cos(half the turn) half widths away.
        LineJoin::Miter if 1.0 + cos > 1e-9 && 2.0 / (1.0 + cos) <= pen.miter * pen.miter => {
            let tip = add(p, scaled(add(u0, u1), 1.0 / (1.0 + cos)));
            out.push(Outline::from_points(&[p, a, tip, b], PolyFillRule::NonZero));
        }
        _ => out.push(Outline::from_points(&[p, a, b], PolyFillRule::NonZero)),
    }
}

/// The cap on an end at `p`, from which the line goes the other way than `d`.
fn cap(p: Pt, d: Pt, cap: LineCap, half: f64, out: &mut Vec<Outline>) {
    let n = scaled(normal(d), half);
    let (right, left) = (add(p, n), sub(p, n));
    match cap {
        LineCap::Butt => {}
        LineCap::Square => {
            let far = scaled(d, half);
            out.push(Outline::from_points(&[right, left, add(left, far), add(right, far)], PolyFillRule::NonZero));
        }
        LineCap::Round => {
            let far = scaled(d, half);
            let mut ring = arc(p, n, far, -1.0);
            ring.extend(arc(p, far, scaled(n, -1.0), -1.0));
            ring.push(Side::line(left, right));
            out.push(Outline::non_zero(vec![ring]));
        }
    }
}

/// The pieces whose union is the area of a line.
fn pieces(line: &Drawn, pen: &Pen, out: &mut Vec<Outline>) {
    let half = pen.width / 2.0;
    let sides: Vec<(&Side, Pt, Pt)> = line.sides.iter().filter_map(|s| Some((s, way_out(s)?, way_in(s)?))).collect();
    let (Some(first), Some(last)) = (sides.first(), sides.last()) else {
        cap(line.at, scaled(line.way, -1.0), line.cap, half, out);
        cap(line.at, line.way, line.cap, half, out);
        return;
    };
    for (s, _, _) in &sides {
        strips(s, half, out);
        for t in s.folds() {
            // A curve that turns back on its own line has a corner there.
            let (before, after) = s.split(t);
            if let (Some(d0), Some(d1)) = (way_in(&before), way_out(&after)) {
                corner(s.at(t), d0, d1, pen, out);
            }
        }
    }
    for w in sides.windows(2) {
        corner(w[1].0.a, w[0].2, w[1].1, pen, out);
    }
    if line.closed {
        corner(first.0.a, last.2, first.1, pen, out);
    } else {
        cap(first.0.a, scaled(first.1, -1.0), line.cap, half, out);
        cap(last.0.b, last.2, line.cap, half, out);
    }
}

/// What a stroke covers.
#[derive(Debug, Clone, Default)]
pub struct Covering {
    /// The shapes whose union is the line: [`strokes`], or the outline of a
    /// width profile.
    pub line: Vec<Outline>,
    /// Where the line may be; None for everywhere.
    pub within: Option<Outline>,
    /// Where it may not be.
    pub without: Vec<Outline>,
    /// What is joined to it after that: the filled arrowheads.
    pub beside: Vec<Outline>,
}

/// The shapes whose union is the area of the lines.
pub fn strokes(lines: &[Drawn], pen: &Pen) -> Vec<Outline> {
    let mut all = Vec::new();
    for line in lines {
        pieces(line, pen, &mut all);
    }
    all.retain(|o| !o.is_empty());
    all
}

/// The area of a stroke of about the width `width`, without idle anchors. None
/// when there is nothing, or when it lies farther out than can be reckoned.
///
/// The arithmetic calls two places one that are nearer than a hundredth of a
/// point; a thin line is therefore made large first, until it is `LARGE` wide.
pub fn area(c: &Covering, width: f64) -> Option<Outline> {
    const LARGE: f64 = 20.0;
    let given = || c.line.iter().chain(&c.within).chain(&c.without).chain(&c.beside);
    if !given().all(|o| o.is_finite() && o.is_in_reach()) || !(width > 0.0) {
        return None;
    }
    let far = given().filter(|o| !o.is_empty()).map(box_of).fold(1.0, |w: f64, b| w.max(b.0.abs()).max(b.1.abs()).max(b.2.abs()).max(b.3.abs()));
    let by = (LARGE / width).min(0.5 * REACH / far).max(1.0);
    let up = Transform::scale(by, by);
    let all = |from: &[Outline]| -> Vec<Outline> { from.iter().filter(|o| !o.is_empty()).map(|o| o.mapped(&up)).collect() };
    let mut line = union(all(&c.line))?;
    let (within, without, beside) = (c.within.as_ref().map(|w| w.mapped(&up)), all(&c.without), all(&c.beside));
    if let Some(within) = within {
        line = region(&[vec![line], vec![within]], |on| on[0] && on[1], Whose::All).outline();
    }
    if !without.is_empty() {
        line = region(&[vec![line], without], |on| on[0] && !on[1], Whose::All).outline();
    }
    if !beside.is_empty() {
        line = region(&[[vec![line], beside].concat()], |on| on[0], Whose::All).outline();
    }
    let rings: Vec<Ring> = line.rings.iter().map(|r| without_idle(r)).collect();
    (!rings.is_empty()).then(|| Outline::even_odd(rings).mapped(&Transform::scale(1.0 / by, 1.0 / by)))
}

fn box_of(o: &Outline) -> Bx {
    o.sides().fold(Bx::EMPTY, |b, s| {
        let h = s.hull();
        b.with((h.0, h.1)).with((h.2, h.3))
    })
}

/// The union of shapes. What lies apart is joined apart, so that a thousand
/// dashes are a thousand small tasks. None when it is too crowded.
fn union(all: Vec<Outline>) -> Option<Outline> {
    let boxes: Vec<Bx> = all.iter().map(box_of).collect();
    let mut rings = Vec::new();
    for group in apart(&boxes, TOUCH) {
        rings.extend(joined(group.iter().map(|i| all[*i].clone()).collect())?.rings);
    }
    Some(Outline::even_odd(rings))
}

/// The union of leaves that follow each other along a line: first of a few
/// neighbours, then of what came out, and so on. The work grows with the
/// square of how many are laid over each other at once. None when it is too
/// crowded.
fn joined(mut leaves: Vec<Outline>) -> Option<Outline> {
    const AT_ONCE: usize = 24;
    loop {
        let last = leaves.len() <= AT_ONCE;
        if leaves.chunks(AT_ONCE).any(is_crowded) {
            return None;
        }
        leaves = leaves.chunks(AT_ONCE).map(|few| {
            region(&[few.to_vec()], |c| c[0], Whose::All).outline()
        }).collect();
        if last {
            return Some(leaves.pop().unwrap_or_default());
        }
    }
}

/// Whether so many sides of these outlines meet sides of others, by their boxes,
/// that to join them would take longer than some seconds: dashes much finer than
/// the line is wide, round many corners.
fn is_crowded(few: &[Outline]) -> bool {
    const MOST: usize = 300_000;
    let mut sides: Vec<(usize, Bx)> = few.iter().enumerate()
        .flat_map(|(k, o)| o.sides().map(move |s| { let h = s.hull(); (k, Bx(h.0, h.1, h.2, h.3)) })).collect();
    sides.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
    let mut met = 0;
    for (i, (k, b)) in sides.iter().enumerate() {
        met += sides[i + 1..].iter().take_while(|(_, o)| o.0 <= b.2).filter(|(n, o)| n != k && b.meets(o)).count();
        if met > MOST {
            return true;
        }
    }
    false
}

/// The numbers of the boxes, in heaps that do not meet each other, each in its
/// order, by their first.
fn apart(boxes: &[Bx], near: f64) -> Vec<Vec<usize>> {
    let mut heap: Vec<usize> = (0..boxes.len()).collect();
    fn top(heap: &mut [usize], mut i: usize) -> usize {
        while heap[i] != i {
            heap[i] = heap[heap[i]];
            i = heap[i];
        }
        i
    }
    let mut by_left: Vec<usize> = (0..boxes.len()).collect();
    by_left.sort_by(|a, b| boxes[*a].0.total_cmp(&boxes[*b].0).then(a.cmp(b)));
    for (k, &i) in by_left.iter().enumerate() {
        let wide = boxes[i].grown(near);
        for &j in by_left[k + 1..].iter().take_while(|j| boxes[**j].0 <= wide.2) {
            if wide.meets(&boxes[j]) {
                let (a, b) = (top(&mut heap, i), top(&mut heap, j));
                heap[a.max(b)] = a.min(b);
            }
        }
    }
    let mut heaps: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..boxes.len() {
        heaps.entry(top(&mut heap, i)).or_default().push(i);
    }
    heaps.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::svg::parse_path_d;

    fn covered(o: &Outline, p: Pt) -> bool {
        inside(o.rule, winding(&o.rings, p, false))
    }

    fn of(d: &str, pen: &Pen, cap: LineCap, dash: &[f64], offset: f64) -> (Vec<Drawn>, Outline) {
        let mut lines = lines_of(&parse_path_d(d), cap);
        if !dash.is_empty() {
            lines = lines.iter().flat_map(|l| dashes(l, dash, offset)).collect();
        }
        let c = Covering { line: strokes(&lines, pen), ..Covering::default() };
        let area = area(&c, pen.width).expect("an area");
        (lines, area)
    }

    /// With round caps and corners a place is covered when it lies within half
    /// the width of the line, and that can be told without any of the above.
    #[test]
    fn a_round_line_covers_what_is_near_it() {
        let round = |width| Pen { width, join: LineJoin::Round, miter: 10.0 };
        for (d, width, dash) in [
            ("M40,200 C40,40 240,40 240,200", 20.0, &[][..]),
            ("M60,220 C60,20 110,20 110,220", 70.0, &[]),
            ("M60,200 C260,60 20,60 220,200", 16.0, &[]),
            ("M40,220 C280,20 -20,20 220,220", 14.0, &[]),
            ("M40,220 C280,20 -20,20 220,220", 60.0, &[]),
            ("M60,100 L200,100 L100,100 L180,160 L60,160 Z", 24.0, &[]),
            ("M60,60 L200,61 L60,62 L200,63", 1.5, &[]),
            ("M60,60 C60,60 200,60 200,60 C200,60 120,61 120,200", 8.0, &[]),
            ("M60,60 C140,60 100,60 180,60", 8.0, &[]),
            ("M40,200 C40,40 240,40 240,200 Z", 16.0, &[30.0, 20.0]),
            ("M40,200 C40,40 240,40 240,200 L50,100", 14.0, &[0.0, 25.0]),
            ("M40,200 Q140,-40 240,200 M60,60 Q140,300 240,40", 30.0, &[]),
        ] {
            let (lines, o) = of(d, &round(width), LineCap::Round, dash, 7.0);
            let mut wrong = vec![];
            for i in 0..140 {
                for k in 0..140 {
                    let p = (i as f64 * 2.03 - 3.0, k as f64 * 2.03 - 3.0);
                    let far = lines.iter().map(|l| l.sides.iter().map(|s| s.nearest_of_all(p).1).fold(
                        if l.sides.is_empty() { dist(l.at, p) } else { f64::INFINITY }, f64::min)).fold(f64::INFINITY, f64::min);
                    if (far - width / 2.0).abs() > 0.03 && covered(&o, p) != (far < width / 2.0) {
                        wrong.push((p, far));
                    }
                }
            }
            assert!(wrong.is_empty(), "{d} {width} {dash:?}: {} wrong, {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
        }
    }

    /// The corners of a ring, each where it is, in whole hundredths.
    fn corners(o: &Outline) -> Vec<Vec<(f64, f64)>> {
        o.rings.iter().map(|r| r.iter().map(|s| ((s.a.0 * 100.0).round() / 100.0, (s.a.1 * 100.0).round() / 100.0)).collect()).collect()
    }

    /// The path is in pixels, the pen and the area in points.
    #[test]
    fn a_box_has_two_rings_of_four_corners() {
        let pen = Pen { width: 10.0, join: LineJoin::Miter, miter: 10.0 };
        let (_, o) = of("M20,20 L100,20 L100,60 L20,60 Z", &pen, LineCap::Butt, &[], 0.0);
        let mut rings = corners(&o);
        rings.iter_mut().for_each(|r| r.sort_by(|a, b| a.partial_cmp(b).unwrap()));
        rings.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(rings, vec![
            vec![(10.0, 10.0), (10.0, 50.0), (80.0, 10.0), (80.0, 50.0)],
            vec![(20.0, 20.0), (20.0, 40.0), (70.0, 20.0), (70.0, 40.0)]]);
    }

    /// Many pieces, joined a few at a time: dots that lie apart stay apart, and a
    /// long line is one ring.
    #[test]
    fn many_pieces() {
        let pen = Pen { width: 2.0, join: LineJoin::Miter, miter: 4.0 };
        let (_, o) = of("M0,0 L4000,0", &pen, LineCap::Round, &[0.0, 5.0], 0.0);
        assert_eq!(o.rings.len(), 600);
        let wave: String = (0..600).map(|i| format!("{}{},{} ", if i == 0 { "M" } else { "L" }, i, 100.0 + 50.0 * (i as f64 * 0.05).sin())).collect();
        let (_, o) = of(&wave, &pen, LineCap::Round, &[], 0.0);
        assert_eq!(o.rings.len(), 1);
    }

    /// A line too short to measure has no dashes to lay, wherever the pattern begins.
    #[test]
    fn a_speck_of_a_line_is_not_dashed() {
        let way = (1.0, 0.0);
        let speck = Drawn { sides: vec![Side::line((10.0, 10.0), (10.0 + 1e-10, 10.0))], closed: false, cap: LineCap::Round, at: (10.0, 10.0), way };
        for offset in [0.0, 1.0, 4.0] {
            assert_eq!(dashes(&speck, &[3.0, 2.0], offset).len(), 1, "from {offset}");
        }
    }

    /// An arrowhead that covers nothing does not change how finely a thin line is joined.
    #[test]
    fn what_is_empty_has_no_say() {
        let pen = Pen { width: 0.02, join: LineJoin::Round, miter: 10.0 };
        let line = strokes(&lines_of(&parse_path_d("M40,200 C40,40 240,40 240,200 Z"), LineCap::Round), &pen);
        let with = |beside| area(&Covering { line: line.clone(), beside, ..Covering::default() }, pen.width).map(|o| o.to_path());
        assert_eq!(with(vec![Outline::even_odd(vec![])]), with(vec![]));
    }
}
