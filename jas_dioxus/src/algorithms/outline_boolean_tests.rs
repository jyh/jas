//! Tests of `outline_boolean`: the examples of BOOLEAN.md with their numbers,
//! and random shapes held against the page's own five rules by a checker that
//! uses none of the net's arithmetic.
use super::*;
use std::cell::Cell;

thread_local! {
    /// How often a net did not hold together and was made again.
    pub static FAILED_TRIES: Cell<usize> = const { Cell::new(0) };
}

const K: f64 = 0.5522847498307933;

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Outline {
    Outline::from_points(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], PolyFillRule::NonZero)
}
pub fn disc(cx: f64, cy: f64, rx: f64, ry: f64) -> Outline {
    let p = |x: f64, y: f64| (cx + rx * x, cy + ry * y);
    Outline::non_zero(vec![vec![
        Side::curve(p(0.0, -1.0), p(K, -1.0), p(1.0, -K), p(1.0, 0.0)),
        Side::curve(p(1.0, 0.0), p(1.0, K), p(K, 1.0), p(0.0, 1.0)),
        Side::curve(p(0.0, 1.0), p(-K, 1.0), p(-1.0, K), p(-1.0, 0.0)),
        Side::curve(p(-1.0, 0.0), p(-1.0, -K), p(-K, -1.0), p(0.0, -1.0)),
    ]])
}
fn polygon(points: &[Pt]) -> Outline {
    Outline::from_points(points, PolyFillRule::NonZero)
}

fn any(c: &[bool]) -> bool {
    c.contains(&true)
}
fn all(c: &[bool]) -> bool {
    !c.contains(&false)
}
fn odd(c: &[bool]) -> bool {
    c.iter().filter(|x| **x).count() % 2 == 1
}
/// The first less the last.
fn less(c: &[bool]) -> bool {
    c[0] && !c[c.len() - 1]
}

fn union(ops: &[Outline]) -> Region {
    region(&each(ops), any, Whose::All)
}
fn each(ops: &[Outline]) -> Vec<Vec<Outline>> {
    ops.iter().map(|o| vec![o.clone()]).collect()
}
fn anchors(r: &Region) -> Vec<Vec<Pt>> {
    r.rings.iter().map(|r| r.iter().map(|s| s.side.a).collect()).collect()
}

/// The rings hold these anchors, wherever they begin and whichever way they go.
#[track_caller]
fn assert_rings(r: &Region, want: &[&[Pt]]) {
    let got = anchors(r);
    let same = |a: &[Pt], b: &[Pt]| {
        let n = a.len();
        n == b.len()
            && (0..n).any(|k| {
                (0..n).all(|i| dist(a[(i + k) % n], b[i]) < 1e-5) || (0..n).all(|i| dist(a[(n + k - i) % n], b[i]) < 1e-5)
            })
    };
    assert_eq!(got.len(), want.len(), "{got:?}");
    for w in want {
        assert!(got.iter().any(|g| same(g, w)), "no ring {w:?} in {got:?}");
    }
}
fn anchor_count(r: &Region) -> Vec<usize> {
    let mut n: Vec<usize> = r.rings.iter().map(Vec::len).collect();
    n.sort_unstable();
    n
}

#[test]
fn two_discs_united_are_one_ring_of_eight_curves() {
    let r = union(&[disc(100.0, 100.0, 40.0, 40.0), disc(150.0, 100.0, 40.0, 40.0)]);
    assert_rings(&r, &[&[
        (100.0, 60.0), (125.0, 68.773145), (150.0, 60.0), (190.0, 100.0),
        (150.0, 140.0), (125.0, 131.226855), (100.0, 140.0), (60.0, 100.0),
    ]]);
    let s = r.rings[0].iter().find(|s| s.side.a == (100.0, 60.0) || s.side.b == (100.0, 60.0));
    assert!(s.is_some());
    let cut = r.rings[0].iter().map(|s| s.side).find(|s| dist(s.a, (100.0, 60.0)) < 1e-9 && s.b.0 > 100.0)
        .or_else(|| r.rings[0].iter().map(|s| s.side.reversed()).find(|s| dist(s.a, (100.0, 60.0)) < 1e-9 && s.b.0 > 100.0))
        .unwrap();
    let (h, k) = cut.h.unwrap();
    assert!(dist(h, (109.459467, 60.0)) < 1e-6 && dist(k, (118.152010, 63.283592)) < 1e-6);
}

#[test]
fn the_crossing_of_two_discs_under_a_third_is_no_anchor() {
    let r = union(&[disc(0.0, 0.0, 40.0, 40.0), disc(50.0, 0.0, 40.0, 40.0), disc(25.0, 31.0, 20.0, 20.0)]);
    let under = (25.0, 31.226855);
    assert!(anchors(&r).iter().flatten().all(|p| dist(*p, under) > 1.0));
    assert_eq!(r.rings.len(), 1);
}

#[test]
fn outlines_that_run_together() {
    let r = union(&[rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 0.0, 10.0, 10.0)]);
    assert_rings(&r, &[&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (0.0, 10.0)]]);
    let r = union(&[rect(0.0, 0.0, 10.0, 10.0), rect(5.0, 0.0, 15.0, 5.0)]);
    assert_rings(&r, &[&[
        (0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 5.0), (10.0, 5.0), (10.0, 10.0), (0.0, 10.0),
    ]]);
    let ops = [rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 2.0, 10.0, 6.0)];
    let r = region(&each(&ops), less, Whose::One(0));
    assert_rings(&r, &[&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]);
    // The cut's line is not the first one's own: the anchors of the others stay.
    let ops = [rect(0.0, 0.0, 30.0, 30.0), rect(10.0, 10.0, 5.0, 5.0), rect(10.0, 10.0, 10.0, 10.0)];
    let r = region(&each(&ops), less, Whose::One(0));
    assert_eq!(anchor_count(&r), [4, 6]);
}

#[test]
fn a_touched_side_stays_whole() {
    let ops = [rect(0.0, -10.0, 60.0, 20.0), disc(20.0, 0.0, 20.0, 20.0)];
    let r = region(&each(&ops), less, Whose::One(0));
    assert_eq!(anchor_count(&r), [5, 5]);
    let left: &[Pt] = &[(0.0, -10.0), (2.675644, -10.0), (0.0, 0.0), (2.675644, 10.0), (0.0, 10.0)];
    let right = anchors(&r).into_iter().find(|a| a.contains(&(60.0, 10.0))).unwrap();
    assert_rings(&r, &[left, &right]);
}

