//! Joining and cutting outlines whose curves stay curves
//! (specification/BOOLEAN.md, *Where the new outline runs* and *How near is
//! touching*).
//!
//! All operands are laid over each other once, as one net:
//!
//! 1. **Places.** Anchors of different operands nearer than [`TOUCH`] become
//!    one place, and a side that passes an anchor so near passes through it.
//! 2. **Runs.** Pieces of sides between the same two places that are nowhere
//!    further apart than [`TOUCH`] become one run.
//! 3. **Crossings** of the runs, less those between which two outlines are
//!    nowhere further apart than [`TOUCH`]: there they only touch.
//! 4. For each edge of the net, how often every leaf goes round the points on
//!    its two sides.
//!
//! A result is then a question asked of the operands that cover a point. The
//! edges where the answer differs between the two sides are its outline. They
//! are joined to rings, and a place in the middle of a side where nothing
//! happens to the result is forgotten again, so the side is whole as it was.

use std::collections::BTreeMap;

use super::boolean::PolyFillRule;
use super::outline::*;
use crate::geometry::element::Transform;

/// Nearer than this is touching.
pub const TOUCH: f64 = 0.01;

/// Crossings nearer to each other than this are one.
const ONE_CROSSING: f64 = 5e-5;

/// Two sides nearer to each other than this cannot be told apart by the search
/// for crossings.
const UNSEEN: f64 = 1e-4;

/// Whose anchors stay on a line that several outlines share.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Whose {
    /// A result of several operands: those of all.
    All,
    /// A result of this operand: its own; on a line of others, all of theirs.
    One(usize),
}

/// Where a side of a result comes from: the part `t0` to `t1` of a side of a
/// leaf, `t0 > t1` when the result goes the other way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    pub operand: usize,
    /// The leaf among the operand's.
    pub leaf: usize,
    pub ring: usize,
    pub index: usize,
    pub t0: f64,
    pub t1: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultSide {
    pub side: Side,
    /// All sides that run here, those of the undermost operand first.
    pub sources: Vec<Source>,
}

/// The outline of a result.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Region {
    pub rings: Vec<Vec<ResultSide>>,
}

impl Region {
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty()
    }
    pub fn outline(&self) -> Outline {
        Outline::even_odd(self.rings.iter().map(|r| r.iter().map(|s| s.side).collect()).collect())
    }

    /// Whether the region's outline is exactly that of this leaf, with the
    /// same anchors and no others.
    pub fn is_leaf(&self, operand: usize, leaf: usize, outline: &Outline) -> bool {
        let mut seen = Vec::new();
        self.rings.len() == outline.rings.len()
            && self.rings.iter().all(|r| {
                whole_ring(r, |s| s.operand == operand && s.leaf == leaf, |ring| {
                    let sides = outline.rings[ring].iter().enumerate();
                    sides.filter(|(_, s)| !s.is_hair()).map(|(i, _)| i).collect()
                })
                    .is_some_and(|(ring, _)| {
                        let new = !seen.contains(&ring);
                        seen.push(ring);
                        new
                    })
            })
    }
}

/// The ring of a leaf that these sides are, all of them whole and in their
/// order, and whether they go its own way. `numbers` gives those of the sides
/// that a ring has.
fn whole_ring(
    sides: &[ResultSide],
    of: impl Fn(&Source) -> bool,
    numbers: impl Fn(usize) -> Vec<usize>,
) -> Option<(usize, bool)> {
    let first = sides.first()?;
    first.sources.iter().filter(|s| of(s)).find_map(|s| {
        let along = s.t0 < s.t1;
        let own = numbers(s.ring);
        let n = own.len();
        let first = own.iter().position(|i| *i == s.index)?;
        let whole = n == sides.len()
            && sides.iter().enumerate().all(|(k, side)| {
                let index = own[if along { (first + k) % n } else { (first + n - k % n) % n }];
                side.sources.iter().any(|o| {
                    of(o) && (o.operand, o.leaf, o.ring, o.index) == (s.operand, s.leaf, s.ring, index)
                        && (o.t0, o.t1) == if along { (0.0, 1.0) } else { (1.0, 0.0) }
                })
            });
        whole.then_some((s.ring, along))
    })
}

struct Leaf {
    operand: usize,
    leaf: usize,
    rule: PolyFillRule,
}

/// A side of a leaf, or one stretch of a side that folds back on itself. Its
/// number is also that of the anchor it begins with.
struct Given {
    leaf: usize,
    ring: usize,
    index: usize,
    /// Which part of the leaf's side this is.
    span: (f64, f64),
    side: Side,
    next: usize,
    prev: usize,
}

/// A side that runs along an edge: the part from `t0` to `t1`, `t0 > t1`
/// when it goes against the edge.
#[derive(Debug, Clone, Copy)]
struct Member {
    given: usize,
    t0: f64,
    t1: f64,
}

impl Member {
    fn reversed(self) -> Self {
        Member { given: self.given, t0: self.t1, t1: self.t0 }
    }
    fn way(&self) -> i32 {
        if self.t0 < self.t1 { 1 } else { -1 }
    }
    /// Whether the side itself ends, or begins, where the member ends.
    fn ends(&self) -> bool {
        self.t1 == 0.0 || self.t1 == 1.0
    }
    fn goes_on(&self, next: &Member) -> bool {
        self.given == next.given && self.t1 == next.t0 && self.way() == next.way()
    }
}

struct Edge {
    v: [usize; 2],
    side: Side,
    members: Vec<Member>,
    /// How often each leaf goes along the edge.
    ways: Vec<(usize, i32)>,
    left: Vec<bool>,
    right: Vec<bool>,
    /// How far other edges stay away where the two sides were asked.
    room: f64,
}

/// An edge in the way a ring goes along it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Step {
    edge: usize,
    along: bool,
}

/// All operands laid over each other.
pub struct Net {
    leaves: Vec<Leaf>,
    given: Vec<Given>,
    places: Vec<Pt>,
    /// The places as a result shows them: the crossings of the sides as given.
    shown: Vec<Pt>,
    edges: Vec<Edge>,
    touch: f64,
    /// Whether to mend a border that is not closed.
    mend: bool,
    /// What leads from here into the coordinates in which rings of straight
    /// sides begin at their leftmost point.
    home: Option<Transform>,
}

/// Lay the operands over each other, the undermost first, each a list of leaf
/// outlines of which it is the union, and ask `f` about the net.
///
/// `f` gives None when the net does not hold together. That happens where two
/// outlines cross so flatly that they only touch, and a third one runs through
/// between them just there. Then the net is made again, with every crossing in
/// it and with another limit of nearness: between 0.008 and 0.012 either is
/// right.
pub fn with_net<T>(operands: &[Vec<Outline>], f: impl Fn(&Net) -> Option<T>) -> Option<T> {
    with_net_at(None, operands, f)
}

/// [`with_net`] for operands that all wear one transform: `home` is its
/// inverse, and rings of straight sides are chained in their own coordinates.
///
/// A leaf out of [`REACH`] counts as one without a ring.
pub fn with_net_at<T>(home: Option<Transform>, operands: &[Vec<Outline>], f: impl Fn(&Net) -> Option<T>) -> Option<T> {
    const TRIES: [Look; 13] = [
        Look { touch: TOUCH, cut: 0.4871, all: false, mend: false },
        Look { touch: 0.0096, cut: 0.5123, all: false, mend: false },
        Look { touch: TOUCH, cut: 0.4691, all: true, mend: false },
        Look { touch: 0.0096, cut: 0.5307, all: true, mend: false },
        Look { touch: 0.0104, cut: 0.4913, all: true, mend: false },
        Look { touch: 0.0090, cut: 0.5211, all: true, mend: false },
        Look { touch: 0.0110, cut: 0.4577, all: true, mend: false },
        Look { touch: 0.0082, cut: 0.4783, all: true, mend: false },
        Look { touch: 0.0118, cut: 0.4833, all: true, mend: false },
        Look { touch: 1e-6, cut: 0.4871, all: true, mend: false },
        Look { touch: TOUCH, cut: 0.4871, all: true, mend: true },
        Look { touch: TOUCH, cut: 0.4871, all: false, mend: true },
        Look { touch: 1e-6, cut: 0.4871, all: true, mend: true },
    ];
    if operands.iter().flatten().any(|l| !l.is_in_reach()) {
        let near = |l: &Outline| if l.is_in_reach() { l.clone() } else { Outline { rings: Vec::new(), rule: l.rule } };
        let operands: Vec<Vec<Outline>> = operands.iter().map(|o| o.iter().map(near).collect()).collect();
        return with_net_at(home, &operands, f);
    }
    TRIES.iter().find_map(|look| {
        let got = Net::new(operands, *look).and_then(|net| f(&Net { home, ..net }));
        #[cfg(test)]
        if got.is_none() {
            tests::FAILED_TRIES.with(|n| n.set(n.get() + 1));
        }
        got
    })
}

