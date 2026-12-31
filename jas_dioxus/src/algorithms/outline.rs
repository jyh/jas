//! Outlines: closed rings of sides, each side straight or one cubic curve
//! (specification/LIVE.md, *From an element to its outline*), and the
//! arithmetic of one side or a pair of them that the boolean operations need:
//! cutting, crossing, the nearest place, how a side leaves a point.
//!
//! Which pieces of two outlines a result keeps is in `outline_boolean`; how an
//! open line is cut is in `line_cut`.

use super::boolean::{PolyFillRule, PolygonSet};
use crate::geometry::element::{path_pieces, PathCommand, Transform};

pub type Pt = (f64, f64);

/// Nearer than this two points are one in every number that jas writes.
const HAIR: f64 = 1e-7;

/// What reaches farther than this from the origin takes no part in a boolean
/// operation. It is 350 metres. The operations tell places apart by hundredths
/// and ten thousandths of a point, whatever the size; for two curves many
/// millions of points long that is less than their numbers can hold together.
pub(super) const REACH: f64 = 1e6;

/// One side of a ring: from `a` to `b`, straight, or by the cubic curve with
/// the two handles `h`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Side {
    pub a: Pt,
    pub h: Option<(Pt, Pt)>,
    pub b: Pt,
}

/// A closed chain of sides: each begins where the one before it ends.
pub type Ring = Vec<Side>;

/// Rings and the rule that says what is inside them.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    pub rings: Vec<Ring>,
    pub rule: PolyFillRule,
}

impl Default for Outline {
    fn default() -> Self {
        Self::even_odd(Vec::new())
    }
}

pub fn sub(p: Pt, q: Pt) -> Pt {
    (p.0 - q.0, p.1 - q.1)
}
pub fn add(p: Pt, q: Pt) -> Pt {
    (p.0 + q.0, p.1 + q.1)
}
pub fn cross(p: Pt, q: Pt) -> f64 {
    p.0 * q.1 - p.1 * q.0
}
pub fn dot(p: Pt, q: Pt) -> f64 {
    p.0 * q.0 + p.1 * q.1
}
pub fn dist(p: Pt, q: Pt) -> f64 {
    (p.0 - q.0).hypot(p.1 - q.1)
}
pub fn lerp(p: Pt, q: Pt, t: f64) -> Pt {
    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
}

/// A box: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bx(pub f64, pub f64, pub f64, pub f64);

impl Bx {
    pub const EMPTY: Bx = Bx(f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    pub fn with(self, p: Pt) -> Bx {
        Bx(self.0.min(p.0), self.1.min(p.1), self.2.max(p.0), self.3.max(p.1))
    }
    pub fn grown(self, by: f64) -> Bx {
        Bx(self.0 - by, self.1 - by, self.2 + by, self.3 + by)
    }
    pub fn meets(&self, o: &Bx) -> bool {
        self.0 <= o.2 && o.0 <= self.2 && self.1 <= o.3 && o.1 <= self.3
    }
    /// The distance from a point to the box, 0 inside.
    pub fn from(&self, p: Pt) -> f64 {
        let dx = (self.0 - p.0).max(p.0 - self.2).max(0.0);
        let dy = (self.1 - p.1).max(p.1 - self.3).max(0.0);
        dx.hypot(dy)
    }
    pub fn size(&self) -> f64 {
        (self.2 - self.0).hypot(self.3 - self.1)
    }
}

impl Side {
    pub fn line(a: Pt, b: Pt) -> Self {
        Side { a, h: None, b }
    }
    pub fn curve(a: Pt, h1: Pt, h2: Pt, b: Pt) -> Self {
        Side { a, h: Some((h1, h2)), b }
    }
    pub fn is_straight(&self) -> bool {
        self.h.is_none()
    }

    pub fn at(&self, t: f64) -> Pt {
        match self.h {
            None => lerp(self.a, self.b, t),
            Some((h, k)) => {
                let m = 1.0 - t;
                let (c0, c1, c2, c3) = (m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t);
                (
                    c0 * self.a.0 + c1 * h.0 + c2 * k.0 + c3 * self.b.0,
                    c0 * self.a.1 + c1 * h.1 + c2 * k.1 + c3 * self.b.1,
                )
            }
        }
    }

    /// The derivative at `t`.
    pub fn speed(&self, t: f64) -> Pt {
        match self.h {
            None => sub(self.b, self.a),
            Some((h, k)) => {
                let m = 1.0 - t;
                let (u, v, w) = (sub(h, self.a), sub(k, h), sub(self.b, k));
                let (c0, c1, c2) = (3.0 * m * m, 6.0 * m * t, 3.0 * t * t);
                (c0 * u.0 + c1 * v.0 + c2 * w.0, c0 * u.1 + c1 * v.1 + c2 * w.1)
            }
        }
    }

    /// De Casteljau's cut at `t`.
    pub fn split(&self, t: f64) -> (Side, Side) {
        match self.h {
            None => {
                let m = lerp(self.a, self.b, t);
                (Side::line(self.a, m), Side::line(m, self.b))
            }
            Some((h, k)) => {
                let (p, q, r) = (lerp(self.a, h, t), lerp(h, k, t), lerp(k, self.b, t));
                let (u, v) = (lerp(p, q, t), lerp(q, r, t));
                let m = lerp(u, v, t);
                (Side::curve(self.a, p, u, m), Side::curve(m, v, r, self.b))
            }
        }
    }