#[test]
fn the_table_of_nearness() {
    let a = rect(0.0, 0.0, 10.0, 10.0);
    let beside = |x: f64| rect(x, 0.0, 10.0, 10.0);
    // A gap.
    assert_rings(&union(&[a.clone(), beside(10.005)]), &[&[
        (0.0, 0.0), (10.0, 0.0), (20.005, 0.0), (20.005, 10.0), (10.0, 10.0), (0.0, 10.0),
    ]]);
    assert_eq!(anchor_count(&union(&[a.clone(), beside(10.02)])), [4, 4]);
    // An overlap.
    let both = |x: f64| region(&each(&[a.clone(), beside(x)]), all, Whose::All);
    assert!(both(9.995).is_empty());
    assert_rings(&both(9.98), &[&[(9.98, 0.0), (10.0, 0.0), (10.0, 10.0), (9.98, 10.0)]]);
    // Two curves.
    let discs = |x: f64| union(&[disc(0.0, 0.0, 50.0, 50.0), disc(x, 0.0, 50.0, 50.0)]);
    let near = discs(99.995);
    assert_eq!(near.rings.len(), 2);
    assert!(near.is_leaf(0, 0, &disc(0.0, 0.0, 50.0, 50.0)) == false);
    assert_rings(&near, &[
        &[(0.0, -50.0), (50.0, 0.0), (0.0, 50.0), (-50.0, 0.0)],
        &[(99.995, -50.0), (149.995, 0.0), (99.995, 50.0), (49.995, 0.0)],
    ]);
    let far = discs(99.98);
    assert_rings(&far, &[&[
        (0.0, -50.0), (49.99, -1.010107), (99.98, -50.0), (149.98, 0.0),
        (99.98, 50.0), (49.99, 1.010107), (0.0, 50.0), (-50.0, 0.0),
    ]]);
    // A corner on a side.
    let corner = |x: f64| union(&[a.clone(), polygon(&[(x, 5.0), (15.0, 0.0), (20.0, 5.0), (15.0, 10.0)])]);
    assert_rings(&corner(9.995), &[
        &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        &[(9.995, 5.0), (15.0, 0.0), (20.0, 5.0), (15.0, 10.0)],
    ]);
    let r = corner(9.98);
    assert_eq!(anchor_count(&r), [9]);
    for p in [(10.0, 4.98008), (10.0, 5.01992)] {
        assert!(anchors(&r)[0].iter().any(|q| dist(*q, p) < 1e-5), "{p:?}");
    }
    // A crossing beside an anchor.
    let slant = |x: f64| union(&[a.clone(), polygon(&[(x + 5.0, -5.0), (x - 5.0, 5.0), (20.0, 5.0)])]);
    assert_rings(&slant(9.995), &[&[
        (0.0, 0.0), (10.0, 0.0), (14.995, -5.0), (20.0, 5.0), (10.0, 5.0), (10.0, 10.0), (0.0, 10.0),
    ]]);
    assert_rings(&slant(9.98), &[&[
        (0.0, 0.0), (9.98, 0.0), (14.98, -5.0), (20.0, 5.0), (10.0, 5.0), (10.0, 10.0), (0.0, 10.0),
    ]]);
    // A thin rest.
    let rest = |x: f64| region(&each(&[a.clone(), rect(-5.0, -5.0, x + 5.0, 20.0)]), less, Whose::One(0));
    assert!(rest(9.995).is_empty());
    assert_rings(&rest(9.98), &[&[(9.98, 0.0), (10.0, 0.0), (10.0, 10.0), (9.98, 10.0)]]);
}

#[test]
fn a_quarter_disc_on_a_disc_leaves_its_anchor() {
    let quarter = Outline::non_zero(vec![vec![
        Side::line((0.0, 0.0), (50.0, 0.0)),
        Side::curve((50.0, 0.0), (50.0, 13.807119), (44.403559, 26.307119), (35.355339, 35.355339)),
        Side::curve((35.355339, 35.355339), (26.307119, 44.403559), (13.807119, 50.0), (0.0, 50.0)),
        Side::line((0.0, 50.0), (0.0, 0.0)),
    ]]);
    let r = union(&[disc(0.0, 0.0, 50.0, 50.0), quarter]);
    assert_rings(&r, &[&[(0.0, -50.0), (50.0, 0.0), (35.355339, 35.355339), (0.0, 50.0), (-50.0, 0.0)]]);
}

#[test]
fn a_curve_that_crosses_itself_has_an_anchor_there() {
    let l = |rule| Outline { rings: vec![closed_ring(vec![Side::curve((0.0, 0.0), (30.0, 20.0), (-10.0, 20.0), (20.0, 0.0))])], rule };
    let even = region(&[vec![l(PolyFillRule::EvenOdd)]], any, Whose::All);
    assert_eq!(anchor_count(&even).iter().sum::<usize>(), 4, "{even:?}");
    // A pentagram by the nonzero rule: ten anchors, none inside.
    let star: Vec<Pt> = (0..5).map(|i| (i as f64 * 0.8 * std::f64::consts::PI).sin_cos()).map(|(s, c)| (50.0 * c, 50.0 * s)).collect();
    let star = region(&[vec![polygon(&star)]], any, Whose::All);
    assert_eq!(anchor_count(&star), [10]);
}

#[test]
fn neighbours_of_one_outline_stay_apart() {
    let mut points: Vec<Pt> = (0..5).map(|i| (10.0 + 0.004 * i as f64, 0.0)).collect();
    points.extend([(20.0, 0.0), (20.0, 10.0), (10.0, 10.0)]);
    let r = union(&[polygon(&points), rect(15.0, 5.0, 20.0, 20.0)]);
    assert_eq!(anchor_count(&r), [7 + 3 + 2]);
}

#[test]
fn equal_discs_are_one_of_them() {
    let d = disc(3.0, 4.0, 5.0, 5.0);
    let r = union(&[d.clone(), d.clone()]);
    assert!(r.is_leaf(0, 0, &d) && r.is_leaf(1, 0, &d));
    let r = union(&[disc(3.0, 4.0, 2.0, 2.0), d.clone()]);
    assert!(r.is_leaf(1, 0, &d) && !r.is_leaf(0, 0, &d));
}

#[test]
fn a_thin_corner_between_three_shapes_is_none() {
    // Two sides part from 0,0 by a hair; a third cuts them 0.006 apart.
    let a = polygon(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]);
    let b = polygon(&[(0.0, 0.0), (100.0, 0.1), (100.0, 60.0), (-10.0, 60.0)]);
    let c = polygon(&[(6.0, -10.0), (110.0, -10.0), (110.0, 70.0), (6.0, 70.0)]);
    let r = region(&each(&[a, b, c]), |c| c[0] && !c[1] && !c[2], Whose::One(0));
    assert!(r.is_empty(), "{:?}", anchors(&r));
}