/// How a net is made.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Nearer than this is touching.
    pub touch: f64,
    /// Where the search for crossings cuts a side in two: no round number, so
    /// that the cut does not fall on a crossing.
    pub cut: f64,
    /// Whether crossings stay between which two outlines only touch.
    pub all: bool,
    /// Whether a border with a gap is closed over the edges whose two sides
    /// could not be told surely, so that a drawing does not vanish for a
    /// fault nobody can see.
    pub mend: bool,
}

/// One region, by the operands that cover a point.
pub fn region(operands: &[Vec<Outline>], keep: impl Fn(&[bool]) -> bool, whose: Whose) -> Region {
    with_net(operands, |net| net.region(&keep, whose)).unwrap_or_default()
}

/// Whether outlines have an area at all, however thin. One out of [`REACH`]
/// has none that could be worked with.
pub fn has_area(leaves: &[Outline]) -> bool {
    let near: Vec<Outline> = leaves.iter().filter(|l| l.is_in_reach()).cloned().collect();
    let mut rings = near.iter().flat_map(|l| &l.rings);
    if let (Some(one), None) = (rings.next(), rings.next()) {
        let size = one.iter().fold(Bx::EMPTY, |b, s| b.with(s.a).with(s.b)).size();
        if ring_area(one).abs() > 1e-9 * size.max(1e-3) {
            return true;
        }
    }
    let operand = [near];
    with_net(&operand, |net| net.has_some(|c| c[0]))
        .or_else(|| Net::new(&operand, Look { touch: 1e-7, cut: 0.4871, all: true, mend: false }).and_then(|net| net.has_some(|c| c[0])))
        .unwrap_or(false)
        // A thin shape can be nothing but touching sides at the usual limit.
        || Net::new(&operand, Look { touch: 1e-7, cut: 0.4871, all: true, mend: false }).and_then(|net| net.has_some(|c| c[0])).unwrap_or(false)
}

/// Sets of numbers that become one.
struct Sets(Vec<usize>);

impl Sets {
    fn new(n: usize) -> Self {
        Sets((0..n).collect())
    }
    fn of(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    /// The lower number stands for both.
    fn join(&mut self, i: usize, j: usize) {
        let (a, b) = (self.of(i), self.of(j));
        self.0[a.max(b)] = a.min(b);
    }
}

/// The pairs of points nearer to each other than `r`, the nearest first.
fn near_pairs(points: &[Pt], r: f64) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|i, j| points[*i].0.total_cmp(&points[*j].0).then(i.cmp(j)));
    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if points[j].0 - points[i].0 >= r {
                break;
            }
            let d = dist(points[i], points[j]);
            if d < r {
                out.push((d, i.min(j), i.max(j)));
            }
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    out.into_iter().map(|(_, i, j)| (i, j)).collect()
}

/// The pairs of boxes that meet, each with the lower number first.
fn meeting(boxes: &[Bx]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|i, j| boxes[*i].0.total_cmp(&boxes[*j].0).then(i.cmp(j)));
    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if boxes[j].0 > boxes[i].2 {
                break;
            }
            if boxes[i].meets(&boxes[j]) {
                out.push((i.min(j), i.max(j)));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Spans of numbers, for the question which of them meet a given one.
struct Spans {
    /// Lower end, upper end and number, in the order of the lower ends.
    all: Vec<(f64, f64, usize)>,
    /// The highest upper end up to each.
    top: Vec<f64>,
}

impl Spans {
    fn new(spans: impl Iterator<Item = (f64, f64)>) -> Self {
        let mut all: Vec<(f64, f64, usize)> = spans.enumerate().map(|(i, (a, b))| (a, b, i)).collect();
        all.sort_by(|x, y| x.0.total_cmp(&y.0));
        let top = all.iter().scan(f64::NEG_INFINITY, |t, s| { *t = t.max(s.1); Some(*t) }).collect();
        Spans { all, top }
    }
    fn meeting(&self, a: f64, b: f64) -> impl Iterator<Item = usize> + '_ {
        let n = self.all.partition_point(|s| s.0 <= b);
        (0..n).rev().take_while(move |i| self.top[*i] >= a).filter(move |i| self.all[*i].1 >= a).map(|i| self.all[i].2)
    }
}

/// Whether every point of `s` is nearer than `r` to `u`.
fn along(s: &Side, u: &Side, r: f64) -> bool {
    const N: usize = 16;
    (1..N).all(|i| u.is_near(s.at(i as f64 / N as f64), r))
}

fn run_together(s: &Side, u: &Side, r: f64) -> bool {
    (s.is_straight() && u.is_straight()) || (along(s, u, r) && along(u, s, r))
}

/// How far a side gets from its beginning.
fn reach(s: &Side) -> f64 {
    let n = if s.is_straight() { 1 } else { 16 };
    (1..=n).map(|i| dist(s.a, s.at(i as f64 / n as f64))).fold(0.0, f64::max)
}

/// Two sides that begin at one place: above 0 when `s` lies on the left of
/// `u`, looking from the place, and below when on the right. It is asked where
/// they are first clearly apart, so what they do while they touch is not seen.
fn turn(s: &Side, u: &Side, touch: f64) -> f64 {
    let far = 0.999 * reach(s).min(reach(u));
    let at = |g: &Side, r: f64| sub(g.at(g.leaves(g.a, r).unwrap_or(1.0)), g.a);
    let mut r = (1.2 * touch).min(far);
    let mut best = (0.0, 0.0);
    loop {
        let (p, q) = (at(s, r), at(u, r));
        let d = dist(p, q);
        if d > best.0 {
            best = (d, cross(q, p));
            // Opposite ways: left and right are the same. Either will do.
        }
        if d > 1.2 * touch || r >= far {
            return best.1;
        }
        r = (r * 1.3).min(far);
    }
}

/// Where `u`, which runs along `s`, passes the place at `t` on `s`. Where the
/// two cross themselves they pass it twice; the one meant is as far along.
fn same_place(s: &Side, t: f64, u: &Side, touch: f64) -> f64 {
    let p = s.at(t);
    let near = u.nearest(p, 2.0 * touch);
    if near.len() < 2 {
        return u.nearest_of_all(p).0;
    }
    let length = |g: &Side| -> f64 {
        const N: usize = 32;
        (0..N).map(|i| dist(g.at(i as f64 / N as f64), g.at((i + 1) as f64 / N as f64))).sum()
    };
    let part = |g: &Side, t: f64| length(&g.part(0.0, t)) / length(g).max(f64::MIN_POSITIVE);
    let want = part(s, t);
    let off = |x: &(f64, f64)| (part(u, x.0) - want).abs();
    near.iter().min_by(|x, y| off(x).total_cmp(&off(y))).map_or(t, |x| x.0)
}

/// Two runs crossing: the runs and the places on them. A run was moved onto
/// the places at its ends, by less than touching. What crosses what is asked of
/// the moved ones, which hold together; where it is, of the sides as they were
/// given.
#[derive(Debug, Clone, Copy)]
struct Crossing {
    e: [usize; 2],
    t: [f64; 2],
    p: Pt,
    given: Option<([f64; 2], Pt)>,
}

/// A crossing is shown where the sides as given have it only as long as the
/// crossings stand on every run in the order that the net has.
fn in_one_order(crossings: &mut [Crossing], runs: usize) {
    let mut on: Vec<Vec<(usize, usize)>> = vec![Vec::new(); runs];
    for (i, c) in crossings.iter().enumerate() {
        (0..2).for_each(|k| on[c.e[k]].push((i, k)));
    }
    on.iter_mut().for_each(|r| r.sort_by(|x, y| crossings[x.0].t[x.1].total_cmp(&crossings[y.0].t[y.1])));
    loop {
        let shown = |(i, k): (usize, usize)| crossings[i].given.map_or(crossings[i].t[k], |g| g.0[k]);
        let wrong: Vec<usize> = on
            .iter()
            .flat_map(|r| r.windows(2))
            .filter(|w| shown(w[0]) > shown(w[1]))
            .flat_map(|w| [w[0].0, w[1].0])
            .filter(|i| crossings[*i].given.is_some())
            .collect();
        if wrong.is_empty() {
            return;
        }
        wrong.into_iter().for_each(|i| crossings[i].given = None);
    }
}