    /// The part from `t0` to `t1`; against the side's own way when `t0 > t1`.
    /// A whole side keeps its numbers.
    pub fn part(&self, t0: f64, t1: f64) -> Side {
        if t0 > t1 {
            return self.part(t1, t0).reversed();
        }
        let mut s = *self;
        if t1 < 1.0 {
            s = s.split(t1).0;
        }
        if t0 > 0.0 {
            s = s.split(if t1 > 0.0 { t0 / t1 } else { 0.0 }).1;
        }
        s
    }

    pub fn reversed(&self) -> Side {
        Side { a: self.b, h: self.h.map(|(h, k)| (k, h)), b: self.a }
    }

    /// The same side between two other ends near its own: a handle goes along
    /// with its end.
    pub fn joined_to(&self, a: Pt, b: Pt) -> Side {
        let (da, db) = (sub(a, self.a), sub(b, self.b));
        Side { a, h: self.h.map(|(h, k)| (add(h, da), add(k, db))), b }
    }

    pub fn mapped(&self, t: &Transform) -> Side {
        let m = |p: Pt| t.apply_point(p.0, p.1);
        Side { a: m(self.a), h: self.h.map(|(h, k)| (m(h), m(k))), b: m(self.b) }
    }

    /// The box of the ends and the handles. The side lies inside it.
    pub fn hull(&self) -> Bx {
        let b = Bx::EMPTY.with(self.a).with(self.b);
        match self.h {
            Some((h, k)) => b.with(h).with(k),
            None => b,
        }
    }

    pub fn is_finite(&self) -> bool {
        let f = |p: Pt| p.0.is_finite() && p.1.is_finite();
        f(self.a) && f(self.b) && self.h.is_none_or(|(h, k)| f(h) && f(k))
    }

    /// Whether the side lies where the arithmetic holds ([`REACH`]). What is no
    /// number does not.
    pub fn is_in_reach(&self) -> bool {
        let f = |p: Pt| p.0.abs() <= REACH && p.1.abs() <= REACH;
        f(self.a) && f(self.b) && self.h.is_none_or(|(h, k)| f(h) && f(k))
    }

    /// So short that its two ends are one place in every number that jas
    /// writes. A round rect whose radius is half a side has such sides, by the
    /// rounding of its numbers.
    pub fn is_hair(&self) -> bool {
        self.hull().size() < HAIR
    }

    /// A side without length: all its points are one.
    pub fn is_nothing(&self) -> bool {
        self.a == self.b && self.h.is_none_or(|(h, k)| h == self.a && k == self.a)
    }

    /// Where the x (`0`) or the y (`1`) of the side turns round, between its ends.
    pub fn turns(&self, axis: usize) -> Vec<f64> {
        let Some((h, k)) = self.h else { return Vec::new() };
        let c = |p: Pt| if axis == 0 { p.0 } else { p.1 };
        let (p0, p1, p2, p3) = (c(self.a), c(h), c(k), c(self.b));
        let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
        let b = 2.0 * p0 - 4.0 * p1 + 2.0 * p2;
        let c = p1 - p0;
        let mut ts: Vec<f64> = quadratic_roots(a, b, c).into_iter().filter(|t| *t > 0.0 && *t < 1.0).collect();
        ts.sort_by(f64::total_cmp);
        ts
    }

    /// Where a curve whose handles lie in line with its ends turns back along
    /// that line.
    pub fn folds(&self) -> Vec<f64> {
        let Some((h, k)) = self.h else { return Vec::new() };
        let far = [h, k, self.b].into_iter().max_by(|p, q| dist(self.a, *p).total_cmp(&dist(self.a, *q)));
        let d = far.map_or((0.0, 0.0), |p| sub(p, self.a));
        let l = d.0.hypot(d.1);
        if l == 0.0 || [h, k, self.b].iter().any(|p| cross(d, sub(*p, self.a)).abs() > 1e-6 * l) {
            return Vec::new();
        }
        let on = |p: Pt| (dot(d, sub(p, self.a)) / l, 0.0);
        let line = Side::curve(on(self.a), on(h), on(k), on(self.b));
        let turns = line.turns(0);
        // One that only stands still for a moment goes on the same way, and one
        // that stands still at an end, as at a corner of the Pen, turns there
        // only by the rounding of its numbers: all of it up to the end is a hair.
        match turns[..] {
            [t, u] if (line.at(t).0 - line.at(u).0).abs() < 1e-6 => Vec::new(),
            _ => turns.into_iter().filter(|t| !line.part(0.0, *t).is_hair() && !line.part(*t, 1.0).is_hair()).collect(),
        }
    }

    /// The box of the side itself.
    pub fn bounds(&self) -> Bx {
        let mut b = Bx::EMPTY.with(self.a).with(self.b);
        for axis in 0..2 {
            for t in self.turns(axis) {
                b = b.with(self.at(t));
            }
        }
        b
    }

