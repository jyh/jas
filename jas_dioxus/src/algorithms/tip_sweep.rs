//! The area that an oval tip covers on its way along a line, with an outline
//! of curves (specification/TOOLS_DRAWING.md, *Blob brush*).
//!
//! 1. The plane is stretched until the tip is a circle. Cubic curves stay
//!    cubic curves by that, there and back.
//! 2. One closed ring goes along the line at the radius on its left side,
//!    round the end, back on the other side and round the beginning. Where the
//!    line has a corner, **both** sides turn round it by an arc; where it
//!    bends more sharply than the circle, the inner side runs back a little.
//!    So the ring goes round a point as often as the line comes near it anew:
//!    at least once exactly where the tip has been.
//! 3. The ring crosses itself. What it goes round at all is the area, and
//!    `outline_boolean` finds the outline of that. Idle anchors go.

use super::outline::*;
use super::outline_boolean::{with_net, Whose};
use super::outline_tidy::without_idle;
use crate::geometry::element::Transform;

/// How far the outline may lie from the true one, for a tip that is not small.
const HAIR: f64 = 0.02;

/// A tip less wide than twice this covers nothing that could be seen.
const THIN: f64 = 0.005;

/// A turn of the line smaller than this is none.
const STRAIGHT_ON: f64 = 1e-4;

/// How much a curve turns at most from one sample to the next, in radians.
const STEP: f64 = 0.1;

/// An oval: half its length, half its width, and how far it is turned,
/// clockwise on the screen, in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tip {
    pub rx: f64,
    pub ry: f64,
    pub turned: f64,
}

/// A stretch of the line that goes on smoothly, in the plane where the tip is
/// a circle.
enum Leg {
    Straight { side: Side, way: Pt },
    /// The curve, and the samples of it: where, and which way it goes there.
    Curved { side: Side, steps: Vec<(f64, Pt)> },
}

/// A place on one side of the line, and the way the outline goes there.
type Mark = (Pt, Pt);

/// A stretch of one of the two sides.
enum Part {
    Line(Side),
    /// Round `at`, from the direction `from` on by the angle `by`.
    Arc { at: Pt, from: Pt, by: f64 },
    Curve(Vec<Mark>),
}