impl Net {
    pub fn new(operands: &[Vec<Outline>], look: Look) -> Option<Net> {
        let mut net = Net { leaves: Vec::new(), given: Vec::new(), places: Vec::new(), shown: Vec::new(), edges: Vec::new(), touch: look.touch, mend: look.mend, home: None };
        for (operand, leaves) in operands.iter().enumerate() {
            for (leaf, outline) in leaves.iter().enumerate() {
                for (ring, sides) in outline.rings.iter().enumerate() {
                    net.take_ring(ring, sides);
                }
                net.leaves.push(Leaf { operand, leaf, rule: outline.rule });
            }
        }
        let place_of = net.join_anchors();
        let runs = net.runs(&place_of);
        let crossings = net.crossings(&runs, look);
        net.cut_runs(runs, crossings);
        net.ask_both_sides(operands.len());
        Some(net)
    }

    fn take_ring(&mut self, ring: usize, sides: &[Side]) {
        let first = self.given.len();
        for (index, side) in sides.iter().enumerate() {
            if side.is_hair() {
                continue;
            }
            let mut stops = vec![0.0];
            stops.extend(side.folds());
            stops.push(1.0);
            for w in stops.windows(2) {
                let i = self.given.len();
                let leaf = self.leaves.len();
                let part = side.part(w[0], w[1]);
                self.given.push(Given { leaf, ring, index, span: (w[0], w[1]), side: part, next: i + 1, prev: i.wrapping_sub(1) });
            }
        }
        let n = self.given.len();
        if n > first {
            self.given[n - 1].next = first;
            self.given[first].prev = n - 1;
        }
    }

    fn source(&self, m: &Member) -> Source {
        let g = &self.given[m.given];
        let l = &self.leaves[g.leaf];
        let at = |t: f64| if t == 1.0 { g.span.1 } else { g.span.0 + (g.span.1 - g.span.0) * t };
        Source { operand: l.operand, leaf: l.leaf, ring: g.ring, index: g.index, t0: at(m.t0), t1: at(m.t1) }
    }

    fn operand(&self, m: &Member) -> usize {
        self.leaves[self.given[m.given].leaf].operand
    }

    /// The sides of its own ring around an anchor that belong to its own
    /// surroundings, however near they come: each with the span of it that
    /// counts so, and the anchors in between.
    fn surroundings(&self, anchor: usize) -> (Vec<(usize, f64, f64)>, Vec<usize>) {
        let p = self.given[anchor].side.a;
        let r = 1.5 * self.touch;
        let (mut spans, mut anchors) = (Vec::new(), Vec::new());
        let mut s = anchor;
        loop {
            match self.given[s].side.leaves(p, r) {
                Some(t) => {
                    spans.push((s, 0.0, t));
                    break;
                }
                None => spans.push((s, 0.0, 1.0)),
            }
            s = self.given[s].next;
            if s == anchor {
                break;
            }
            anchors.push(s);
        }
        let mut s = self.given[anchor].prev;
        loop {
            match self.given[s].side.reversed().leaves(p, r) {
                Some(t) => {
                    spans.push((s, 1.0 - t, 1.0));
                    break;
                }
                None => spans.push((s, 0.0, 1.0)),
            }
            if s == anchor {
                break;
            }
            anchors.push(s);
            s = self.given[s].prev;
        }
        (spans, anchors)
    }