    /// Twice the area between the side and the origin, exactly.
    pub fn sweep(&self) -> f64 {
        match self.h {
            None => cross(self.a, self.b),
            Some((h, k)) => {
                0.1 * (6.0 * cross(self.a, h) + 3.0 * cross(self.a, k) + cross(self.a, self.b)
                    + 3.0 * cross(h, k) + 3.0 * cross(h, self.b) + 6.0 * cross(k, self.b))
            }
        }
    }

    /// Whether the side goes nearly evenly along its chord, within `eps`.
    fn is_flat(&self, eps: f64) -> bool {
        let Some((h, k)) = self.h else { return true };
        let d = |x0: f64, x1: f64, x2: f64, x3: f64| {
            (3.0 * x1 - 2.0 * x0 - x3).powi(2).max((3.0 * x2 - x0 - 2.0 * x3).powi(2))
        };
        d(self.a.0, h.0, k.0, self.b.0) + d(self.a.1, h.1, k.1, self.b.1) <= 16.0 * eps * eps
    }

    /// The points of the side from its beginning, without its end, no further
    /// from it than about `eps`.
    pub fn corners(&self, eps: f64, out: &mut Vec<Pt>) {
        fn go(s: &Side, eps: f64, depth: u32, out: &mut Vec<Pt>) {
            if depth == 0 || s.is_flat(eps) {
                return out.push(s.a);
            }
            let (l, r) = s.split(0.5);
            go(&l, eps, depth - 1, out);
            go(&r, eps, depth - 1, out);
        }
        go(self, eps, 12, out)
    }

    /// The two halves, for a search that goes on in them. The box of a half is
    /// at most 7/8 as wide and as high as that of the whole. None where it is
    /// not smaller: the numbers are so large that none lies between two
    /// neighbours, or are none, and the search would not end.
    fn halves(&self) -> Option<(Side, Side)> {
        let (u, v) = self.split(0.5);
        let most = 0.9 * self.hull().size();
        let smaller = |s: &Side| s.hull().size() <= most;
        (most.is_finite() && smaller(&u) && smaller(&v)).then_some((u, v))
    }

    /// Whether a point of the side lies nearer than `r` to `p`.
    pub fn is_near(&self, p: Pt, r: f64) -> bool {
        if self.hull().from(p) >= r {
            return false;
        }
        match self.h {
            None => dist(self.at(self.foot(p)), p) < r,
            Some(_) => {
                if dist(self.a, p) < r || dist(self.b, p) < r {
                    return true;
                }
                if self.hull().size() < 0.01 * r {
                    return false;
                }
                self.halves().is_some_and(|(u, v)| u.is_near(p, r) || v.is_near(p, r))
            }
        }
    }

    /// The nearest place on the chord, for a straight side its nearest place.
    fn foot(&self, p: Pt) -> f64 {
        let d = sub(self.b, self.a);
        let l = dot(d, d);
        if l == 0.0 { 0.0 } else { (dot(sub(p, self.a), d) / l).clamp(0.0, 1.0) }
    }

    /// The places where the side comes nearest to `p`, one for each time it
    /// comes nearer than `r`, and how near.
    pub fn nearest(&self, p: Pt, r: f64) -> Vec<(f64, f64)> {
        if self.hull().from(p) >= r {
            return Vec::new();
        }
        if self.h.is_none() {
            let t = self.foot(p);
            let d = dist(self.at(t), p);
            return if d < r { vec![(t, d)] } else { Vec::new() };
        }
        let mut spans: Vec<(f64, f64)> = Vec::new();
        fn go(s: &Side, t0: f64, t1: f64, p: Pt, r: f64, spans: &mut Vec<(f64, f64)>) {
            let hull = s.hull();
            if hull.from(p) >= r {
                return;
            }
            let ends = hull.size() < 0.5 * r || t1 - t0 < 1e-9;
            let Some((u, v)) = (if ends { None } else { s.halves() }) else {
                match spans.last_mut() {
                    Some(l) if l.1 == t0 => l.1 = t1,
                    _ => spans.push((t0, t1)),
                }
                return;
            };
            let m = 0.5 * (t0 + t1);
            go(&u, t0, m, p, r, spans);
            go(&v, m, t1, p, r, spans);
        }
        go(self, 0.0, 1.0, p, r, &mut spans);
        spans
            .into_iter()
            .map(|(t0, t1)| {
                let t = self.nearest_within(p, t0, t1);
                (t, dist(self.at(t), p))
            })
            .filter(|(_, d)| *d < r)
            .collect()
    }