fn scaled(p: Pt, by: f64) -> Pt {
    (p.0 * by, p.1 * by)
}
/// A quarter turn.
fn across(p: Pt) -> Pt {
    (-p.1, p.0)
}
fn unit(p: Pt) -> Option<Pt> {
    let l = p.0.hypot(p.1);
    (l > 0.0 && l.is_finite()).then(|| (p.0 / l, p.1 / l))
}
/// The angle from one direction to another, above −π and up to π.
fn turn(from: Pt, to: Pt) -> f64 {
    let a = cross(from, to).atan2(dot(from, to));
    if a <= -std::f64::consts::PI { std::f64::consts::PI } else { a }
}
fn turned(p: Pt, by: f64) -> Pt {
    let (s, c) = by.sin_cos();
    (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

/// What the tip covers on its way along `line`, each side of which begins where
/// the one before it ends. A line of one side without length is a click.
pub fn swept(line: &[Side], tip: &Tip) -> Outline {
    // A place of the pointer in the middle of a straight stretch is no anchor.
    Outline::even_odd(covered(line, tip).rings.iter().map(|r| without_idle(r)).collect())
}

fn covered(line: &[Side], tip: &Tip) -> Outline {
    let ring = Outline::non_zero(way_round(line, tip).into_iter().collect());
    if ring.is_empty() || !ring.is_in_reach() {
        return Outline::default();
    }
    let pieces = pieces(&ring.rings[0]);
    if pieces > 1 && line.len() > 1 { in_pieces(line, tip, pieces) } else { united(vec![ring]) }
}

fn united(leaves: Vec<Outline>) -> Outline {
    with_net(&[leaves], |net| net.region(&|c: &[bool]| c[0], Whose::All)).unwrap_or_default().outline()
}

fn in_pieces(line: &[Side], tip: &Tip, pieces: usize) -> Outline {
    if pieces < 2 || line.len() < 2 {
        return covered(line, tip);
    }
    let (one, other) = line.split_at(line.len() / 2);
    united(vec![in_pieces(one, tip, pieces / 2), in_pieces(other, tip, pieces / 2)])
}

/// In how many pieces a stroke is done the quickest, by the ring round it. Who
/// fills a place by going back and forth over it crosses the stroke thousands
/// of times. What lies under paint in a piece is no longer there when the
/// pieces are joined.
fn pieces(ring: &[Side]) -> usize {
    /// How many others a side meets, all in all, before it is worth it. Its
    /// neighbours and a stroke that crosses itself now and then are far below.
    const MANY: usize = 4;
    const MOST: usize = 64;
    let mut boxes: Vec<_> = ring.iter().map(Side::hull).collect();
    boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let enough = MOST * MANY * ring.len();
    let mut met = 0;
    for (i, b) in boxes.iter().enumerate() {
        met += boxes[i + 1..].iter().take_while(|o| o.0 <= b.2).filter(|o| b.meets(o)).count();
        if met > enough {
            return MOST;
        }
    }
    let mut n = 1;
    while n * MANY * ring.len() < met {
        n *= 2;
    }
    n
}

/// The ring round the line that [`swept`] begins with.
pub fn way_round(line: &[Side], tip: &Tip) -> Option<Ring> {
    let Tip { rx, ry, turned: angle } = *tip;
    if !(rx.is_finite() && ry.is_finite() && angle.is_finite() && rx >= THIN && ry >= THIN) {
        return None;
    }
    let first = line.first()?;
    // Farther out the samples of a curve would have no end.
    if rx.max(ry) > REACH || !line.iter().all(Side::is_in_reach) {
        return None;
    }
    let (s, c) = angle.sin_cos();
    let flat = ry / rx;
    // From the plane where the tip is a circle to the page, and back.
    let to_page = Transform { a: c, b: s, c: -s * flat, d: c * flat, e: first.a.0, f: first.a.1 };
    let round = |p: Pt| {
        let (x, y) = sub(p, first.a);
        (x * c + y * s, (y * c - x * s) / flat)
    };
    let sides: Vec<Side> = line
        .iter()
        .map(straightened)
        .map(|s| Side { a: round(s.a), h: s.h.map(|(h, k)| (round(h), round(k))), b: round(s.b) })
        .collect();
    // A very flat tip stretches the plane.
    if sides.iter().any(|s| s.hull().size() > 100.0 * REACH) {
        return None;
    }
    let pen = Pen { r: rx, flat, near: HAIR.min(ry / 50.0) };
    let ring = pen.ring(&pen.legs(&sides));
    Some(ring.iter().map(|s| s.mapped(&to_page)).collect())
}

/// A curve that goes straight from end to end as the straight side it is.
fn straightened(s: &Side) -> Side {
    let Some((h, k)) = s.h else { return *s };
    let Some(way) = unit(sub(s.b, s.a)) else { return *s };
    let (p, q) = (sub(h, s.a), sub(k, s.a));
    let beside = cross(way, p).abs().max(cross(way, q).abs());
    let (on, then) = (dot(way, p), dot(way, q));
    if beside < 1e-6 && 0.0 <= on && on <= then && then <= dist(s.a, s.b) { Side::line(s.a, s.b) } else { *s }
}

/// The way a side goes at `t`. Where it stands still, the way it goes on, or
/// at its end the way it came.
fn way(s: &Side, t: f64) -> Option<Pt> {
    let Some((h, k)) = s.h else { return unit(sub(s.b, s.a)) };
    let size = s.hull().size();
    let long = |d: Pt| if d.0.hypot(d.1) > 1e-9 * size { unit(d) } else { None };
    if t <= 0.0 {
        return long(sub(h, s.a)).or_else(|| long(sub(k, s.a))).or_else(|| long(sub(s.b, s.a)));
    }
    if t >= 1.0 {
        return long(sub(s.b, k)).or_else(|| long(sub(s.b, h))).or_else(|| long(sub(s.b, s.a)));
    }
    long(s.speed(t)).or_else(|| long(s.speed((t + 1e-6).min(1.0))))
}

/// The circle, in its plane.
struct Pen {
    r: f64,
    /// How much shorter the second axis is on the page.
    flat: f64,
    /// How far the outline may lie from the true one on the page.
    near: f64,
}

impl Leg {
    fn ends(&self) -> ((Pt, Pt), (Pt, Pt)) {
        match self {
            Leg::Straight { side, way } => ((side.a, *way), (side.b, *way)),
            Leg::Curved { side, steps } => {
                let (p, q) = (steps[0], steps[steps.len() - 1]);
                ((side.at(p.0), p.1), (side.at(q.0), q.1))
            }
        }
    }
}

impl Pen {
    fn legs(&self, sides: &[Side]) -> Vec<Leg> {
        let mut out = Vec::new();
        for side in sides {
            // What is shorter than any number that jas writes is no way.
            if side.hull().size() < 1e-9 {
                continue;
            }
            if side.is_straight() {
                if let Some(way) = way(side, 0.0) {
                    out.push(Leg::Straight { side: *side, way });
                }
                continue;
            }
            let Some(first) = way(side, 0.0) else { continue };
            let mut steps = vec![(0.0, first)];
            const PARTS: usize = 8;
            for i in 0..PARTS {
                let end = (i + 1) as f64 / PARTS as f64;
                let Some(last) = way(side, end) else { continue };
                self.sample(side, *steps.last().unwrap(), (end, last), 34, &mut |at, sharp| {
                    if sharp {
                        // The curve turns on the spot.
                        out.push(Leg::Curved { side: *side, steps: std::mem::take(&mut steps) });
                    }
                    steps.push(at);
                });
            }
            out.push(Leg::Curved { side: *side, steps });
        }
        // What is left on either side of a turn on the spot can be one place.
        out.retain(|l| !matches!(l, Leg::Curved { steps, .. } if steps.len() < 2));
        out
    }

    /// Tell `put` the samples after `from` up to `to`, so close that nothing
    /// hides between them, and before which of them the curve turns on the spot.
    fn sample(&self, s: &Side, from: (f64, Pt), to: (f64, Pt), depth: u32, put: &mut impl FnMut((f64, Pt), bool)) {
        let t = 0.5 * (from.0 + to.0);
        let Some(mid) = way(s, t) else { return put(to, false) };
        let by = turn(from.1, mid).abs() + turn(mid, to.1).abs();
        // The outline between two samples bows out by an eighth of this.
        let bow = by * (dist(s.at(from.0), s.at(to.0)) + by * self.r);
        if by <= STEP && bow <= 4.0 * self.near {
            return put(to, false);
        }
        if depth == 0 {
            return put(to, true);
        }
        self.sample(s, from, (t, mid), depth - 1, put);
        self.sample(s, (t, mid), to, depth - 1, put);
    }

    fn ring(&self, legs: &[Leg]) -> Ring {
        let half = -std::f64::consts::PI;
        let (Some(first), Some(last)) = (legs.first(), legs.last()) else {
            // A click: the tip itself.
            return self.arc((0.0, 0.0), (1.0, 0.0), -2.0 * half);
        };
        let ((from, out), (to, on)) = (first.ends().0, last.ends().1);
        let mut ring = self.beside(legs, 1.0);
        ring.extend(self.arc(to, across(on), half));
        ring.extend(self.beside(legs, -1.0).iter().rev().map(Side::reversed));
        ring.extend(self.arc(from, scaled(across(out), -1.0), half));
        // Every side begins exactly where the one before it ends.
        for i in 0..ring.len() {
            let a = ring[(i + ring.len() - 1) % ring.len()].b;
            ring[i] = ring[i].joined_to(a, ring[i].b);
        }
        ring.retain(|s| !s.is_nothing());
        ring
    }

    /// An arc of curves, none longer than a quarter.
    fn arc(&self, at: Pt, from: Pt, by: f64) -> Vec<Side> {
        let quarter = std::f64::consts::FRAC_PI_2;
        let n = (by.abs() / quarter - 1e-9).ceil().max(1.0) as usize;
        let each = by / n as f64;
        let k = 4.0 / 3.0 * (each / 4.0).tan();
        let dir = |i: usize| {
            if (each.abs() - quarter).abs() < 1e-12 {
                let q = if each > 0.0 { across(from) } else { scaled(across(from), -1.0) };
                [from, q, scaled(from, -1.0), scaled(q, -1.0)][i % 4]
            } else {
                turned(from, each * i as f64)
            }
        };
        (0..n)
            .map(|i| {
                let (u, v) = (dir(i), dir(i + 1));
                let on = |d: Pt| add(at, scaled(d, self.r));
                let handle = |d: Pt, by: f64| add(on(d), scaled(across(d), by * self.r));
                Side::curve(on(u), handle(u, k), handle(v, -k), on(v))
            })
            .collect()
    }

    /// The outline beside the line, on its left for 1, on its right for −1.
    fn beside(&self, legs: &[Leg], hand: f64) -> Vec<Side> {
        let off = self.r * hand;
        let mut parts: Vec<Part> = Vec::new();
        let mut before: Option<Pt> = None;
        // How much of the next straight leg the corner before it takes.
        let mut cut = 0.0;
        for (i, leg) in legs.iter().enumerate() {
            let ((at, out), (_, on)) = leg.ends();
            if let Some(came) = before {
                let by = turn(came, out);
                if by.abs() > STRAIGHT_ON && cut == 0.0 {
                    parts.push(Part::Arc { at, from: scaled(across(came), hand), by });
                }
            }
            before = Some(on);
            match leg {
                Leg::Straight { side, way } => {
                    let aside = scaled(across(*way), off);
                    let a = add(add(side.a, aside), scaled(*way, cut));
                    cut = legs.get(i + 1).map_or(0.0, |next| self.corner(leg, next, hand));
                    let b = add(add(side.b, aside), scaled(*way, -cut));
                    parts.push(Part::Line(Side::line(a, b)));
                }
                Leg::Curved { side, steps } => {
                    for marks in self.marks(side, steps, off) {
                        // On a smooth joint the outline goes on, unless it runs back.
                        match parts.last_mut() {
                            Some(Part::Curve(last)) if last.last().is_some_and(|m| dot(m.1, marks[0].1) > 0.0) => {
                                last.extend_from_slice(&marks[1..])
                            }
                            _ => parts.push(Part::Curve(marks)),
                        }
                    }
                }
            }
        }
        let mut out = Vec::new();
        for part in parts {
            match part {
                Part::Line(s) => out.push(s),
                Part::Arc { at, from, by } => out.extend(self.arc(at, from, by)),
                Part::Curve(marks) => out.extend(self.fitted(&marks)),
            }
        }
        out
    }

    /// How much shorter two straight legs become on this side when they are
    /// led to where they cross, in place of an arc: where that is the same
    /// outline, or as good as the same. Less than 0: longer. 0: an arc.
    fn corner(&self, one: &Leg, next: &Leg, hand: f64) -> f64 {
        let (Leg::Straight { side: s, way: w }, Leg::Straight { side: u, way: v }) = (one, next) else { return 0.0 };
        let by = turn(*w, *v);
        if by.abs() <= STRAIGHT_ON || by.abs() > 3.0 {
            return 0.0;
        }
        let take = self.r * (by.abs() / 2.0).tan();
        if by * hand > 0.0 {
            // The inner side. Each leg gives at most its half.
            if 2.0 * take <= dist(s.a, s.b).min(dist(u.a, u.b)) { take } else { 0.0 }
        } else if self.r * (1.0 / (by / 2.0).cos() - 1.0) <= self.near / 4.0 {
            -take
        } else {
            0.0
        }
    }

    /// The places beside a curve, cut where the outline begins to run back or
    /// forth again. Each stretch begins where the one before it ends.
    fn marks(&self, side: &Side, steps: &[(f64, Pt)], off: f64) -> Vec<Vec<Mark>> {
        // Whether the outline goes the way of the curve at `t`.
        let forth = |t: f64| {
            let (v, a) = (side.speed(t), bend(side, t));
            let l = v.0.hypot(v.1);
            l * l * l - off * cross(v, a) >= 0.0
        };
        let mark = |t: f64, way: Pt, forth: bool| -> Mark {
            (add(side.at(t), scaled(across(way), off)), if forth { way } else { scaled(way, -1.0) })
        };
        let middle = |w: &[(f64, Pt)]| 0.5 * (w[0].0 + w[1].0);
        let mut out = Vec::new();
        let mut on = forth(middle(&steps[..2]));
        let mut run = vec![mark(steps[0].0, steps[0].1, on)];
        for w in steps.windows(3) {
            let (mut lo, mut hi) = (middle(&w[..2]), middle(&w[1..]));
            if forth(hi) == on {
                run.push(mark(w[1].0, w[1].1, on));
                continue;
            }
            for _ in 0..50 {
                let m = 0.5 * (lo + hi);
                if forth(m) == on { lo = m } else { hi = m }
            }
            let turning = way(side, lo).unwrap_or(w[1].1);
            if lo > w[1].0 {
                run.push(mark(w[1].0, w[1].1, on));
            }
            run.push(mark(lo, turning, on));
            out.push(std::mem::take(&mut run));
            on = !on;
            run.push(mark(lo, turning, on));
            if lo < w[1].0 {
                run.push(mark(w[1].0, w[1].1, on));
            }
        }
        let last = steps[steps.len() - 1];
        run.push(mark(last.0, last.1, on));
        out.push(run);
        out
    }

    /// As few curves as go through a stretch of marks within `near`.
    fn fitted(&self, marks: &[Mark]) -> Vec<Side> {
        let mut best = self.greedy(marks, self.near);
        // The same number of curves, as near as can be: so the last one is not
        // a small rest.
        let (mut lo, mut hi) = (0.0, self.near);
        for _ in 0..5 {
            let m = 0.5 * (lo + hi);
            let other = self.greedy(marks, m);
            if other.len() <= best.len() {
                (best, hi) = (other, m);
            } else {
                lo = m;
            }
        }
        best
    }

    /// Curves each of which goes as far as it can.
    fn greedy(&self, marks: &[Mark], near: f64) -> Vec<Side> {
        let last = marks.len() - 1;
        let mut out = Vec::new();
        let mut i = 0;
        while i < last {
            // `good` can be reached with one curve, `bad` cannot.
            let mut good = (i + 1, self.one_curve(&marks[i..=i + 1], f64::INFINITY));
            let mut bad = last + 1;
            let mut stride = 2;
            while good.0 + 1 < bad {
                let j = if bad > last { (i + stride).min(last) } else { (good.0 + bad) / 2 };
                stride *= 2;
                match self.one_curve(&marks[i..=j], near) {
                    Some(s) => good = (j, Some(s)),
                    None => bad = j,
                }
            }
            out.push(good.1.unwrap_or_else(|| Side::line(marks[i].0, marks[good.0].0)));
            i = good.0;
        }
        out
    }

    /// The curve from the first mark to the last that leaves and comes the way
    /// they say, by least squares; None if a mark lies further from it.
    fn one_curve(&self, marks: &[Mark], near: f64) -> Option<Side> {
        let (first, last) = (marks[0], marks[marks.len() - 1]);
        let (a, b, t0, t1) = (first.0, last.0, first.1, scaled(last.1, -1.0));
        let mut at = vec![0.0];
        for w in marks.windows(2) {
            at.push(at[at.len() - 1] + dist(w[0].0, w[1].0));
        }
        let long = at[at.len() - 1];
        if !(long > 0.0) {
            return None;
        }
        if marks.len() == 2 {
            return Some(Side::curve(a, add(a, scaled(t0, long / 3.0)), add(b, scaled(t1, long / 3.0)), b));
        }
        let around: f64 = marks.windows(2).map(|w| turn(w[0].1, w[1].1).abs()).sum();
        if around > 1.7 {
            return None;
        }
        at.iter_mut().for_each(|u| *u /= long);
        // On the page the second axis is shorter.
        let page = |p: Pt| (p.0, p.1 * self.flat);
        let (e0, e1) = (page(t0), page(t1));
        for round in 0..12 {
            let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (m, &u) in marks.iter().zip(&at) {
                let v = 1.0 - u;
                let (b0, b1, b2, b3) = (v * v * v, 3.0 * u * v * v, 3.0 * u * u * v, u * u * u);
                let rest = page(sub(m.0, add(scaled(a, b0 + b1), scaled(b, b2 + b3))));
                c00 += b1 * b1 * dot(e0, e0);
                c01 += b1 * b2 * dot(e0, e1);
                c11 += b2 * b2 * dot(e1, e1);
                x0 += b1 * dot(e0, rest);
                x1 += b2 * dot(e1, rest);
            }
            let d = c00 * c11 - c01 * c01;
            let (mut l0, mut l1) = if d > 1e-12 * c00 * c11 {
                ((x0 * c11 - x1 * c01) / d, (c00 * x1 - c01 * x0) / d)
            } else {
                (long / 3.0, long / 3.0)
            };
            if !(l0 > 0.0 && l1 > 0.0 && l0 < long && l1 < long) {
                (l0, l1) = (long / 3.0, long / 3.0);
            }
            let s = Side::curve(a, add(a, scaled(t0, l0)), add(b, scaled(t1, l1)), b);
            let mut off: f64 = 0.0;
            for (m, u) in marks.iter().zip(at.iter_mut()) {
                let (d, v, w) = (page(sub(s.at(*u), m.0)), page(s.speed(*u)), page(bend(&s, *u)));
                off = off.max(d.0.hypot(d.1));
                let by = dot(v, v) + dot(d, w);
                if by > 0.0 {
                    *u = (*u - dot(d, v) / by).clamp(0.0, 1.0);
                }
            }
            if off <= near {
                // Between two marks the curve keeps to the line from one to the other.
                let beside = |i: usize| {
                    let (p, q) = (page(marks[i].0), page(marks[i + 1].0));
                    let d = sub(page(s.at(0.5 * (at[i] + at[i + 1]))), p);
                    unit(sub(q, p)).map_or(d.0.hypot(d.1), |w| cross(w, d).abs())
                };
                return (1..marks.len()).all(|i| beside(i - 1) <= self.near).then_some(s);
            }
            // Too far to come near by moving along the curve.
            if round == 3 && off > 20.0 * near {
                return None;
            }
        }
        None
    }
}

/// The second derivative of a side at `t`.
fn bend(s: &Side, t: f64) -> Pt {
    let Some((h, k)) = s.h else { return (0.0, 0.0) };
    let two = |p: Pt, q: Pt, r: Pt| add(sub(p, scaled(q, 2.0)), r);
    scaled(lerp(two(s.a, h, k), two(h, k, s.b), t), 6.0)
}

#[cfg(test)]
#[path = "tip_sweep_tests.rs"]
mod tests;