/// The examples of *The arithmetic on polygons*, which shapes of straight
/// sides keep: the first point, the way round and the order of the rings.
#[test]
fn straight_shapes_are_chained_as_before() {
    let square = |x, y, s| rect(x, y, s, s);
    let points = |r: &Region| -> Vec<Vec<Pt>> { anchors(r) };
    let u = union(&[square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0)]);
    assert_eq!(points(&u), [[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0), (5.0, 10.0), (0.0, 10.0)].to_vec()]);
    let u = union(&[square(0.0, 0.0, 10.0), square(10.0, 0.0, 10.0)]);
    assert_eq!(points(&u), [[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (0.0, 10.0)].to_vec()]);
    let u = union(&[square(0.0, 0.0, 10.0), square(10.0, 10.0, 10.0)]);
    assert_eq!(points(&u), [
        vec![(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)],
        vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
    ]);
    let s = region(&each(&[square(0.0, 0.0, 30.0), square(10.0, 10.0, 10.0)]), less, Whose::One(0));
    assert_eq!(points(&s), [
        vec![(0.0, 0.0), (30.0, 0.0), (30.0, 30.0), (0.0, 30.0)],
        vec![(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)],
    ]);
}

#[test]
fn five_hundred_curves_on_each_side() {
    let blob = |cx: f64, phase: f64| {
        let n = 500;
        let at = |i: usize| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            let r = 300.0 + 30.0 * (40.0 * a + phase).sin();
            (cx + r * a.cos(), r * a.sin())
        };
        let ring = (0..n)
            .map(|i| {
                let (p, q, o, u) = (at((i + n - 1) % n), at(i), at((i + 1) % n), at((i + 2) % n));
                Side::curve(q, add(q, ((o.0 - p.0) / 6.0, (o.1 - p.1) / 6.0)), sub(o, ((u.0 - q.0) / 6.0, (u.1 - q.1) / 6.0)), o)
            })
            .collect();
        Outline::non_zero(vec![ring])
    };
    let (a, b) = (blob(0.0, 0.0), blob(35.0, 1.0));
    let t = std::time::Instant::now();
    let r = union(&[a, b]);
    let took = t.elapsed();
    println!("{} rings, {} sides, {took:?}", r.rings.len(), r.rings.iter().map(Vec::len).sum::<usize>());
    assert!(!r.is_empty());
    // Release: well under half a second. A build with checks is given more.
    let limit = if cfg!(debug_assertions) { 10_000 } else { 400 };
    assert!(took.as_millis() < limit, "{took:?}");
}

// ---------------------------------------------------------------------------
// Random shapes, held against P1 to P4 of the page
// ---------------------------------------------------------------------------

/// A plain generator of numbers, so that a seed gives the same shapes always.
pub struct Dice(pub u64);
impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn within(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
}

/// An outline as rows of points, for the checker alone.
struct Rows {
    rows: Vec<Vec<Pt>>,
    rule: PolyFillRule,
}

fn rows(o: &Outline, steps: usize) -> Rows {
    let rows = o.rings.iter().map(|r| {
        let mut p: Vec<Pt> = Vec::new();
        for s in r {
            // Even steps, by the plain formula: not the cutting that the net uses.
            let n = if s.h.is_none() { 1 } else { steps };
            p.extend((0..n).map(|i| {
                let t = i as f64 / n as f64;
                let (h, k) = s.h.unwrap_or((s.a, s.b));
                let f = |a: f64, h: f64, k: f64, b: f64| (1.0 - t).powi(3) * a + 3.0 * (1.0 - t).powi(2) * t * h + 3.0 * (1.0 - t) * t * t * k + t.powi(3) * b;
                (f(s.a.0, h.0, k.0, s.b.0), f(s.a.1, h.1, k.1, s.b.1))
            }));
        }
        p
    }).collect();
    Rows { rows, rule: o.rule }
}

impl Rows {
    fn chords(&self) -> impl Iterator<Item = (Pt, Pt)> + '_ {
        self.rows.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
    }
    fn holds(&self, p: Pt) -> bool {
        let mut n = 0;
        for (a, b) in self.chords() {
            if (a.1 <= p.1) != (b.1 <= p.1) && a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) > p.0 {
                n += if b.1 > a.1 { 1 } else { -1 };
            }
        }
        match self.rule {
            PolyFillRule::EvenOdd => n % 2 != 0,
            PolyFillRule::NonZero => n != 0,
        }
    }
    /// Whether a chord lies nearer than `r` to `p`.
    fn near(&self, p: Pt, r: f64) -> bool {
        self.chords().any(|(a, b)| {
            a.0.min(b.0) - r < p.0 && a.0.max(b.0) + r > p.0 && a.1.min(b.1) - r < p.1 && a.1.max(b.1) + r > p.1
                && away(p, a, b) < r
        })
    }
}

fn away(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = sub(b, a);
    let l = dot(d, d);
    let t = if l == 0.0 { 0.0 } else { (dot(sub(p, a), d) / l).clamp(0.0, 1.0) };
    dist(p, lerp(a, b, t))
}

/// Where chords of two rows cross.
fn meets(a: &Rows, b: &Rows, same: bool) -> Vec<Pt> {
    let x: Vec<(Pt, Pt)> = a.chords().collect();
    let mut y: Vec<(usize, (Pt, Pt))> = b.chords().enumerate().collect();
    y.sort_by(|m, n| m.1.0.0.min(m.1.1.0).total_cmp(&n.1.0.0.min(n.1.1.0)));
    let widest = y.iter().map(|(_, (r, s))| (r.0 - s.0).abs()).fold(0.0, f64::max);
    let mut out = Vec::new();
    for (i, (p, q)) in x.iter().enumerate() {
        let from = y.partition_point(|(_, (r, s))| r.0.min(s.0) < p.0.min(q.0) - widest);
        for (j, (r, s)) in &y[from..] {
            if r.0.min(s.0) > p.0.max(q.0) {
                break;
            }
            if same && *j <= i + 1 {
                continue;
            }
            if r.0.max(s.0) < p.0.min(q.0) || p.1.max(q.1) < r.1.min(s.1) || r.1.max(s.1) < p.1.min(q.1) {
                continue;
            }
            let (d, e) = (sub(*q, *p), sub(*s, *r));
            let den = cross(d, e);
            // In one line: no crossing.
            if den.abs() <= 1e-9 * dot(d, d).sqrt() * dot(e, e).sqrt() {
                continue;
            }
            let (t, u) = (cross(sub(*r, *p), e) / den, cross(sub(*r, *p), d) / den);
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                out.push(lerp(*p, *q, t));
            }
        }
    }
    out
}