    /// The nearest place to `p` between `t0` and `t1`, a span in which the
    /// distance falls and then rises.
    fn nearest_within(&self, p: Pt, t0: f64, t1: f64) -> f64 {
        const N: usize = 16;
        let d = |t: f64| dist(self.at(t), p);
        let at = |i: usize| t0 + (t1 - t0) * i as f64 / N as f64;
        let best = (0..=N).min_by(|i, j| d(at(*i)).total_cmp(&d(at(*j)))).unwrap_or(0);
        // Where the way to `p` stands across the side the distance is least.
        let f = |t: f64| dot(sub(self.at(t), p), self.speed(t));
        let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(N)));
        if f(lo) >= 0.0 {
            return lo;
        }
        if f(hi) <= 0.0 {
            return hi;
        }
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            if f(m) < 0.0 { lo = m } else { hi = m }
        }
        0.5 * (lo + hi)
    }

    /// How near the side comes to its own place at `t` again, once it has gone
    /// away from it. `r` when no nearer than that. Where it turns back at once
    /// it is there still: 0.
    pub fn own_room(&self, t: f64, r: f64) -> f64 {
        let Some((h, k)) = self.h else { return r };
        let to = |p: Pt, q: Pt| (q.0 - p.0, q.1 - p.1);
        let dot = |v: Pt, w: Pt| v.0 * w.0 + v.1 * w.1;
        // The speed is everywhere a mean of the three legs. Where no two of them
        // go against each other, no two speeds do, and it never comes back.
        let (u, v, w) = (to(self.a, h), to(h, k), to(k, self.b));
        if dot(u, v) >= 0.0 && dot(v, w) >= 0.0 && dot(u, w) >= 0.0 {
            return r;
        }
        let (p, way) = (self.at(t), self.speed(t));
        let mut room = r;
        for on in [true, false] {
            let all = if on { 1.0 - t } else { t };
            let at = |d: f64| if on { t + d } else { t - d };
            let mut d = r / way.0.hypot(way.1).max(1e-12);
            while d < all && dist(self.at(at(d)), p) < 1.5 * r {
                d *= 1.5;
            }
            if d >= all {
                continue;
            }
            if dot(self.speed(at(d)), way) <= 0.0 {
                return 0.0;
            }
            let rest = if on { self.part(at(d), 1.0) } else { self.part(0.0, at(d)) };
            room = room.min(rest.nearest_of_all(p).1);
        }
        room
    }

    /// The nearest place of all, with its distance.
    pub fn nearest_of_all(&self, p: Pt) -> (f64, f64) {
        if self.h.is_none() {
            let t = self.foot(p);
            return (t, dist(self.at(t), p));
        }
        const N: usize = 48;
        let d = |i: usize| dist(self.at(i as f64 / N as f64), p);
        let ds: Vec<f64> = (0..=N).map(d).collect();
        let mut best = (0.0, ds[0]);
        for i in 0..=N {
            let (l, r) = (i.saturating_sub(1), (i + 1).min(N));
            if ds[i] <= ds[l] && ds[i] <= ds[r] {
                let t = self.nearest_within(p, l as f64 / N as f64, r as f64 / N as f64);
                let e = dist(self.at(t), p);
                if e < best.1 {
                    best = (t, e);
                }
            }
        }
        best
    }

    /// Where the side, going from its beginning, first gets further than `r`
    /// from `c`. None when it never does.
    pub fn leaves(&self, c: Pt, r: f64) -> Option<f64> {
        let out = |t: f64| dist(self.at(t), c) > r;
        if self.hull().with(c).size() <= r {
            return None;
        }
        let n = if self.h.is_none() { 1 } else { 64 };
        let mut lo = 0.0;
        // A side can leave close to its beginning: begin with small steps.
        let steps = (0..12).rev().map(|k| 1.0 / (n as f64 * f64::powi(2.0, k + 1))).chain((1..=n).map(|i| i as f64 / n as f64));
        for t in steps {
            if out(t) {
                let mut hi = t;
                for _ in 0..50 {
                    let m = 0.5 * (lo + hi);
                    if out(m) { hi = m } else { lo = m }
                }
                return Some(hi);
            }
            lo = t;
        }
        None
    }

    /// Where a cubic crosses itself: the two places.
    pub fn crosses_itself(&self) -> Option<(f64, f64)> {
        let (h, k) = self.h?;
        let p0 = self.a;
        let c = (3.0 * (h.0 - p0.0), 3.0 * (h.1 - p0.1));
        let b = (3.0 * (p0.0 - 2.0 * h.0 + k.0), 3.0 * (p0.1 - 2.0 * h.1 + k.1));
        let a = (self.b.0 - p0.0 + 3.0 * (h.0 - k.0), self.b.1 - p0.1 + 3.0 * (h.1 - k.1));
        // a(s² − q) + b·s + c = 0 for the sum s and the product q of the two.
        let ba = cross(b, a);
        let aa = dot(a, a);
        if aa == 0.0 || ba == 0.0 {
            return None;
        }
        let s = -cross(c, a) / ba;
        let q = s * s + (dot(b, a) * s + dot(c, a)) / aa;
        let disc = s * s - 4.0 * q;
        if !(disc > 0.0) {
            return None;
        }
        let r = disc.sqrt();
        let (t0, t1) = (0.5 * (s - r), 0.5 * (s + r));
        (t0 > 0.0 && t1 < 1.0 && t1 - t0 > 1e-9).then_some((t0, t1))
    }
}

/// The real roots of a·t² + b·t + c.
fn quadratic_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return Vec::new();
    }
    if a.abs() < 1e-14 * scale {
        return if b == 0.0 { Vec::new() } else { vec![-c / b] };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return Vec::new();
    }
    // The form that loses no digits when b² is much larger than 4ac.
    let q = -0.5 * (b + if b < 0.0 { -disc.sqrt() } else { disc.sqrt() });
    if q == 0.0 { vec![0.0] } else { vec![q / a, c / q] }
}