    /// Rule 1 of the places: anchors near each other are one, the undermost's.
    /// The neighbours on one ring stay apart.
    fn join_anchors(&mut self) -> Vec<usize> {
        let points: Vec<Pt> = self.given.iter().map(|g| g.side.a).collect();
        let mut sets = Sets::new(points.len());
        let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, j) in near_pairs(&points, self.touch) {
            let (a, b) = (sets.of(i), sets.of(j));
            if a == b {
                continue;
            }
            let of = |k: usize| members.get(&k).cloned().unwrap_or_else(|| vec![k]);
            let (ma, mb) = (of(a), of(b));
            let neighbours = ma.iter().any(|&m| {
                let same = |n: &usize| {
                    let (g, h) = (&self.given[m], &self.given[*n]);
                    (g.leaf, g.ring) == (h.leaf, h.ring)
                };
                let mut near = mb.iter().filter(|n| same(n)).peekable();
                near.peek().is_some() && {
                    let own = self.surroundings(m).1;
                    near.any(|n| own.contains(n))
                }
            });
            if !neighbours {
                sets.join(a, b);
                members.remove(&a);
                members.remove(&b);
                members.insert(a.min(b), [ma, mb].concat());
            }
        }
        // Places are numbered in the order of the anchors.
        let mut number = BTreeMap::new();
        (0..points.len())
            .map(|i| {
                let root = sets.of(i);
                *number.entry(root).or_insert_with(|| {
                    self.places.push(points[root]);
                    self.places.len() - 1
                })
            })
            .collect()
    }

    /// Where each side passes a place, in the order along it.
    fn passes(&self, place_of: &[usize]) -> Vec<Vec<(f64, usize)>> {
        let touch = self.touch;
        let mut order: Vec<usize> = (0..self.given.len()).collect();
        order.sort_by(|i, j| self.given[*i].side.a.0.total_cmp(&self.given[*j].side.a.0).then(i.cmp(j)));
        let xs: Vec<f64> = order.iter().map(|&i| self.given[i].side.a.0).collect();
        let mut own: Vec<Option<Vec<(usize, f64, f64)>>> = (0..self.given.len()).map(|_| None).collect();
        let mut out = Vec::with_capacity(self.given.len());
        for (s, g) in self.given.iter().enumerate() {
            let b = g.side.hull().grown(touch);
            let from = xs.partition_point(|x| *x < b.0);
            let mut found: Vec<(f64, f64, usize)> = Vec::new();
            for &v in order[from..].iter().take_while(|&&v| self.given[v].side.a.0 <= b.2) {
                let p = self.given[v].side.a;
                if p.1 < b.1 || p.1 > b.3 {
                    continue;
                }
                for (t, d) in g.side.nearest(p, touch) {
                    if t <= 0.0 || t >= 1.0 {
                        continue;
                    }
                    if (self.given[v].leaf, self.given[v].ring) == (g.leaf, g.ring) {
                        let spans = own[v].get_or_insert_with(|| self.surroundings(v).0);
                        if spans.iter().any(|&(o, t0, t1)| o == s && t >= t0 && t <= t1) {
                            continue;
                        }
                    }
                    // An end that is this place already: only when the side
                    // has been away in between.
                    let r = 1.5 * touch;
                    let ends = [(place_of[s], g.side, t), (place_of[g.next], g.side.reversed(), 1.0 - t)];
                    if ends.iter().any(|(e, side, t)| *e == place_of[v] && side.leaves(p, r).is_none_or(|u| u > *t)) {
                        continue;
                    }
                    found.push((t, d, place_of[v]));
                }
            }
            found.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.2.cmp(&y.2)));
            let mut kept: Vec<(f64, f64, usize)> = Vec::new();
            for f in found {
                match kept.last_mut() {
                    Some(l) if l.2 == f.2 && g.side.part(l.0, f.0).hull().size() < 4.0 * touch => {
                        if f.1 < l.1 {
                            *l = f;
                        }
                    }
                    _ => kept.push(f),
                }
            }
            out.push(kept.into_iter().map(|(t, _, v)| (t, v)).collect());
        }
        out
    }

    /// The pieces of the sides from place to place, those that run together
    /// joined. The line is that of the undermost.
    fn runs(&self, place_of: &[usize]) -> Vec<Edge> {
        let mut by_ends: BTreeMap<(usize, usize), Vec<Edge>> = BTreeMap::new();
        for (s, passed) in self.passes(place_of).into_iter().enumerate() {
            let g = &self.given[s];
            let mut stops = vec![(0.0, place_of[s])];
            stops.extend(passed);
            stops.push((1.0, place_of[g.next]));
            for w in stops.windows(2) {
                let ((t0, v0), (t1, v1)) = (w[0], w[1]);
                let side = g.side.part(t0, t1).joined_to(self.places[v0], self.places[v1]);
                if v0 == v1 && side.hull().size() < 3.0 * self.touch {
                    continue;
                }
                let mut run = Edge {
                    v: [v0, v1],
                    side,
                    members: vec![Member { given: s, t0, t1 }],
                    ways: Vec::new(),
                    left: Vec::new(),
                    right: Vec::new(),
                    room: 0.0,
                };
                if v0 > v1 {
                    run = Edge { v: [v1, v0], side: side.reversed(), members: vec![run.members[0].reversed()], ..run };
                }
                let there = by_ends.entry((run.v[0], run.v[1])).or_default();
                match there.iter_mut().find(|o| run_together(&o.side, &run.side, self.touch)) {
                    Some(o) => {
                        // On a run from a place to itself the ways can differ.
                        let turned = v0 == v1 && dist(o.side.at(0.25), side.at(0.25)) > dist(o.side.at(0.25), side.at(0.75));
                        o.members.push(if turned { run.members[0].reversed() } else { run.members[0] });
                    }
                    None => there.push(run),
                }
            }
        }
        by_ends.into_values().flatten().collect()
    }

    fn crossings(&self, runs: &[Edge], look: Look) -> Vec<Crossing> {
        let Look { touch, cut, all, .. } = look;
        let boxes: Vec<Bx> = runs.iter().map(|e| e.side.hull()).collect();
        let mut out: Vec<Crossing> = Vec::new();
        // A crossing that is joined to a common place by nothing but touching:
        // whether the sides as given cross there, the two runs from the place,
        // and which crossing it is.
        let mut held: Vec<(bool, Step, Step, usize)> = Vec::new();
        for (e, run) in runs.iter().enumerate() {
            let Some((t0, t1)) = run.side.crosses_itself() else { continue };
            if run.side.part(t0, t1).hull().size() > 1e-3 {
                let m = run.members[0];
                let mut on = self.given[m.given].side.crosses_itself().map(|(t, u)| [t, u].map(|t| (t - m.t0) / (m.t1 - m.t0)));
                on.iter_mut().for_each(|t| t.sort_by(f64::total_cmp));
                let given = on.filter(|t| t[0] > 0.0 && t[1] < 1.0).map(|t| (t, self.on_given(run, t[0])));
                out.push(Crossing { e: [e, e], t: [t0, t1], p: run.side.at(t0), given });
            }
        }
        for (i, j) in meeting(&boxes) {
            let (s, u) = (&runs[i].side, &runs[j].side);
            if s.is_straight() && u.is_straight() && runs[i].v.iter().any(|v| runs[j].v.contains(v)) {
                continue;
            }
            let shared: Vec<usize> = runs[i].v.iter().copied().filter(|v| runs[j].v.contains(v)).collect();
            let found: Vec<(f64, f64)> = crossings(s, u, cut)
                .into_iter()
                .filter(|c| shared.iter().all(|v| dist(s.at(c.0), self.places[*v]) >= touch))
                .collect();
            // Between two crossings nowhere further apart: only touching.
            let thin = |c: (f64, f64), d: (f64, f64)| {
                let (x, y) = (s.part(c.0, d.0), u.part(c.1, d.1));
                along(&x, &y, touch) && along(&y, &x, touch)
            };
            // That is said of two outlines. One that crosses itself does so,
            // and what is thin of it goes as a piece.
            let leaf = |m: &Member| self.given[m.given].leaf;
            let one = all || runs[i].members.iter().any(|m| runs[j].members.iter().any(|o| leaf(m) == leaf(o)));
            // Where two sides leave a common place in one direction they are at
            // first nearer to each other than the search for crossings sees. A
            // crossing found there is the place itself, and so is every one
            // before it: the furthest is asked first.
            let mut found = found;
            for (a, va) in [(0.0, 0), (1.0, 1)] {
                for (b, vb) in [(0.0, 0), (1.0, 1)] {
                    if runs[i].v[va] != runs[j].v[vb] {
                        continue;
                    }
                    let off = |c: &(f64, f64)| ((c.0 - a).abs(), (c.1 - b).abs());
                    let mut order: Vec<(f64, f64)> = found.iter().map(off).collect();
                    order.sort_by(|x, y| y.0.total_cmp(&x.0));
                    // What is common to the two up to there: further along `s`
                    // first, so only one that is further along `u` is asked yet.
                    let mut common: Vec<(f64, f64)> = Vec::new();
                    for (t, v) in order {
                        if common.last().is_some_and(|c| v <= c.1) {
                            continue;
                        }
                        let (x, y) = (s.part(a, (a - t).abs()), u.part(b, (b - v).abs()));
                        if along(&x, &y, UNSEEN) && along(&y, &x, UNSEEN) {
                            common.push((t, v));
                        }
                    }
                    found.retain(|c| !common.iter().any(|m| off(c).0 <= m.0 && off(c).1 <= m.1));
                }
            }
            let mut kept: Vec<(f64, f64)> = Vec::new();
            for c in found {
                match kept.last() {
                    Some(k) if !one && thin(*k, c) => {
                        kept.pop();
                    }
                    _ => kept.push(c),
                }
            }
            // Where the sides as given cross, in the order along `s`. Two that
            // lie on each other cross a thousand times by the rounding of their
            // numbers, so this is worked out once for the pair.
            let mut as_given = if kept.is_empty() { Vec::new() } else { self.as_given(&runs[i], &runs[j], cut) };
            as_given.sort_by(|x, y| x.0.total_cmp(&y.0));
            for c in kept {
                // Where the two are nearly in line the sides as given can
                // cross far from here. The nearest that is thin from here is
                // meant: past a few that are not, none is.
                const FEW: usize = 4;
                let p = s.at(c.0);
                let far = |d: &(f64, f64)| dist(p, s.at(d.0));
                let at = as_given.partition_point(|d| d.0 < c.0);
                let before = as_given[..at].iter().rev().take(FEW).find(|d| thin(c, **d));
                let after = as_given[at..].iter().take(FEW).find(|d| thin(c, **d));
                let real = before.into_iter().chain(after).copied().min_by(|x, y| far(x).total_cmp(&far(y)));
                let n = out.len();
                for (a, va) in [(0.0, runs[i].v[0]), (1.0, runs[i].v[1])] {
                    for (b, vb) in [(0.0, runs[j].v[0]), (1.0, runs[j].v[1])] {
                        if !one && va == vb && thin((a, b), c) {
                            let step = |edge, end: f64| Step { edge, along: end == 0.0 };
                            held.push((real.is_some(), step(i, a), step(j, b), n));
                        }
                    }
                }
                let given = real.map(|d| ([d.0, d.1], self.on_given(&runs[i], d.0)));
                out.push(Crossing { e: [i, j], t: [c.0, c.1], p, given });
            }
        }
        if !held.is_empty() {
            let gone = self.only_touching(runs, &held);
            let mut n = 0;
            out.retain(|_| {
                n += 1;
                !gone.contains(&(n - 1))
            });
        }
        out
    }

    /// The place at `t` of a run, on the side whose line it is as it was given.
    fn on_given(&self, run: &Edge, t: f64) -> Pt {
        let m = run.members[0];
        self.given[m.given].side.at(m.t0 + (m.t1 - m.t0) * t)
    }

    /// Where the sides of two runs cross that were moved onto places, before
    /// they were moved: as places on the runs.
    fn as_given(&self, a: &Edge, b: &Edge, cut: f64) -> Vec<(f64, f64)> {
        let (m, o) = (a.members[0], b.members[0]);
        let on = |m: Member, t: f64| (t - m.t0) / (m.t1 - m.t0);
        crossings(&self.given[m.given].side, &self.given[o.given].side, cut)
            .into_iter()
            .map(|(t, u)| (on(m, t), on(o, u)))
            .filter(|(t, u)| (0.0..=1.0).contains(t) && (0.0..=1.0).contains(u))
            .collect()
    }

    /// Two outlines that meet in a place and cross near it: which of these
    /// crossings are none, because on the whole the two only touch there, or
    /// because it is in the place itself that they cross.
    fn only_touching(&self, runs: &[Edge], held: &[(bool, Step, Step, usize)]) -> Vec<usize> {
        // Each ring as it goes along the runs, and where a run stands in it.
        let mut rings: BTreeMap<(usize, usize), Vec<(usize, f64, Step)>> = BTreeMap::new();
        for (e, run) in runs.iter().enumerate() {
            for m in &run.members {
                let g = &self.given[m.given];
                let at = (m.given, m.t0.min(m.t1), Step { edge: e, along: m.way() > 0 });
                rings.entry((g.leaf, g.ring)).or_default().push(at);
            }
        }
        rings.values_mut().for_each(|r| r.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1))));
        // What comes after a step that leaves a place, looking back through it.
        let behind = |out: Step| -> Option<(&Vec<(usize, f64, Step)>, usize, bool)> {
            rings.values().find_map(|r| {
                r.iter().position(|x| x.2.edge == out.edge).map(|k| {
                    let forward = r[k].2.along == out.along;
                    (r, k, forward)
                })
            })
        };
        let from = |s: Step| if s.along { runs[s.edge].side } else { runs[s.edge].side.reversed() };
        let back = |r: &Vec<(usize, f64, Step)>, k: usize, forward: bool, n: usize| {
            let len = r.len();
            let i = if forward { (k + len * n.div_ceil(len) - n) % len } else { (k + n) % len };
            let s = r[i].2;
            if forward { Step { edge: s.edge, along: !s.along } } else { s }
        };
        let mut gone = Vec::new();
        for &(real, a, b, n) in held {
            let (Some((ra, ka, fa)), Some((rb, kb, fb))) = (behind(a), behind(b)) else { continue };
            let mut other = None;
            for k in 1..=ra.len().max(rb.len()) {
                let (x, y) = (back(ra, ka, fa, k), back(rb, kb, fb, k));
                if x.edge != y.edge {
                    other = Some((x, y));
                    break;
                }
            }
            let Some((x, y)) = other else { continue };
            let both = held.iter().any(|h| (h.1, h.2) == (x, y) || (h.1, h.2) == (y, x));
            let (after, before) = (turn(&from(a), &from(b), self.touch), turn(&from(x), &from(y), self.touch));
            if both || !real || after * before < 0.0 {
                gone.push(n);
            }
        }
        gone
    }

    /// The edges: the runs, cut at the crossings.
    fn cut_runs(&mut self, runs: Vec<Edge>, mut crossings: Vec<Crossing>) {
        in_one_order(&mut crossings, runs.len());
        let points: Vec<Pt> = crossings.iter().map(|c| c.p).collect();
        let mut sets = Sets::new(points.len());
        for (i, j) in near_pairs(&points, ONE_CROSSING) {
            sets.join(i, j);
        }
        // A crossing at an end of one of its runs is at that place.
        let mut place: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, c) in crossings.iter().enumerate() {
            let root = sets.of(i);
            for v in c.e.iter().flat_map(|e| runs[*e].v) {
                if dist(self.places[v], c.p) < 1e-6 {
                    place.entry(root).or_insert(v);
                }
            }
        }
        self.shown = self.places.clone();
        // On each run: the place on the moved one, that on the given one, and
        // the number of the place.
        let mut cuts: Vec<Vec<(f64, f64, usize)>> = runs.iter().map(|_| Vec::new()).collect();
        for (i, c) in crossings.iter().enumerate() {
            let root = sets.of(i);
            let v = *place.entry(root).or_insert_with(|| {
                self.places.push(points[root]);
                self.shown.push(crossings[root].given.map_or(points[root], |g| g.1));
                self.places.len() - 1
            });
            for k in 0..2 {
                cuts[c.e[k]].push((c.t[k], c.given.map_or(c.t[k], |g| g.0[k]), v));
            }
        }
        for (run, mut cuts) in runs.into_iter().zip(cuts) {
            cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut stops: Vec<(f64, f64, usize)> = vec![(0.0, 0.0, run.v[0])];
            for c in cuts {
                let l = stops[stops.len() - 1];
                if l.2 != c.2 || run.side.part(l.0, c.0).hull().size() > 1e-3 {
                    stops.push(c);
                }
            }
            if stops.len() > 1 {
                let l = stops[stops.len() - 1];
                if l.2 == run.v[1] && run.side.part(l.0, 1.0).hull().size() <= 1e-3 {
                    stops.pop();
                }
            }
            stops.push((1.0, 1.0, run.v[1]));
            // The places of the cuts on each side that runs here. The first is
            // the one whose line this is.
            let on: Vec<Vec<f64>> = run
                .members
                .iter()
                .enumerate()
                .map(|(k, m)| {
                    stops
                        .iter()
                        .enumerate()
                        .map(|(i, &(_, t, _))| {
                            if i == 0 {
                                m.t0
                            } else if i + 1 == stops.len() {
                                m.t1
                            } else if k == 0 {
                                m.t0 + (m.t1 - m.t0) * t
                            } else {
                                let side = self.given[m.given].side.part(m.t0, m.t1);
                                m.t0 + (m.t1 - m.t0) * same_place(&run.side, t, &side, self.touch)
                            }
                        })
                        .collect()
                })
                .collect();
            for (i, w) in stops.windows(2).enumerate() {
                let ((t0, _, v0), (t1, _, v1)) = (w[0], w[1]);
                let side = run.side.part(t0, t1).joined_to(self.places[v0], self.places[v1]);
                let members: Vec<Member> = run
                    .members
                    .iter()
                    .zip(&on)
                    .map(|(m, on)| Member { given: m.given, t0: on[i], t1: on[i + 1] })
                    .collect();
                let mut ways: BTreeMap<usize, i32> = BTreeMap::new();
                for m in &run.members {
                    *ways.entry(self.given[m.given].leaf).or_default() += m.way();
                }
                self.edges.push(Edge { v: [v0, v1], side, members, ways: ways.into_iter().collect(), left: Vec::new(), right: Vec::new(), room: 0.0 });
            }
        }
        self.join_equal_edges();
    }

    /// Where several sides cross in nearly one point, short pieces of two of
    /// them can come to lie on each other between the same two places. They are
    /// one edge: neither has a left and a right without the other.
    fn join_equal_edges(&mut self) {
        let mut by_ends: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        let mut kept: Vec<Edge> = Vec::with_capacity(self.edges.len());
        for e in std::mem::take(&mut self.edges) {
            let [a, b] = e.v;
            let there = by_ends.entry((a.min(b), a.max(b))).or_default();
            let short = |s: &Side| s.hull().size() < 1e-3;
            let equal = |o: &Edge| a != b && ((o.side.is_straight() && e.side.is_straight()) || (short(&o.side) && short(&e.side)));
            match there.iter().copied().find(|i| equal(&kept[*i])) {
                Some(i) => {
                    let o = &mut kept[i];
                    let same = o.v == e.v;
                    o.members.extend(e.members.iter().map(|m| if same { *m } else { m.reversed() }));
                    for (leaf, n) in e.ways {
                        let n = if same { n } else { -n };
                        match o.ways.iter_mut().find(|w| w.0 == leaf) {
                            Some(w) => w.1 += n,
                            None => o.ways.push((leaf, n)),
                        }
                    }
                }
                None => {
                    there.push(kept.len());
                    kept.push(e);
                }
            }
        }
        kept.iter_mut().for_each(|e| e.ways.retain(|w| w.1 != 0));
        self.edges = kept;
    }

    /// For each edge, which operands cover its left and its right side.
    fn ask_both_sides(&mut self, operands: usize) {
        let hulls: Vec<Bx> = self.edges.iter().map(|e| e.side.hull()).collect();
        let across = Spans::new(hulls.iter().map(|b| (b.0, b.2)));
        let along = Spans::new(hulls.iter().map(|b| (b.1, b.3)));
        let answers: Vec<(Vec<bool>, Vec<bool>, f64)> = (0..self.edges.len())
            .map(|i| {
                let e = &self.edges[i];
                let (t, room) = self.clearest(i, &hulls, &across);
                let (p, way) = (e.side.at(t), e.side.speed(t));
                let down = way.1.abs() < way.0.abs();
                let mut around = vec![0i32; self.leaves.len()];
                let on_ray: Vec<usize> = if down { across.meeting(p.0, p.0).collect() } else { along.meeting(p.1, p.1).collect() };
                for j in on_ray {
                    let (o, b) = (&self.edges[j], &hulls[j]);
                    let beyond = if down { b.3 >= p.1 } else { b.2 >= p.0 };
                    if !beyond || o.ways.is_empty() {
                        continue;
                    }
                    let n = if i == j { own_ray(&o.side, t, p, down) } else { ray(&o.side, p, down) };
                    if n != 0 {
                        o.ways.iter().for_each(|(l, w)| around[*l] += n * w);
                    }
                }
                // `around` is asked just beyond the edge, on the ray. On the
                // other side the ray crosses the edge itself too.
                let own = if down { if way.0 < 0.0 { 1 } else { -1 } } else if way.1 > 0.0 { 1 } else { -1 };
                let beyond = self.covered(&around, operands);
                e.ways.iter().for_each(|(l, w)| around[*l] += own * w);
                let before = self.covered(&around, operands);
                // Left of a way to the right is below on the screen's own
                // numbers (y grows), so where the ray downward goes.
                let beyond_is_left = if down { way.0 > 0.0 } else { way.1 < 0.0 };
                if beyond_is_left { (beyond, before, room) } else { (before, beyond, room) }
            })
            .collect();
        for (e, (left, right, room)) in self.edges.iter_mut().zip(answers) {
            (e.left, e.right, e.room) = (left, right, room);
        }
    }

    fn covered(&self, around: &[i32], operands: usize) -> Vec<bool> {
        let mut c = vec![false; operands];
        for (l, n) in self.leaves.iter().zip(around) {
            c[l.operand] |= inside(l.rule, *n);
        }
        c
    }

    /// A place on the edge that no other edge comes near to, or the one that
    /// has the most room.
    fn clearest(&self, i: usize, hulls: &[Bx], across: &Spans) -> (f64, f64) {
        const TRY: [f64; 15] = [
            0.5, 0.3, 0.7, 0.15, 0.85, 0.4, 0.6, 0.05, 0.95, 0.22, 0.78, 0.01, 0.99, 0.35, 0.65,
        ];
        let side = &self.edges[i].side;
        let r = 1.5 * self.touch;
        // Where it is crowded many places are tried. Then all that comes near to
        // the side is looked up once.
        let mut close: Option<Vec<usize>> = None;
        let mut best = (TRY[0], -1.0);
        let long = side.hull().size();
        for (k, t) in TRY.into_iter().enumerate() {
            // In a cusp a side has no left and no right.
            let v = side.speed(t);
            if v.0.hypot(v.1) < 1e-2 * long {
                continue;
            }
            let p = side.at(t);
            if k == 2 {
                let wide = hulls[i].grown(r);
                close = Some(across.meeting(wide.0, wide.2).filter(|&j| j != i && wide.meets(&hulls[j])).collect());
            }
            let is_by = |j: &usize| *j != i && hulls[*j].from(p) < r;
            let others: Vec<usize> = match &close {
                Some(close) => close.iter().copied().filter(is_by).collect(),
                None => across.meeting(p.0 - r, p.0 + r).filter(is_by).collect(),
            };
            let own = side.own_room(t, r);
            if own >= r && others.iter().all(|&j| !self.edges[j].side.is_near(p, r)) {
                return (t, f64::INFINITY);
            }
            let room = others.iter().map(|&j| self.edges[j].side.nearest_of_all(p).1).fold(own, f64::min);
            if room > best.1 {
                best = (t, room);
            }
        }
        best
    }

    /// Whether any point at all is covered so. None when the net is broken.
    fn has_some(&self, keep: impl Fn(&[bool]) -> bool) -> Option<bool> {
        self.border(&keep).map(|steps| !steps.is_empty())
    }

    /// All sets of operands that cover some point together.
    pub fn covers(&self) -> Vec<Vec<bool>> {
        let mut sets: Vec<Vec<bool>> = self.edges.iter().flat_map(|e| [e.left.clone(), e.right.clone()]).collect();
        sets.sort();
        sets.dedup();
        sets.retain(|s| s.contains(&true));
        sets
    }

    /// The edges on the border of what `keep` says, with the inside on the left.
    fn steps(&self, keep: &impl Fn(&[bool]) -> bool) -> Vec<Step> {
        self.edges
            .iter()
            .enumerate()
            .filter_map(|(edge, e)| match (keep(&e.left), keep(&e.right)) {
                (true, false) => Some(Step { edge, along: true }),
                (false, true) => Some(Step { edge, along: false }),
                _ => None,
            })
            .collect()
    }

    fn ends(&self, s: Step) -> (usize, usize) {
        let [a, b] = self.edges[s.edge].v;
        if s.along { (a, b) } else { (b, a) }
    }

    fn side(&self, s: Step) -> Side {
        let side = self.edges[s.edge].side;
        if s.along { side } else { side.reversed() }
    }

    /// The steps, if they make closed ways: as many must come to every place
    /// as leave it.
    fn border(&self, keep: &impl Fn(&[bool]) -> bool) -> Option<Vec<Step>> {
        let steps = self.steps(keep);
        let mut over = vec![0i32; self.places.len()];
        for s in &steps {
            let (a, b) = self.ends(*s);
            over[a] += 1;
            over[b] -= 1;
        }
        if over.iter().all(|n| *n == 0) {
            return Some(steps);
        }
        if self.mend { self.mended(&steps, over) } else { None }
    }

    /// The steps with their gaps closed over edges whose two sides could not
    /// be told surely, on the ways that change the least area. `over` says how
    /// many more steps leave a place than come to it. None when there is no
    /// such way.
    fn mended(&self, steps: &[Step], mut over: Vec<i32>) -> Option<Vec<Step>> {
        let mut way = vec![0i32; self.edges.len()];
        for s in steps {
            way[s.edge] = if s.along { 1 } else { -1 };
        }
        let sure = 1.5 * self.touch.max(TOUCH);
        let cost: Vec<Option<f64>> = self
            .edges
            .iter()
            .map(|e| {
                let size = e.side.hull().size();
                (e.room < sure || size < sure).then_some(size * e.room.min(sure) + 1e-12)
            })
            .collect();
        let mut at: Vec<Vec<usize>> = vec![Vec::new(); over.len()];
        for (i, e) in self.edges.iter().enumerate().filter(|(i, _)| cost[*i].is_some()) {
            e.v.iter().for_each(|v| at[*v].push(i));
        }
        while let Some(from) = over.iter().position(|n| *n < 0) {
            // The cheapest way from here to a place that more steps leave. No
            // cost is below 0 or no number, so its bits stand in its own order.
            let mut best: Vec<(f64, Option<Step>)> = vec![(f64::INFINITY, None); over.len()];
            best[from].0 = 0.0;
            let mut next = std::collections::BinaryHeap::from([std::cmp::Reverse((0u64, from))]);
            let to = loop {
                let std::cmp::Reverse((bits, a)) = next.pop()?;
                if bits != best[a].0.to_bits() {
                    continue;
                }
                if over[a] > 0 {
                    break a;
                }
                for &edge in &at[a] {
                    let along = self.edges[edge].v[0] == a;
                    let (_, b) = self.ends(Step { edge, along });
                    let cost = best[a].0 + cost[edge].unwrap_or(f64::INFINITY);
                    if way[edge] != if along { 1 } else { -1 } && cost < best[b].0 {
                        best[b] = (cost, Some(Step { edge, along }));
                        next.push(std::cmp::Reverse((cost.to_bits(), b)));
                    }
                }
            };
            let mut at = to;
            while let Some(s) = best[at].1 {
                way[s.edge] += if s.along { 1 } else { -1 };
                at = self.ends(s).0;
            }
            over[from] += 1;
            over[to] -= 1;
        }
        Some((0..way.len()).filter(|e| way[*e] != 0).map(|edge| Step { edge, along: way[edge] > 0 }).collect())
    }

    /// The region of the points for whose covering operands `keep` says yes.
    /// None when the net does not hold together there.
    pub fn region(&self, keep: &impl Fn(&[bool]) -> bool, whose: Whose) -> Option<Region> {
        let mut steps = self.border(keep)?;
        // Pieces first, then holes and gaps, into which no circle fits.
        for inner in [true, false] {
            let loops = self.loops(&steps, |around| pair_wedges(around, inner));
            let mut gone: Vec<Step> = Vec::new();
            for l in loops {
                let sides: Vec<Side> = l.iter().map(|s| self.side(*s)).collect();
                let area = ring_area(&sides);
                if (area > 0.0) == inner && self.is_thin(&sides, area) {
                    gone.extend(l);
                }
            }
            steps.retain(|s| !gone.contains(s));
        }
        let straight = steps.iter().all(|s| self.edges[s.edge].side.is_straight());
        let loops = straight
            .then(|| self.chained(&steps))
            .flatten()
            .unwrap_or_else(|| self.loops(&steps, |around| self.pair_best(around)));
        Some(Region { rings: loops.iter().map(|l| self.ring(l, whose)).collect() })
    }

    /// The steps as closed loops. `pair` is asked where more than two meet:
    /// it gets them in their order around the place and says which step that
    /// arrives goes on with which that leaves.
    fn loops(&self, steps: &[Step], pair: impl Fn(&[Turn]) -> Vec<(usize, usize)>) -> Vec<Vec<Step>> {
        let mut at: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
        for (i, s) in steps.iter().enumerate() {
            let (a, b) = self.ends(*s);
            at.entry(a).or_default().push((i, true));
            at.entry(b).or_default().push((i, false));
        }
        let mut next = vec![usize::MAX; steps.len()];
        for meet in at.values() {
            if let [x, y] = meet[..] {
                let (i, o) = if x.1 { (y.0, x.0) } else { (x.0, y.0) };
                next[i] = o;
                continue;
            }
            let around = self.around(steps, meet);
            let mut free: Vec<usize> = (0..around.len()).collect();
            for (i, o) in pair(&around) {
                next[around[i].step] = around[o].step;
                free.retain(|k| *k != i && *k != o);
            }
            // What the order around the place left over goes as it comes.
            while let Some(i) = free.iter().position(|k| !around[*k].leaves) {
                let i = free.remove(i);
                let Some(o) = free.iter().position(|k| around[*k].leaves) else { break };
                next[around[i].step] = around[free.remove(o)].step;
            }
        }
        let mut used = vec![false; steps.len()];
        let mut out = Vec::new();
        for i in 0..steps.len() {
            let mut l = Vec::new();
            let mut k = i;
            while k != usize::MAX && !used[k] {
                used[k] = true;
                l.push(steps[k]);
                k = next[k];
            }
            if !l.is_empty() {
                out.push(l);
            }
        }
        out
    }

    /// The rings of straight sides alone, as the polygon arithmetic chains them
    /// (BOOLEAN.md, *The arithmetic on polygons*, 5 and 6): each begins at its
    /// leftmost point and goes clockwise as a rule. None when two of them
    /// would cross in a place where they meet.
    fn chained(&self, steps: &[Step]) -> Option<Vec<Vec<Step>>> {
        struct End {
            step: usize,
            place: usize,
            left: bool,
            slope: f64,
        }
        // Brought home, equal numbers may differ in their last digits.
        let round = |x: f64| (x * 1e9).round() / 1e9;
        let point = |v: usize| match self.home {
            None => self.places[v],
            Some(t) => {
                let p = t.apply_point(self.places[v].0, self.places[v].1);
                (round(p.0), round(p.1))
            }
        };
        let mut ends: Vec<End> = Vec::with_capacity(2 * steps.len());
        for (step, s) in steps.iter().enumerate() {
            let [a, b] = self.edges[s.edge].v;
            let (p, q) = (point(a), point(b));
            let (l, r) = if (p.0, p.1) <= (q.0, q.1) { (a, b) } else { (b, a) };
            let d = sub(point(r), point(l));
            let slope = if d.0 == 0.0 { f64::INFINITY } else { d.1 / d.0 };
            ends.push(End { step, place: l, left: true, slope });
            ends.push(End { step, place: r, left: false, slope });
        }
        ends.sort_by(|x, y| {
            let (p, q) = (point(x.place), point(y.place));
            (p.0.total_cmp(&q.0)).then(p.1.total_cmp(&q.1)).then(x.left.cmp(&y.left)).then(x.slope.total_cmp(&y.slope)).then(x.step.cmp(&y.step))
        });
        let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut other = vec![[usize::MAX; 2]; steps.len()];
        for (i, e) in ends.iter().enumerate() {
            at.entry(e.place).or_default().push(i);
            other[e.step][usize::from(e.left)] = i;
        }
        let mut used = vec![false; ends.len()];
        let mut out = Vec::new();
        for start in 0..ends.len() {
            if used[start] {
                continue;
            }
            let mut ring: Vec<Step> = Vec::new();
            let mut i = start;
            loop {
                let (step, to) = (ends[i].step, other[ends[i].step][usize::from(!ends[i].left)]);
                (used[i], used[to]) = (true, true);
                let edge = steps[step].edge;
                ring.push(Step { edge, along: self.edges[edge].v[0] == ends[i].place });
                let there = &at[&ends[to].place];
                let next = there.iter().copied().find(|j| *j > to && !used[*j]);
                match next.or_else(|| there.iter().rev().copied().find(|j| *j < to && !used[*j])) {
                    Some(j) => i = j,
                    None => break,
                }
            }
            self.without_repeats(ring, &mut out);
        }
        self.none_cross(&out).then_some(out)
    }

    /// A ring that comes to a place twice is two: the part between goes first.
    fn without_repeats(&self, mut ring: Vec<Step>, out: &mut Vec<Vec<Step>>) {
        loop {
            let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
            let twice = ring.iter().enumerate().find_map(|(j, s)| {
                let v = self.ends(*s).0;
                seen.insert(v, j).map(|i| (i, j))
            });
            let Some((i, j)) = twice else { break };
            let part: Vec<Step> = ring.drain(i..j).collect();
            self.without_repeats(part, out);
        }
        out.push(ring);
    }

    /// Whether rings that meet in a place only touch there.
    fn none_cross(&self, rings: &[Vec<Step>]) -> bool {
        let mut at: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
        for ring in rings {
            for (i, s) in ring.iter().enumerate() {
                let v = self.ends(*s).0;
                let p = self.places[v];
                let angle = |q: Pt| (q.1 - p.1).atan2(q.0 - p.0);
                let (a, b) = (angle(self.side(ring[(i + ring.len() - 1) % ring.len()]).a), angle(self.side(*s).b));
                at.entry(v).or_default().push((a.min(b), a.max(b)));
            }
        }
        at.values().filter(|w| w.len() > 1).all(|w| {
            let apart = |x: &(f64, f64), y: &(f64, f64)| {
                let within = |t: f64| x.0 < t && t < x.1;
                within(y.0) == within(y.1)
            };
            (0..w.len()).all(|i| (i + 1..w.len()).all(|j| apart(&w[i], &w[j])))
        })
    }

    /// What meets in a place, in the order around it.
    fn around(&self, steps: &[Step], meet: &[(usize, bool)]) -> Vec<Turn> {
        let mut turns: Vec<Turn> = meet
            .iter()
            .map(|&(step, leaves)| {
                let side = self.side(steps[step]);
                let out = if leaves { side } else { side.reversed() };
                let mut members = self.members(steps[step]);
                if !leaves {
                    members.iter_mut().for_each(|m| *m = m.reversed());
                }
                Turn { step, leaves, out, members, angle: 0.0 }
            })
            .collect();
        let r = 0.9 * turns.iter().map(|t| reach(&t.out)).fold(f64::INFINITY, f64::min);
        for t in &mut turns {
            let d = sub(t.out.at(t.out.leaves(t.out.a, r).unwrap_or(1.0)), t.out.a);
            t.angle = d.1.atan2(d.0);
        }
        turns.sort_by(|x, y| x.angle.total_cmp(&y.angle).then(x.step.cmp(&y.step)));
        // Two that still touch there are asked again further on.
        let n = turns.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let gap = (turns[j].angle - turns[i].angle).rem_euclid(std::f64::consts::TAU);
            if gap * r < 1.5 * self.touch && turn(&turns[j].out, &turns[i].out, self.touch) < 0.0 {
                turns.swap(i, j);
            }
        }
        turns
    }

    /// The members of an edge in the way of the step.
    fn members(&self, s: Step) -> Vec<Member> {
        let m = &self.edges[s.edge].members;
        if s.along { m.clone() } else { m.iter().map(|m| m.reversed()).collect() }
    }

    /// Which goes on with which, so that no two ways cross: a side goes on as
    /// itself where it can, else an outline as itself.
    fn pair_best(&self, around: &[Turn]) -> Vec<(usize, usize)> {
        let n = around.len();
        if n > 24 {
            return pair_wedges(around, true);
        }
        let value = |i: usize, j: usize| -> Option<i32> {
            let (x, y) = (&around[i], &around[j]);
            if x.leaves == y.leaves {
                return None;
            }
            let (a, l) = if x.leaves { (y, x) } else { (x, y) };
            let on = a.members.iter().any(|m| l.members.iter().any(|o| m.reversed().goes_on(o)));
            let ring = a.members.iter().any(|m| {
                let m = m.reversed();
                let next = if m.way() > 0 { self.given[m.given].next } else { self.given[m.given].prev };
                m.ends() && l.members.iter().any(|o| o.given == next && o.way() == m.way() && (o.t0 == 0.0 || o.t0 == 1.0))
            });
            Some(if on { 40 } else if ring { 20 } else if wedge(around, i, j) { 1 } else { 0 })
        };
        // best[i][j]: the best pairing of those from i to before j.
        let mut best = vec![vec![None::<(i32, usize)>; n + 1]; n + 1];
        (0..=n).for_each(|i| best[i][i] = Some((0, 0)));
        for len in (2..=n).step_by(2) {
            for i in 0..=n - len {
                let j = i + len;
                for k in (i + 1..j).step_by(2) {
                    let (Some(v), Some((a, _)), Some((b, _))) = (value(i, k), best[i + 1][k], best[k + 1][j]) else { continue };
                    if best[i][j].is_none_or(|(o, _)| v + a + b > o) {
                        best[i][j] = Some((v + a + b, k));
                    }
                }
            }
        }
        let mut out = Vec::new();
        let mut open = vec![(0, n)];
        while let Some((i, j)) = open.pop() {
            if i >= j {
                continue;
            }
            let Some((_, k)) = best[i][j] else { return pair_wedges(around, true) };
            out.push(if around[i].leaves { (k, i) } else { (i, k) });
            open.push((i + 1, k));
            open.push((k + 1, j));
        }
        out
    }

    /// Whether no circle of the diameter of touching fits into the loop. The
    /// inside is on the left where the area is above 0.
    fn is_thin(&self, sides: &[Side], area: f64) -> bool {
        let r = 0.5 * self.touch;
        let round: f64 = sides
            .iter()
            .map(|s| {
                let n = if s.is_straight() { 1 } else { 8 };
                (0..n).map(|i| dist(s.at(i as f64 / n as f64), s.at((i + 1) as f64 / n as f64))).sum::<f64>()
            })
            .sum();
        // Every point inside is nearer to the border than the largest circle's
        // radius, so the area is at most this radius along the whole border.
        if area.abs() > 1.1 * r * round {
            return false;
        }
        let boxes: Vec<Bx> = sides.iter().map(Side::hull).collect();
        let r = 0.95 * r;
        !sides.iter().any(|s| {
            let n = (s.hull().size() / (2.0 * self.touch)).clamp(32.0, 400.0) as usize;
            (0..=n).any(|i| {
                let t = i as f64 / n as f64;
                let way = s.speed(t);
                let l = way.0.hypot(way.1);
                if l == 0.0 {
                    return false;
                }
                let k = r.copysign(area) / l;
                let c = add(s.at(t), (-way.1 * k, way.0 * k));
                sides.iter().zip(&boxes).all(|(o, b)| b.from(c) >= 0.99 * r || !o.is_near(c, 0.99 * r))
                    && sides.iter().map(|s| ray(s, c, false)).sum::<i32>() != 0
            })
        })
    }

    /// One ring of a result: which places on it are anchors, and the sides
    /// between them.
    fn ring(&self, steps: &[Step], whose: Whose) -> Vec<ResultSide> {
        let n = steps.len();
        let members: Vec<Vec<Member>> = steps.iter().map(|s| self.members(*s)).collect();
        // Whether there is an anchor after step i.
        let stays: Vec<bool> = (0..n)
            .map(|i| {
                let (a, b) = (&members[i], &members[(i + 1) % n]);
                let own = |m: &&Member| match whose {
                    Whose::All => true,
                    Whose::One(o) => self.operand(m) == o,
                };
                let some_own = a.iter().chain(b).any(|m| own(&m));
                let counts = |m: &&Member| !some_own || own(m);
                let ends = a.iter().filter(counts).any(|m| m.ends()) || b.iter().filter(counts).any(|m| m.reversed().ends());
                ends || !a.iter().filter(counts).any(|m| b.iter().any(|o| m.goes_on(o)))
            })
            .collect();
        // A ring begins where it began, if that is an anchor.
        let first = if stays[n - 1] { 0 } else { stays.iter().position(|s| *s).map_or(0, |i| (i + 1) % n) };
        let mut out: Vec<ResultSide> = Vec::new();
        // The sides that ran along everything since the last anchor.
        let mut run: Vec<Member> = Vec::new();
        let mut begin = 0;
        for k in 0..n {
            let i = (first + k) % n;
            if k == 0 || stays[(i + n - 1) % n] {
                (run, begin) = (members[i].clone(), i);
            } else {
                let on: Vec<Member> = run
                    .iter()
                    .filter_map(|m| members[i].iter().find(|o| m.goes_on(o)).map(|o| Member { t1: o.t1, ..*m }))
                    .collect();
                if on.is_empty() {
                    out.push(self.result_side(&run, steps[begin], steps[(i + n - 1) % n]));
                    (run, begin) = (members[i].clone(), i);
                } else {
                    run = on;
                }
            }
            if stays[i] || k + 1 == n {
                out.push(self.result_side(&run, steps[begin], steps[i]));
                run.clear();
            }
        }
        self.with_own_numbers(out)
    }

    fn result_side(&self, run: &[Member], first: Step, last: Step) -> ResultSide {
        let mut run = run.to_vec();
        run.sort_by_key(|m| m.given);
        let m = run[0];
        let (a, b) = (self.shown[self.ends(first).0], self.shown[self.ends(last).1]);
        ResultSide {
            side: self.given[m.given].side.part(m.t0, m.t1).joined_to(a, b),
            sources: run.iter().map(|m| self.source(m)).collect(),
        }
    }

    /// A ring neither cut nor joined to another has the numbers it had.
    fn with_own_numbers(&self, mut ring: Vec<ResultSide>) -> Vec<ResultSide> {
        let numbers = |leaf: (usize, usize), r: usize| {
            self.given.iter().filter(|g| {
                let l = &self.leaves[g.leaf];
                (l.operand, l.leaf) == leaf && g.ring == r
            }).map(|g| g.index).collect::<Vec<_>>()
        };
        let leaves: Vec<(usize, usize)> = ring.first().map_or(Vec::new(), |s| s.sources.iter().map(|s| (s.operand, s.leaf)).collect());
        for leaf in leaves {
            let of = |s: &Source| (s.operand, s.leaf) == leaf;
            if whole_ring(&ring, of, |r| numbers(leaf, r)).is_none() {
                continue;
            }
            for side in &mut ring {
                let Some(s) = side.sources.iter().find(|s| of(s)) else { continue };
                let own = self.given.iter().find(|g| {
                    let l = &self.leaves[g.leaf];
                    (l.operand, l.leaf, g.ring, g.index) == (s.operand, s.leaf, s.ring, s.index)
                });
                if let Some(g) = own {
                    side.side = if s.t0 < s.t1 { g.side } else { g.side.reversed() };
                }
            }
            break;
        }
        ring
    }
}