/// Whether the outline passes at `p` from one line to another because these two
/// cross: not at `p` itself, but where they are touching all the way from `p`
/// to the crossing. With nearly parallel curves that can be some points off,
/// and the page wants an anchor at the passage.
fn passes_over(ops: &[Vec<Outline>], from: &ResultSide, to: &ResultSide, steps: usize) -> bool {
    let p = to.side.a;
    let part = |s: &Source, whole: bool| {
        let leaf = &ops[s.operand][s.leaf];
        let ring = &leaf.rings[s.ring];
        // One ring that crosses itself: only the two sides.
        if whole { rows(&Outline { rings: vec![ring.clone()], rule: leaf.rule }, steps).rows.remove(0) } else {
            (0..=steps).map(|i| ring[s.index].at(i as f64 / steps as f64)).collect()
        }
    };
    let chords = |r: &[Pt], whole: bool| -> Vec<(Pt, Pt)> {
        let n = r.len();
        (0..if whole { n } else { n - 1 }).map(|i| (r[i], r[(i + 1) % n])).collect()
    };
    from.sources.iter().any(|x| to.sources.iter().any(|y| {
        let whole = (x.operand, x.leaf, x.ring) != (y.operand, y.leaf, y.ring);
        if !whole && x.index == y.index {
            return false;
        }
        let (x, y) = (chords(&part(x, whole), whole), chords(&part(y, whole), whole));
        let off = |p: Pt| y.iter().map(|c| away(p, c.0, c.1)).fold(f64::INFINITY, f64::min);
        let crosses = |&(a, b): &(Pt, Pt)| y.iter().any(|&(c, d)| {
            let side = |a: Pt, b: Pt, p: Pt| cross(sub(b, a), sub(p, a)) > 0.0;
            side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
        });
        let n = x.len();
        let Some(at) = (0..n).min_by(|i, j| away(p, x[*i].0, x[*i].1).total_cmp(&away(p, x[*j].0, x[*j].1))) else { return false };
        if off(p) >= 0.01 || away(p, x[at].0, x[at].1) >= 0.01 {
            return false;
        }
        let ahead = (0..n).map(|k| (at + k) % n).take_while(|&i| i == at || off(x[i].0) < 0.01);
        let back = (0..n).map(|k| (at + n - k) % n).take_while(|&i| i == at || off(x[i].1) < 0.01);
        ahead.chain(back).any(|i| crosses(&x[i]))
    }))
}

/// P1 to P4 for one region, and that no ring crosses itself or another. An Err
/// says which rule and where.
fn check(ops: &[Vec<Outline>], keep: &dyn Fn(&[bool]) -> bool, r: &Region, whose: Whose, dice: &mut Dice) -> Result<(), String> {
    // What fails with few chords is looked at again with many.
    let seed = dice.next();
    check_by(96, ops, keep, r, whose, &mut Dice(seed)).or_else(|_| check_by(600, ops, keep, r, whose, &mut Dice(seed)))
}

fn check_by(steps: usize, ops: &[Vec<Outline>], keep: &dyn Fn(&[bool]) -> bool, r: &Region, whose: Whose, dice: &mut Dice) -> Result<(), String> {
    let leaves: Vec<Vec<Rows>> = ops.iter().map(|o| o.iter().map(|l| rows(l, steps)).collect()).collect();
    let flat: Vec<&Rows> = leaves.iter().flatten().collect();
    let result = rows(&r.outline(), steps);
    let points: Vec<Pt> = flat.iter().flat_map(|f| f.rows.iter().flatten().copied()).collect();
    let b = points.iter().fold(Bx::EMPTY, |b, p| b.with(*p));
    let holds = |p: Pt| -> bool {
        keep(&leaves.iter().map(|o| o.iter().any(|l| l.holds(p))).collect::<Vec<_>>())
    };
    // P1: over the whole box, and close by the outlines.
    for i in 0..300 {
        let p = if i < 120 {
            (dice.within(b.0 - 1.0, b.2 + 1.0), dice.within(b.1 - 1.0, b.3 + 1.0))
        } else {
            let c = points[dice.below(points.len() as u64) as usize];
            (c.0 + dice.within(-0.2, 0.2), c.1 + dice.within(-0.2, 0.2))
        };
        if !flat.iter().any(|f| f.near(p, 0.02)) && holds(p) != result.holds(p) {
            return Err(format!("P1: {p:?} is {} but should not be", if result.holds(p) { "in" } else { "out" }));
        }
    }
    // P2.
    for (p, q) in result.chords().step_by(7) {
        for t in [0.0, 0.5] {
            let p = lerp(p, q, t);
            if !flat.iter().any(|f| f.near(p, 0.02)) {
                return Err(format!("P2: {p:?} lies on no outline"));
            }
        }
    }
    let mut crossed = Vec::new();
    for (i, f) in flat.iter().enumerate() {
        for (j, g) in flat.iter().enumerate().skip(i) {
            crossed.extend(meets(f, g, i == j));
        }
    }
    let of: Vec<((usize, usize), Pt)> = ops
        .iter()
        .enumerate()
        .flat_map(|(o, l)| l.iter().enumerate().flat_map(move |(k, l)| l.sides().map(move |s| ((o, k), s.a))))
        .collect();
    let got: Vec<Pt> = r.rings.iter().flatten().map(|s| s.side.a).collect();
    // P4.
    let on = |p: Pt, r: f64| ops.iter().flatten().flat_map(|l| l.sides()).map(|s| s.nearest(p, r).len()).sum::<usize>();
    let passes: Vec<bool> = r.rings.iter().flat_map(|r| (0..r.len()).map(move |i| (&r[(i + r.len() - 1) % r.len()], &r[i])))
        .map(|(a, b)| !crossed.iter().any(|c| dist(*c, b.side.a) < 0.03) && passes_over(ops, a, b, steps))
        .collect();
    for (p, passes) in got.iter().zip(passes) {
        if passes || of.iter().any(|(_, a)| dist(*a, *p) < 0.02) {
            continue;
        }
        // `crossed` does not know what crosses within a chord of an anchor
        // that the two have in common.
        if !crossed.iter().any(|c| dist(*c, *p) < 0.03) && on(*p, 1e-7) < 2 {
            return Err(format!("P4: a new anchor {p:?} where nothing crosses"));
        }
        // And it is on both of them, to a tenth of a thousandth; where several
        // cross close together it can be that of a neighbour.
        let close = |c: &Pt| (0.0002..0.03).contains(&dist(*c, *p));
        if on(*p, 1e-4) < 2 && !(crossed.iter().any(close) && on(*p, 0.01) >= 2) {
            return Err(format!("P4: the new anchor {p:?} lies beside what crosses"));
        }
    }
    // P3.
    for (o, a) in &of {
        let on = r.rings.iter().flatten().any(|s| {
            s.sources.iter().any(|x| (x.operand, x.leaf) == *o) && s.side.is_near(*a, 1e-4)
                && match whose { Whose::All => true, Whose::One(w) => w == o.0 || !s.sources.iter().any(|x| x.operand == w) }
        });
        // An anchor that touches its own outline somewhere else is none there:
        // the side that it touches stays whole.
        let own: usize = ops[o.0][o.1].sides().map(|s| s.nearest(*a, 1e-4).len()).sum();
        if !on || own > 2 {
            continue;
        }
        let excused = of.iter().any(|(p, b)| p != o && dist(*a, *b) < 0.02) || crossed.iter().any(|c| dist(*c, *a) < 0.02);
        let d = got.iter().map(|g| dist(*g, *a)).fold(f64::INFINITY, f64::min);
        if d > if excused { 0.02 } else { 1e-5 } {
            return Err(format!("P3: the anchor {a:?} of operand {o:?} is lost, the nearest is {d} away"));
        }
    }
    // A ring crosses nothing, but where something was joined.
    let near_place = |p: Pt| got.iter().any(|g| dist(*g, p) < 0.05) || flat.iter().filter(|f| f.near(p, 0.03)).count() > 1;
    // Where sides only touch their chords can cross.
    let in_line = |p: Pt| {
        let ways: Vec<Pt> = ops.iter().flatten().flat_map(|l| l.sides()).flat_map(|s| s.nearest(p, 0.01).into_iter().map(|n| s.speed(n.0))).collect();
        ways.len() > 1 && ways.iter().all(|v| cross(*v, ways[0]).abs() < 0.1 * dist(*v, (0.0, 0.0)) * dist(ways[0], (0.0, 0.0)))
    };
    if let Some(p) = meets(&result, &result, true).into_iter().find(|p| !near_place(*p) && !in_line(*p)) {
        return Err(format!("the result crosses itself at {p:?}"));
    }
    Ok(())
}