/// How straight a piece must be before its chord stands for it. Two sides that
/// cross twice within less than this are not seen to cross, which is far below
/// what counts as touching.
const FLAT: f64 = 2e-5;

/// The places where two sides cross, as (place on `s`, place on `u`), in the
/// order along `s`.
///
/// Each side stands for a fixed row of chords, and a crossing is one of two
/// chords; so two sides that end on different sides of each other are always
/// seen to cross an odd number of times. The place is then worked out to the
/// last digits on the curves themselves. `cut` says where the pieces of `u` are
/// halved: not in the middle, so that two equal discs do not have a corner of
/// both rows exactly where they cross.
pub fn crossings(s: &Side, u: &Side, cut: f64) -> Vec<(f64, f64)> {
    struct Part {
        s: Side,
        t0: f64,
        t1: f64,
        flat: bool,
    }
    fn part(s: Side, t0: f64, t1: f64) -> Part {
        Part { s, t0, t1, flat: t1 - t0 < 1e-7 || s.is_flat(FLAT) }
    }
    fn halves(p: &Part, at: f64) -> (Part, Part) {
        let (l, r) = p.s.split(at);
        let m = p.t0 + (p.t1 - p.t0) * at;
        (part(l, p.t0, m), part(r, m, p.t1))
    }
    fn chords(p: &Part, q: &Part) -> Option<(f64, f64)> {
        let (a, b, c, d) = (p.s.a, p.s.b, q.s.a, q.s.b);
        let left = |o: Pt, e: Pt, x: Pt| cross(sub(e, o), sub(x, o)) >= 0.0;
        if left(c, d, a) == left(c, d, b) || left(a, b, c) == left(a, b, d) {
            return None;
        }
        let den = cross(sub(b, a), sub(d, c));
        if den == 0.0 {
            return None;
        }
        let x = (cross(sub(c, a), sub(d, c)) / den).clamp(0.0, 1.0);
        let y = (cross(sub(c, a), sub(b, a)) / den).clamp(0.0, 1.0);
        Some((p.t0 + (p.t1 - p.t0) * x, q.t0 + (q.t1 - q.t0) * y))
    }
    fn go(p: &Part, q: &Part, cut: f64, out: &mut Vec<(f64, f64)>) {
        let (hp, hq) = (p.s.hull(), q.s.hull());
        if !hp.meets(&hq) {
            return;
        }
        match (p.flat, q.flat) {
            (true, true) => out.extend(chords(p, q)),
            (pf, qf) if !pf && (qf || hp.size() >= hq.size()) => {
                let (l, r) = halves(p, 0.5);
                go(&l, q, cut, out);
                go(&r, q, cut, out);
            }
            _ => {
                let (l, r) = halves(q, cut);
                go(p, &l, cut, out);
                go(p, &r, cut, out);
            }
        }
    }
    let mut found = Vec::new();
    go(&part(*s, 0.0, 1.0), &part(*u, 0.0, 1.0), cut, &mut found);
    let both_straight = s.is_straight() && u.is_straight();
    let mut out: Vec<(f64, f64)> = found
        .into_iter()
        .map(|c| if both_straight { c } else { exactly(s, u, c) })
        .collect();
    out.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
    // Two that come out as one place are a touch.
    let mut kept: Vec<(f64, f64)> = Vec::new();
    for c in out {
        match kept.last() {
            Some(k) if (k.0 - c.0).abs() < 1e-9 && (k.1 - c.1).abs() < 1e-9 => {
                kept.pop();
            }
            _ => kept.push(c),
        }
    }
    kept
}

/// Newton's way from a crossing of two chords to that of the curves. Where it
/// goes astray (the curves almost touch) the crossing of the chords stands.
fn exactly(s: &Side, u: &Side, seed: (f64, f64)) -> (f64, f64) {
    let (mut t, mut v) = seed;
    let gap = |t: f64, v: f64| dist(s.at(t), u.at(v));
    let first = gap(t, v);
    for _ in 0..30 {
        let r = sub(u.at(v), s.at(t));
        let (ds, du) = (s.speed(t), u.speed(v));
        let den = cross(ds, du);
        if den == 0.0 {
            break;
        }
        let (dt, dv) = (cross(r, du) / den, cross(r, ds) / den);
        if !dt.is_finite() || !dv.is_finite() {
            break;
        }
        t = (t + dt).clamp(0.0, 1.0);
        v = (v + dv).clamp(0.0, 1.0);
        if dt.abs() < 1e-16 && dv.abs() < 1e-16 {
            break;
        }
    }
    let near = dist(s.at(t), s.at(seed.0)) < 0.01;
    if near && gap(t, v) <= first { (t, v) } else { seed }
}

/// The end point of a path command that has one.
fn end_of(c: &PathCommand) -> Option<Pt> {
    match *c {
        PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } | PathCommand::SmoothQuadTo { x, y } => Some((x, y)),
        PathCommand::CurveTo { x, y, .. }
        | PathCommand::SmoothCurveTo { x, y, .. }
        | PathCommand::QuadTo { x, y, .. }
        | PathCommand::ArcTo { x, y, .. } => Some((x, y)),
        PathCommand::ClosePath => None,
    }
}