/// The rays of an edge from a place on itself, without that place.
fn own_ray(side: &Side, t: f64, p: Pt, down: bool) -> i32 {
    if side.is_straight() {
        return 0;
    }
    let axis = if down { 0 } else { 1 };
    // The part around the place that goes one way crosses the ray only there.
    let turns = side.turns(axis);
    let lo = turns.iter().copied().filter(|u| *u <= t).fold(0.0, f64::max);
    let hi = turns.iter().copied().filter(|u| *u > t).fold(1.0, f64::min);
    let mut n = 0;
    if lo > 0.0 {
        n += ray(&side.part(0.0, lo), p, down);
    }
    if hi < 1.0 {
        n += ray(&side.part(hi, 1.0), p, down);
    }
    n
}

/// One of the edges that meet in a place, looked at from there.
struct Turn {
    step: usize,
    leaves: bool,
    out: Side,
    members: Vec<Member>,
    angle: f64,
}

/// Whether the inside lies between these two, side by side around the place.
fn wedge(around: &[Turn], i: usize, j: usize) -> bool {
    let n = around.len();
    let (l, a) = if around[i].leaves { (i, j) } else { (j, i) };
    a == (l + 1) % n
}

/// Pairs that hold the inside between them (`inner`), or the outside.
fn pair_wedges(around: &[Turn], inner: bool) -> Vec<(usize, usize)> {
    let n = around.len();
    (0..n)
        .filter(|&i| !around[i].leaves)
        .filter_map(|i| {
            let o = if inner { (i + n - 1) % n } else { (i + 1) % n };
            around[o].leaves.then_some((i, o))
        })
        .collect()
}

#[cfg(test)]
#[path = "outline_boolean_tests.rs"]
pub(crate) mod tests;