/// A shape out of a few kinds. Many numbers are whole or half, so that sides
/// and anchors of different shapes often fall on each other; some are off by
/// a hair.
fn shape(d: &mut Dice) -> Outline {
    let hair = [0.0, 0.0, 0.0, 0.004, -0.005, 0.0201, -0.03][d.below(7) as usize];
    let n = |d: &mut Dice, a: f64, b: f64| if d.below(3) > 0 { d.within(a, b).round() + hair } else { d.within(a, b) };
    let (x, y) = (n(d, 0.0, 40.0), n(d, 0.0, 40.0));
    let (w, h) = (n(d, 3.0, 40.0), n(d, 3.0, 40.0));
    match d.below(6) {
        0 => rect(x, y, w, h),
        1 => disc(x, y, w / 2.0, w / 2.0),
        2 => disc(x, y, w / 2.0, h / 2.0),
        3 => {
            let a = d.unit() * 6.3;
            let t = Transform { a: a.cos(), b: a.sin(), c: -a.sin(), d: a.cos(), e: x, f: y };
            if d.below(2) == 0 { rect(-w / 2.0, -h / 2.0, w, h).mapped(&t) } else { disc(0.0, 0.0, w / 2.0, h / 2.0).mapped(&t) }
        }
        4 => {
            let k = 3 + d.below(4) as usize;
            let p: Vec<Pt> = (0..k).map(|_| (n(d, 0.0, 50.0), n(d, 0.0, 50.0))).collect();
            let mut o = polygon(&p);
            if d.below(2) == 0 { o.rule = PolyFillRule::EvenOdd }
            o
        }
        _ => {
            let k = 2 + d.below(4) as usize;
            let p: Vec<[Pt; 3]> = (0..k).map(|_| [0; 3].map(|_| (n(d, 0.0, 50.0), n(d, 0.0, 50.0)))).collect();
            let ring = (0..k).map(|i| Side::curve(p[i][0], p[i][1], p[i][2], p[(i + 1) % k][0])).collect();
            Outline { rings: vec![ring], rule: if d.below(2) == 0 { PolyFillRule::EvenOdd } else { PolyFillRule::NonZero } }
        }
    }
}

use crate::geometry::element::Transform;

/// From this seed on the shapes are [`tangled`].
const TANGLED: u64 = 1_000_000;

/// Paths of a few pieces that cross themselves, every number a multiple of 10:
/// many anchors, handles and crossings fall on each other, on sides and on the
/// places where a curve turns round.
fn tangled(d: &mut Dice) -> Outline {
    let n = |d: &mut Dice| 10.0 * d.below(13) as f64;
    let p = |d: &mut Dice| (n(d), n(d));
    if d.below(4) == 0 {
        let (x, y) = p(d);
        let (w, h) = (10.0 + n(d) / 2.0, 10.0 + n(d) / 2.0);
        return if d.below(2) == 0 { rect(x, y, w, h) } else { disc(x, y, w, h) };
    }
    let rings = (0..1 + d.below(2)).map(|_| {
        let first = p(d);
        let mut at = first;
        let mut sides = Vec::new();
        for _ in 0..1 + d.below(4) {
            let (h, k, b) = (p(d), p(d), p(d));
            sides.push(if d.below(5) < 2 { Side::line(at, b) } else { Side::curve(at, h, k, b) });
            at = b;
        }
        sides.retain(|s| !s.is_nothing());
        closed_ring(sides)
    });
    let rings = rings.filter(|r| !r.is_empty()).collect();
    Outline { rings, rule: if d.below(2) == 0 { PolyFillRule::EvenOdd } else { PolyFillRule::NonZero } }
}

/// From this seed on they are also as a file gives them back: in px, with four
/// digits, so that what met in one point now lies up to 0.00004 pt apart.
const CUT_DIGITS: u64 = 2_000_000;

fn as_read_back(o: &Outline) -> Outline {
    let n = |x: f64| (x / 0.75 * 1e4).round() / 1e4 * 0.75;
    let p = |p: Pt| (n(p.0), n(p.1));
    let side = |s: &Side| Side { a: p(s.a), h: s.h.map(|(h, k)| (p(h), p(k))), b: p(s.b) };
    Outline { rings: o.rings.iter().map(|r| r.iter().map(side).collect()).collect(), rule: o.rule }
}

fn operands_of(d: &mut Dice) -> Vec<Vec<Outline>> {
    if d.0 >= TANGLED {
        let cut = d.0 >= CUT_DIGITS;
        let k = 2 + d.below(3);
        let one = |d: &mut Dice| if cut { as_read_back(&tangled(d)) } else { tangled(d) };
        return (0..k).map(|_| (0..1 + d.below(5) / 4).map(|_| one(d)).collect()).collect();
    }
    let k = 2 + d.below(3) as usize;
    let mut ops: Vec<Vec<Outline>> = (0..k).map(|_| {
        let leaves = if d.below(5) == 0 { 2 } else { 1 };
        (0..leaves).map(|_| shape(d)).collect()
    }).collect();
    // Now and then the same one twice, or nearly.
    if d.below(6) == 0 {
        let by = [0.0, 0.003, 0.006, 0.015][d.below(4) as usize];
        ops[k - 1] = ops[0].iter().map(|o| o.mapped(&Transform::translate(by, -by))).collect();
    }
    ops
}