/// One piece of a path as a chain of sides, and whether it has a `Z`. The
/// closing side is not in it. `C` is a curve, `Q` the cubic that is the same
/// curve; `S`, `T` and `A` are straight, as they are painted.
pub fn piece_sides(piece: &[PathCommand]) -> (Vec<Side>, bool) {
    let mut at = piece.first().and_then(end_of).unwrap_or((0.0, 0.0));
    let mut sides = Vec::new();
    let mut closed = false;
    for c in piece.iter().skip(1) {
        let Some(end) = end_of(c) else {
            closed = true;
            continue;
        };
        let side = match *c {
            PathCommand::CurveTo { x1, y1, x2, y2, .. } => Side::curve(at, (x1, y1), (x2, y2), end),
            PathCommand::QuadTo { x1, y1, .. } => {
                Side::curve(at, lerp(at, (x1, y1), 2.0 / 3.0), lerp(end, (x1, y1), 2.0 / 3.0), end)
            }
            _ => Side::line(at, end),
        };
        if !side.is_nothing() {
            sides.push(side);
        }
        at = end;
    }
    (sides, closed)
}

/// A chain of sides closed by a straight one where it is open.
pub fn closed_ring(mut sides: Vec<Side>) -> Ring {
    if let (Some(first), Some(last)) = (sides.first(), sides.last()) {
        if first.a != last.b {
            sides.push(Side::line(last.b, first.a));
        }
    }
    sides
}

pub fn ring_of_points(points: &[Pt]) -> Ring {
    let sides = points.windows(2).filter(|w| w[0] != w[1]).map(|w| Side::line(w[0], w[1])).collect();
    closed_ring(sides)
}

impl Outline {
    pub fn even_odd(rings: Vec<Ring>) -> Self {
        Outline { rings, rule: PolyFillRule::EvenOdd }
    }
    pub fn non_zero(rings: Vec<Ring>) -> Self {
        Outline { rings, rule: PolyFillRule::NonZero }
    }
    pub fn from_path(d: &[PathCommand], rule: PolyFillRule) -> Self {
        let rings = path_pieces(d)
            .iter()
            .map(|p| closed_ring(piece_sides(p).0))
            .filter(|r| !r.is_empty())
            .collect();
        Outline { rings, rule }
    }
    pub fn from_points(points: &[Pt], rule: PolyFillRule) -> Self {
        let ring = ring_of_points(points);
        Outline { rings: if ring.is_empty() { Vec::new() } else { vec![ring] }, rule }
    }
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty()
    }
    pub fn sides(&self) -> impl Iterator<Item = &Side> {
        self.rings.iter().flatten()
    }
    pub fn mapped(&self, t: &Transform) -> Outline {
        let rings = self.rings.iter().map(|r| r.iter().map(|s| s.mapped(t)).collect()).collect();
        Outline { rings, rule: self.rule }
    }
    pub fn is_finite(&self) -> bool {
        self.sides().all(Side::is_finite)
    }
    pub fn is_in_reach(&self) -> bool {
        self.sides().all(Side::is_in_reach)
    }
    pub fn is_straight(&self) -> bool {
        self.sides().all(Side::is_straight)
    }
    /// The box of the curves themselves; None without a ring.
    pub fn bounds(&self) -> Option<Bx> {
        let mut b = None;
        for s in self.sides() {
            let c = s.bounds();
            b = Some(b.map_or(c, |b: Bx| b.with((c.0, c.1)).with((c.2, c.3))));
        }
        b
    }
    /// The anchors, ring by ring.
    pub fn anchors(&self) -> PolygonSet {
        self.rings.iter().map(|r| r.iter().map(|s| s.a).collect()).collect()
    }
    /// The rings made of corners, no further from the curves than about `eps`:
    /// for hit tests, never for a result.
    pub fn corners(&self, eps: f64) -> PolygonSet {
        self.rings
            .iter()
            .map(|r| {
                let mut out = Vec::new();
                r.iter().for_each(|s| s.corners(eps, &mut out));
                out
            })
            .collect()
    }
    /// Each ring `M … Z`; a last side that is straight is drawn by the `Z` alone.
    pub fn to_path(&self) -> Vec<PathCommand> {
        let mut d = Vec::new();
        for ring in &self.rings {
            let Some(first) = ring.first() else { continue };
            d.push(PathCommand::MoveTo { x: first.a.0, y: first.a.1 });
            for (i, s) in ring.iter().enumerate() {
                if i + 1 < ring.len() || !s.is_straight() {
                    d.push(s.command());
                }
            }
            d.push(PathCommand::ClosePath);
        }
        d
    }
}

impl Side {
    /// The path command that draws the side from where it begins.
    pub fn command(&self) -> PathCommand {
        let (x, y) = self.b;
        match self.h {
            None => PathCommand::LineTo { x, y },
            Some((h, k)) => PathCommand::CurveTo { x1: h.0, y1: h.1, x2: k.0, y2: k.1, x, y },
        }
    }
}

/// How often the rings go round a point, asked along a ray to the right, or
/// downward when `down`. The point must not lie on a side.
pub fn winding(rings: &[Ring], p: Pt, down: bool) -> i32 {
    rings.iter().flatten().map(|s| ray(s, p, down)).sum()
}