fn random_run(seeds: std::ops::Range<u64>) -> (usize, Vec<String>) {
    let mut bad = Vec::new();
    let mut n = 0;
    for seed in seeds {
        let mut d = Dice(seed);
        let ops = operands_of(&mut d);
        let keeps: [(&str, &dyn Fn(&[bool]) -> bool, Whose); 5] = [
            ("union", &any, Whose::All), ("intersection", &all, Whose::All), ("exclude", &odd, Whose::All),
            ("subtract", &less, Whose::One(0)), ("crop", &|c: &[bool]| c[0] && c[c.len() - 1], Whose::One(0)),
        ];
        for (name, keep, whose) in keeps {
            n += 1;
            let before = FAILED_TRIES.with(Cell::get);
            let r = with_net(&ops, |net| net.region(&|c: &[bool]| keep(c), whose));
            let tries = FAILED_TRIES.with(Cell::get) - before;
            if tries > 0 && std::env::var("JAS_SEEDS").is_ok() {
                println!("again {seed} {name} {tries}");
            }
            let said = match &r {
                Some(r) => check(&ops, keep, r, whose, &mut d),
                None => Err("no net held together".into()),
            };
            if let Err(e) = said {
                bad.push(format!("seed {seed} {name}: {e}"));
            }
        }
    }
    (n, bad)
}

#[test]
fn what_must_hold_of_every_result_holds_for_random_shapes() {
    match std::env::var("JAS_SEEDS") {
        // `from:count`, for a longer look by hand.
        Ok(s) => s.split_once(':').map(|(a, b)| hold(a.parse().unwrap(), b.parse().unwrap())).unwrap(),
        Err(_) => {
            hold(1, 320);
            hold(TANGLED, 100);
            hold(CUT_DIGITS, 100);
        }
    }
}

/// Drawings whose net once did not close, so that nothing came out: hairpins as
/// narrow as nothing, and sides of no length between two places in one point.
#[test]
fn a_drawing_never_vanishes_in_its_knots() {
    [2010317, 2010999, 2011991, 2018940, 2022742, 2023709, 2024685].iter().for_each(|seed| hold(*seed, 1));
}

fn hold(from: u64, count: u64) {
    let threads = 12;
    let runs: Vec<(usize, Vec<String>, usize)> = std::thread::scope(|s| {
        let hands: Vec<_> = (0..threads).map(|i| s.spawn(move || {
            let at = |i| from + count * i / threads;
            let (n, bad) = random_run(at(i)..at(i + 1));
            (n, bad, FAILED_TRIES.with(Cell::get))
        })).collect();
        hands.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let n: usize = runs.iter().map(|r| r.0).sum();
    let again: usize = runs.iter().map(|r| r.2).sum();
    let bad: Vec<&String> = runs.iter().flat_map(|r| &r.1).collect();
    println!("{n} results, {} wrong, {again} nets made again", bad.len());
    bad.iter().take(40).for_each(|b| println!("{b}"));
    assert!(bad.is_empty(), "{} of {n} wrong, the first: {}", bad.len(), bad[0]);
}

/// The checker sees what it should: a result with a fault in it does not pass.
#[test]
fn the_checker_finds_each_kind_of_fault() {
    let ops = each(&[disc(0.0, 0.0, 20.0, 20.0), rect(5.0, 5.0, 30.0, 30.0)]);
    let good = region(&ops, any, Whose::All);
    let said = |r: &Region| check(&ops, &any, r, Whose::All, &mut Dice(7));
    assert_eq!(said(&good), Ok(()));
    let mut less_one = good.clone();
    let i = less_one.rings[0].iter().position(|s| s.side.h.is_some()).unwrap();
    less_one.rings[0].remove(i);
    assert!(said(&less_one).is_err());
    let wrong = region(&ops, all, Whose::All);
    assert!(said(&wrong).unwrap_err().starts_with("P1"));
    let mut split = good.clone();
    let i = split.rings[0].iter().position(|s| s.side.h.is_some()).unwrap();
    let s = split.rings[0][i].clone();
    let (a, b) = s.side.split(0.5);
    split.rings[0][i].side = a;
    split.rings[0].insert(i + 1, ResultSide { side: b, ..s });
    assert!(said(&split).unwrap_err().starts_with("P4"));
    // Two long sides touch and never cross: passing from one to the other in
    // their middle is a new anchor for nothing.
    let level = each(&[rect(0.0, 0.0, 30.0, 20.0), rect(5.0, 0.005, 20.0, 10.0)]);
    let mut over = region(&level, any, Whose::All);
    assert_eq!(check(&level, &any, &over, Whose::All, &mut Dice(7)), Ok(()));
    let i = over.rings[0].iter().position(|s| s.side.a.1 < 1.0 && s.side.b.1 < 1.0).unwrap();
    let (a, b) = over.rings[0][i].side.split(0.5);
    let source = |operand| vec![Source { operand, leaf: 0, ring: 0, index: 0, t0: 0.0, t1: 1.0 }];
    over.rings[0][i] = ResultSide { side: a, sources: source(0) };
    over.rings[0].insert(i + 1, ResultSide { side: b, sources: source(1) });
    assert!(check(&level, &any, &over, Whose::All, &mut Dice(7)).unwrap_err().starts_with("P4"));
    let mut joined = good.clone();
    let i = joined.rings[0].iter().position(|s| s.side.b == (35.0, 35.0) || s.side.b == (35.0, 5.0)).unwrap();
    let n = joined.rings[0].len();
    let next = joined.rings[0].remove((i + 1) % n);
    let i = i.min(joined.rings[0].len() - 1);
    joined.rings[0][i].side.b = next.side.b;
    assert!(said(&joined).is_err());
}

#[test]
#[ignore]
fn look_at_one_seed() {
    let seed: u64 = std::env::var("JAS_SEED").unwrap().parse().unwrap();
    let mut d = Dice(seed);
    let ops = operands_of(&mut d);
    for o in &ops { println!("operand"); for l in o { println!("  {:?}", l.rule); l.sides().for_each(|s| println!("    {s:?}")); } }
    if let Some(net) = Net::new(&ops, Look { touch: TOUCH, cut: 0.4871, all: false, mend: false }) {
        let steps = net.steps(&odd);
        let ends: Vec<(usize, usize)> = steps.iter().map(|s| net.ends(*s)).collect();
        for v in 0..net.places.len() {
            let (o, i) = (ends.iter().filter(|e| e.0 == v).count(), ends.iter().filter(|e| e.1 == v).count());
            if o != i {
                println!("BROKEN at {v} {:?}: {o} leave, {i} come", net.places[v]);
                for (i, e) in net.edges.iter().enumerate().filter(|(_, e)| e.v.contains(&v)) {
                    println!("  {i} {:?} {:?} l{:?} r{:?} {:?}", e.v, e.side, e.left, e.right, e.members);
                }
            }
        }
    }
    with_net(&ops, |net| {
        for (i, e) in net.edges.iter().enumerate() {
            println!("edge {i} {:?} {:?} -> {:?} l{:?} r{:?} {:?}", e.v, net.places[e.v[0]], net.places[e.v[1]], e.left, e.right, e.members);
        }
        let r = net.region(&any, Whose::All);
        println!("union {:?}", r.as_ref().map(anchors));
        r.iter().flat_map(|r| &r.rings).for_each(|r| { println!("ring"); r.iter().for_each(|s| println!("   {:?} {:?}", s.side, s.sources)) });
        println!("exclude {:?}", net.region(&odd, Whose::All).as_ref().map(anchors));
        Some(())
    });
}

/// A round rect whose radius is half its width: where two of its anchors should
/// fall on each other, rounding can leave a side of 1e-15 between them.
#[test]
fn a_side_of_almost_no_length_beside_a_curve_does_no_harm() {
    let (x, y, w, h, ry) = (17.141, 37.27, 7.383, 50.415, 5.0);
    let rx = w / 2.0;
    let (kx, ky) = (rx * K, ry * K);
    for gap in [1e-15, 3.6e-15, 1e-13, 1e-11, 1e-9, 1e-7, 1e-5, 1e-3, -3.6e-15, -1e-13, -1e-11, -1e-9, -1e-7, -1e-5, -1e-3] {
        let (l, r) = (x + rx, x + rx + gap);
        let (e, b) = (r + rx, y + h);
        let round = Outline::non_zero(vec![vec![
            Side::line((l, y), (r, y)),
            Side::curve((r, y), (r + kx, y), (e, y + ry - ky), (e, y + ry)),
            Side::line((e, y + ry), (e, b - ry)),
            Side::curve((e, b - ry), (e, b - ry + ky), (r + kx, b), (r, b)),
            Side::line((r, b), (l, b)),
            Side::curve((l, b), (l - kx, b), (x, b - ry + ky), (x, b - ry)),
            Side::line((x, b - ry), (x, y + ry)),
            Side::curve((x, y + ry), (x, y + ry - ky), (l - kx, y), (l, y)),
        ]]);
        assert!(has_area(&[round.clone()]), "gap {gap}");
        for look_at in [rect(500.0, 0.0, 5.0, 5.0), rect(10.0, 40.0, 30.0, 9.0), rect(15.0, 30.0, 30.0, 9.0)] {
            let r = with_net(&each(&[round.clone(), look_at.clone()]), |net| net.region(&any, Whose::All));
            assert!(r.is_some_and(|r| !r.is_empty()), "gap {gap}");
        }
        if gap.abs() < 1e-8 {
            let r = union(&[round.clone(), rect(500.0, 0.0, 5.0, 5.0)]);
            assert_eq!(anchor_count(&r), [4, 6], "two anchors in one place are one");
            let r = union(&[round.clone(), round.clone()]);
            assert!(r.is_leaf(0, 0, &round), "gap {gap}");
        }
    }
}

/// The same shapes with something far away: the outline of one of them alone.
fn beside(o: &Outline) -> Region {
    with_net(&each(&[o.clone(), rect(500.0, 0.0, 5.0, 5.0)]), |net| net.region(&any, Whose::All)).expect("a net")
}

#[test]
fn a_side_that_stands_still_in_its_middle_has_an_inside() {
    // Both derivatives are 0 at the half: a cusp just where the side is asked.
    let tip = Side::curve((90.0, 50.0), (80.0, 70.0), (80.0, 60.0), (90.0, 60.0));
    assert_eq!(tip.speed(0.5), (0.0, 0.0));
    let o = Outline::non_zero(vec![vec![tip, Side::line((90.0, 60.0), (90.0, 50.0))]]);
    assert_eq!(anchor_count(&beside(&o)), [2, 4]);
}

#[test]
fn a_curve_that_runs_back_over_itself_leaves_no_spur() {
    // From 80,80 out to about 101,80 and back to 0,80, all on one line.
    let back = Side::curve((80.0, 80.0), (120.0, 80.0), (120.0, 80.0), (0.0, 80.0));
    assert_eq!(back.folds().len(), 1);
    let o = Outline::non_zero(vec![vec![back, Side::line((0.0, 80.0), (40.0, 10.0)), Side::line((40.0, 10.0), (80.0, 80.0))]]);
    let r = beside(&o);
    assert_eq!(anchor_count(&r), [3, 4]);
    let far = r.rings[0].iter().map(|s| s.side.bounds().2).fold(0.0, f64::max);
    assert!((far - 80.0).abs() < 1e-9, "{far}");
    // The curve that stays knows which part of its side it is.
    let s = r.rings.iter().flatten().find(|s| s.side.h.is_some()).unwrap();
    let (t0, t1) = (s.sources[0].t0, s.sources[0].t1);
    assert!(t0.max(t1) == 1.0 && dist(back.at(t0.min(t1)), (80.0, 80.0)) < 1e-9, "{t0} {t1}");
    // One that only stands still for a moment is whole.
    assert!(Side::curve((0.0, 40.0), (10.0, 0.0), (0.0, 40.0), (10.0, 0.0)).folds().is_empty());
    assert!(Side::curve((0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)).folds().is_empty());
}

#[test]
fn a_sharp_tip_has_no_anchor_beside_it() {
    // Both curves come to 40,90 in one direction, and are nearer to each other
    // than a hundredth of a thousandth at first.
    let ring = vec![
        Side::curve((0.0, 100.0), (100.0, 10.0), (70.0, 60.0), (40.0, 90.0)),
        Side::curve((40.0, 90.0), (80.0, 50.0), (60.0, 20.0), (70.0, 50.0)),
        Side::line((70.0, 50.0), (120.0, 100.0)),
        Side::line((120.0, 100.0), (0.0, 100.0)),
    ];
    let r = beside(&Outline::even_odd(vec![ring]));
    let near: Vec<Pt> = anchors(&r).concat().into_iter().filter(|p| dist(*p, (40.0, 90.0)) < 1.0).collect();
    assert!(near.iter().all(|p| *p == (40.0, 90.0)) && !near.is_empty(), "{near:?}");
}

/// Rings whose sides lie on each other: what goes out comes back the same way,
/// or beside it by less than touching. Such sides cross a thousand times by the
/// rounding of their numbers, and each took jas a search of its own.
#[test]
fn a_side_that_runs_back_on_itself_is_done_at_once() {
    fn pt(d: &mut Dice) -> Pt {
        (d.within(0.0, 300.0).round(), d.within(0.0, 300.0).round())
    }
    fn curve(d: &mut Dice) -> Side {
        Side::curve(pt(d), pt(d), pt(d), pt(d))
    }
    /// A side as a click of the Pen makes it.
    fn pen(a: Pt, b: Pt) -> Side {
        Side::curve(a, a, b, b)
    }
    /// A side and its way back from a point up to `r` beside its end.
    fn beside(d: &mut Dice, c: Side, r: f64) -> Vec<Side> {
        let b = (c.b.0 + d.within(-r, r), c.b.1 + d.within(-r, r));
        vec![c, Side::line(c.b, b), Side { a: b, ..c.reversed() }]
    }
    /// Out past the end by `r`, and back.
    fn past(d: &mut Dice, r: f64) -> Vec<Side> {
        let (a, b) = (pt(d), pt(d));
        vec![Side::curve(a, a, lerp(a, b, 1.0 + r / dist(a, b)), b), pen(b, a)]
    }
    /// A curve, and back with its handles up to `r` elsewhere.
    fn moved(d: &mut Dice, r: f64) -> Vec<Side> {
        let c = curve(d);
        let mut near = |p: Pt| (p.0 + d.within(-r, r), p.1 + d.within(-r, r));
        let back = c.reversed().h.map(|(h, k)| (near(h), near(k)));
        vec![c, Side { h: back, ..c.reversed() }]
    }
    type Make = fn(&mut Dice) -> Vec<Side>;
    let kinds: [(&str, Make); 20] = [
        ("the Pen there and back", |d| { let (a, b) = (pt(d), pt(d)); vec![pen(a, b), pen(b, a)] }),
        ("over three points", |d| { let (a, b, c) = (pt(d), pt(d), pt(d)); vec![pen(a, b), pen(b, c), pen(c, b), pen(b, a)] }),
        ("back over a point between", |d| { let (a, b) = (pt(d), pt(d)); let m = lerp(a, b, 0.4); vec![pen(a, b), pen(b, m), pen(m, a)] }),
        ("handles on the line", |d| { let (a, b) = (pt(d), pt(d)); let (t, u) = (d.within(-1.0, 2.0), d.within(-1.0, 2.0)); vec![Side::curve(a, lerp(a, b, t), lerp(a, b, u), b), Side::line(b, a)] }),
        ("out and back in one", |d| { let (a, b) = (pt(d), pt(d)); vec![Side::curve(a, b, lerp(a, b, d.within(0.0, 1.5)), a)] }),
        ("the Pencil", |d| { let (a, b) = (pt(d), pt(d)); let m = lerp(a, b, d.unit()); vec![Side::curve(a, m, m, b), Side::curve(b, m, m, a)] }),
        ("a curve", |d| { let c = curve(d); vec![c, c.reversed()] }),
        ("a curve, back in two", |d| { let c = curve(d); let (u, v) = c.reversed().split(d.unit()); vec![c, u, v] }),
        ("a curve, a part back", |d| { let c = curve(d); let t = d.unit(); vec![c, c.part(1.0, t), Side::line(c.at(t), c.a)] }),
        ("a curve beside 1e-12", |d| { let c = curve(d); beside(d, c, 1e-12) }),
        ("a curve beside 1e-6", |d| { let c = curve(d); beside(d, c, 1e-6) }),
        ("a curve beside 1e-3", |d| { let c = curve(d); beside(d, c, 1e-3) }),
        ("the Pen beside 1e-12", |d| { let c = pen(pt(d), pt(d)); beside(d, c, 1e-12) }),
        ("the Pen beside 1e-3", |d| { let c = pen(pt(d), pt(d)); beside(d, c, 1e-3) }),
        ("handles moved 1e-4", |d| moved(d, 1e-4)),
        ("handles moved 0.02", |d| moved(d, 0.02)),
        ("past the end 1e-9", |d| past(d, 1e-9)),
        ("past the end 1e-6", |d| past(d, 1e-6)),
        ("past the end 1e-3", |d| past(d, 1e-3)),
        ("past the end 0.1", |d| past(d, 0.1)),
    ];
    let one = |k: usize, seed: u64| -> Option<String> {
        let (name, make) = kinds[k];
        let mut dice = Dice(seed);
        // Every fourth is large, and every eighth also sheared so far that it
        // is as good as flat.
        let (far, flat) = (seed % 4 == 3, seed % 8 == 7);
        let k = if far { 100.0 } else { 1.0 };
        let t = Transform { a: k, b: 0.0, c: if flat { 1.2 * k } else { 0.0 }, d: if flat { 0.01 } else { k }, e: 0.0, f: 0.0 };
        let ops = each(&[rect(50.0, 50.0, 100.0, 100.0), Outline::non_zero(vec![make(&mut dice)]).mapped(&t)]);
        assert!(ops[1][0].is_in_reach());
        let t = std::time::Instant::now();
        has_area(&ops[1]);
        let mut said = Ok(());
        let keeps: [(&dyn Fn(&[bool]) -> bool, Whose); 3] = [(&any, Whose::All), (&less, Whose::One(0)), (&odd, Whose::All)];
        let got = keeps.map(|(keep, whose)| with_net(&ops, |net| net.region(&|c: &[bool]| keep(c), whose)));
        let took = t.elapsed();
        for ((keep, whose), r) in keeps.iter().zip(&got) {
            said = said.and(match r {
                // The checker's own chords are too coarse for the large ones.
                Some(_) if far => Ok(()),
                Some(r) => check(&ops, keep, r, *whose, &mut dice),
                None => Err("no net held together".into()),
            });
        }
        // A build with checks is more than ten times as slow as a release, and
        // the machines that run this for every change are slow and busy: one
        // shape took 17 seconds there, and less than one in a release.
        if took.as_secs() >= if cfg!(debug_assertions) { 60 } else { 1 } {
            said = Err(format!("it took {took:?}"));
        }
        said.err().map(|e| format!("{name}, seed {seed}: {e}"))
    };
    let seeds: u64 = std::env::var("JAS_BACK").ok().and_then(|n| n.parse().ok()).unwrap_or(16);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(10));
    let bad: Vec<String> = std::thread::scope(|s| {
        let one = &one;
        let hands: Vec<_> = (0..threads)
            .map(|i| s.spawn(move || (0..kinds.len() * seeds as usize).skip(i).step_by(threads).filter_map(|n| one(n % kinds.len(), (n / kinds.len()) as u64)).collect::<Vec<_>>()))
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{} wrong: {bad:#?}", bad.len());
}

/// Of several outlines only the one that reaches too far counts as empty.
#[test]
fn an_outline_out_of_reach_takes_no_area_from_the_others() {
    let (near, far) = (rect(0.0, 0.0, 10.0, 10.0), rect(0.0, 0.0, 2e6, 10.0));
    assert!(has_area(&[far.clone(), near.clone()]) && !has_area(&[far.clone()]));
    let r = with_net(&[vec![far, near]], |net| net.region(&any, Whose::All)).expect("a net");
    assert_eq!(anchors(&r).concat().len(), 4);
}