/// The crossings of a side with the ray from `p`, each counted with its way.
pub fn ray(s: &Side, p: Pt, down: bool) -> i32 {
    // Along the ray is `u`, across it `v`.
    let uv = |q: Pt| if down { (q.1, q.0) } else { (q.0, q.1) };
    let (pu, pv) = uv(p);
    let hull = s.hull();
    let (u1, v0, v1) = if down { (hull.3, hull.0, hull.2) } else { (hull.2, hull.1, hull.3) };
    if u1 < pu || v1 < pv || v0 > pv {
        return 0;
    }
    let mut cuts = vec![0.0];
    cuts.extend(s.turns(if down { 0 } else { 1 }));
    cuts.push(1.0);
    let mut n = 0;
    for w in cuts.windows(2) {
        let end = |t: f64| uv(if t == 0.0 { s.a } else if t == 1.0 { s.b } else { s.at(t) });
        let (e0, e1) = (end(w[0]), end(w[1]));
        // Half open, so that two sides count a common end once.
        let up = e0.1 <= pv && e1.1 > pv;
        if !up && !(e1.1 <= pv && e0.1 > pv) {
            continue;
        }
        let u = match s.h {
            None => e0.0 + (e1.0 - e0.0) * (pv - e0.1) / (e1.1 - e0.1),
            Some(_) => {
                let (mut lo, mut hi) = (w[0], w[1]);
                for _ in 0..60 {
                    let m = 0.5 * (lo + hi);
                    if (uv(s.at(m)).1 <= pv) == up { lo = m } else { hi = m }
                }
                uv(s.at(0.5 * (lo + hi))).0
            }
        };
        if u > pu {
            n += if up { 1 } else { -1 };
        }
    }
    // Downward the same way round has the other sign.
    if down { -n } else { n }
}

/// Whether the rule says inside for this winding.
pub fn inside(rule: PolyFillRule, winding: i32) -> bool {
    match rule {
        PolyFillRule::EvenOdd => winding.rem_euclid(2) == 1,
        PolyFillRule::NonZero => winding != 0,
    }
}

/// The signed area of a ring.
pub fn ring_area(ring: &[Side]) -> f64 {
    let Some(first) = ring.first() else { return 0.0 };
    // About a point of the ring, so that a small one far out keeps its digits.
    let o = first.a;
    let back = |p: Pt| sub(p, o);
    0.5 * ring
        .iter()
        .map(|s| Side { a: back(s.a), h: s.h.map(|(h, k)| (back(h), back(k))), b: back(s.b) }.sweep())
        .sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: f64 = 0.5522847498307933;

    /// The quarter of a disc about the origin from the top to the right.
    fn quarter(r: f64) -> Side {
        Side::curve((0.0, -r), (K * r, -r), (r, -K * r), (r, 0.0))
    }

    #[test]
    fn a_part_of_a_side_lies_on_it_and_a_whole_one_keeps_its_numbers() {
        let q = quarter(40.0);
        assert_eq!(q.part(0.0, 1.0), q);
        let p = q.part(0.2, 0.7);
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!(dist(p.at(t), q.at(0.2 + 0.5 * t)) < 1e-12, "{t}");
        }
        assert_eq!(q.part(0.7, 0.2), p.reversed());
    }

    #[test]
    fn two_discs_cross_where_the_page_says() {
        // BOOLEAN.md: radius 40 about 100,100 and 150,100, crossing 125,68.773145.
        let q = quarter(40.0);
        let left = q.mapped(&Transform::translate(100.0, 100.0));
        let right = Side::curve((-40.0, 0.0), (-40.0, -40.0 * K), (-40.0 * K, -40.0), (0.0, -40.0))
            .mapped(&Transform::translate(150.0, 100.0));
        let c = crossings(&left, &right, 0.47);
        assert_eq!(c.len(), 1);
        let p = left.at(c[0].0);
        assert!(dist(p, (125.0, 68.773145)) < 1e-6, "{p:?}");
        assert!(dist(p, right.at(c[0].1)) < 1e-12);
        let first = left.part(0.0, c[0].0);
        let (h, k) = first.h.unwrap();
        assert!(dist(h, (109.459467, 60.0)) < 1e-6 && dist(k, (118.152010, 63.283592)) < 1e-6);
    }

    #[test]
    fn sides_that_end_apart_cross_an_odd_number_of_times() {
        // A wave across a straight side, by many angles.
        for i in 0..200 {
            let a = i as f64 * 0.031;
            let turn = Transform { a: a.cos(), b: a.sin(), c: -a.sin(), d: a.cos(), e: 3.0, f: 1.0 };
            let wave = Side::curve((-10.0, -1.0), (0.0, 30.0), (0.0, -30.0), (10.0, 1.0)).mapped(&turn);
            let line = Side::line((-12.0, 0.0), (12.0, 0.0)).mapped(&turn);
            assert_eq!(crossings(&wave, &line, 0.47).len(), 3, "{i}");
        }
    }

    #[test]
    fn a_loop_finds_itself() {
        let l = Side::curve((0.0, 0.0), (30.0, 20.0), (-10.0, 20.0), (20.0, 0.0));
        let (t, u) = l.crosses_itself().unwrap();
        assert!(dist(l.at(t), l.at(u)) < 1e-12);
        assert_eq!(quarter(5.0).crosses_itself(), None);
    }

    #[test]
    fn the_nearest_place_is_found_each_time_a_side_comes_by() {
        // An arch that comes down to 0,0 and to 1,0 again.
        let s = Side::curve((0.0, 0.0), (0.0, 40.0), (0.02, 40.0), (0.02, 0.0));
        let near = s.nearest((0.01, 5.0), 0.05);
        assert_eq!(near.len(), 2, "{near:?}");
        assert!(s.is_near((0.01, 5.0), 0.05) && !s.is_near((0.5, 5.0), 0.05));
        let (t, d) = quarter(40.0).nearest_of_all((0.0, 0.0));
        assert!((d - 40.0).abs() < 0.02 && (0.0..=1.0).contains(&t));
    }

    #[test]
    fn a_ray_counts_a_disc_once_and_a_hole_back() {
        let ring = |r: f64| -> Ring {
            let q = quarter(r);
            let turn = Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 0.0, f: 0.0 };
            let mut ring = vec![q];
            for i in 0..3 {
                let next = ring[i].mapped(&turn);
                ring.push(next);
            }
            ring
        };
        let set = [ring(10.0), ring(4.0)];
        for down in [false, true] {
            assert_eq!(winding(&set, (1.0, 0.5), down).abs(), 2);
            assert_eq!(winding(&set, (6.0, 0.0), down).abs(), 1);
            assert_eq!(winding(&set, (6.0, 0.0), down), winding(&set[..1], (1.0, 0.5), down));
            assert_eq!(winding(&set, (0.0, -10.5), down), 0);
        }
        let area = ring_area(&set[0]);
        assert!((area.abs() - std::f64::consts::PI * 100.0).abs() < 0.1, "{area}");
    }

    /// At a corner of the Pen both handles lie on the anchors, and the curve
    /// stands still there. By rounding it seemed to turn just before its end.
    #[test]
    fn a_side_of_the_pen_does_not_fold_at_its_ends() {
        for i in 0..2000 {
            let (a, b) = ((15.0, 137.0), (i as f64 * 0.7 - 300.0, 198.0 + (i % 37) as f64));
            assert!(Side::curve(a, a, b, b).folds().is_empty(), "{b:?}");
        }
        // One that does go past its end and back folds once.
        let past = Side::curve((0.0, 0.0), (0.0, 0.0), (30.0, 40.0), (15.0, 20.0));
        assert_eq!(past.folds().len(), 1);
        // One that turns twice, each time level with its other end.
        let twice = Side::curve((0.0, 0.0), (300.0, 0.0), (-200.0, 0.0), (100.0, 0.0));
        assert_eq!(twice.folds().len(), 2);
    }

    /// Where halving a curve gives the same curve again, the search ends.
    #[test]
    fn the_search_near_a_curve_ends_with_huge_numbers() {
        let (a, b) = (1e17 + 16.0, 1e17 + 32.0);
        assert!(!Side::curve((a, a), (b, a), (b, b), (b, b)).is_near((b, a), 0.01));
    }

    /// Here the halves are two curves by turns, each a half of the other.
    #[test]
    fn the_search_near_a_curve_ends_where_two_halves_take_turns() {
        let a = 2.0_f64.powi(56);
        let (b, c) = (a + 16.0, a + 32.0);
        let s = Side::curve((a, 0.0), (b, 0.001), (c, 0.0), (c, 0.0));
        assert!(!s.is_near((b, 0.0), 0.01));
        assert!(s.nearest((b, 0.0), 0.01).len() < 2);
    }

    /// Numbers whose sum is too large for a number, and what is not a number.
    #[test]
    fn the_search_near_a_curve_ends_with_what_is_not_a_number() {
        for x in [1.7e308, f64::INFINITY, f64::NAN] {
            let s = Side::curve((-x, 0.0), (x, x), (x, -x), (x, 0.0));
            assert!(!s.is_near((3.0, 0.0), 0.01), "{x}");
            assert!(s.nearest((3.0, 0.0), 0.01).is_empty(), "{x}");
        }
    }

    /// Curves that come back beside themselves: a loop from a place to the same
    /// place, and a hairpin whose legs are square to its chord.
    #[test]
    fn a_hairpin_and_a_loop_have_little_room() {
        let pin = Side::curve((0.0, 0.0), (0.0, 100.0), (0.001, 100.0), (0.001, 0.0));
        assert!(pin.own_room(0.1, 0.015) < 0.01, "{}", pin.own_room(0.1, 0.015));
        let drop = Side::curve((0.0, 0.0), (0.001, 100.0), (-0.001, 100.0), (0.0, 0.0));
        assert!(drop.own_room(0.1, 0.015) < 0.01, "{}", drop.own_room(0.1, 0.015));
        // Every leg goes on along the chord, and yet the last comes back.
        let lean = Side::curve((0.0, 0.0), (0.0001, 100.0), (0.0002, 100.0), (0.0003, 0.0));
        assert!(lean.own_room(0.1, 0.015) < 0.01, "{}", lean.own_room(0.1, 0.015));
        let quarter = Side::curve((0.0, -50.0), (27.6, -50.0), (50.0, -27.6), (50.0, 0.0));
        assert_eq!(quarter.own_room(0.4, 0.015), 0.015);
    }
}
