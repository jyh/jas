//! Cutting a line where it crosses the outlines of shapes
//! (specification/BOOLEAN.md, *What each operation makes of a line*). The line
//! itself never moves: what is left are parts of its own sides.
//!
//! A place on a piece of a line is a number: 2.25 is a quarter of the way along
//! the side with the index 2. On a closed piece a stretch may go on over the
//! beginning; then its end is greater than the number of the sides.

use super::boolean::PolyFillRule;
use super::outline::*;
use super::outline_boolean::{region, Whose, TOUCH};

/// One piece of a line. A closed one has its closing side among its sides.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub sides: Vec<Side>,
    pub closed: bool,
}

/// How a stretch of the line lies to one shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    In,
    Out,
    /// It runs along the outline.
    On,
}

/// A stretch that lies in one way to every shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub piece: usize,
    pub from: f64,
    pub to: f64,
    pub covers: Vec<Cover>,
}

/// What is left of a line, or one entry of Divide.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Left {
    /// (piece, from, to), in the order along the line.
    pub stretches: Vec<(usize, f64, f64)>,
}

impl Left {
    /// Whether this is the whole line.
    pub fn is_whole(&self, line: &[Piece]) -> bool {
        let pieces: Vec<usize> = (0..line.len()).filter(|i| !line[*i].sides.is_empty()).collect();
        self.stretches.len() == pieces.len()
            && self.stretches.iter().zip(&pieces).all(|(s, i)| s.0 == *i && whole(&line[*i], s))
    }
}

/// Whether a stretch is all of its piece.
pub fn whole(piece: &Piece, s: &(usize, f64, f64)) -> bool {
    s.1 == 0.0 && s.2 == piece.sides.len() as f64
}

/// The parts of sides between two places of a piece.
pub fn sides_between(piece: &Piece, from: f64, to: f64) -> Vec<Side> {
    let n = piece.sides.len();
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let i = at.floor();
        let end = to.min(i + 1.0);
        out.push(piece.sides[i as usize % n].part(at - i, end - i));
        at = end;
    }
    out
}

/// The length of a side between two places on it.
pub fn length(s: &Side, t0: f64, t1: f64) -> f64 {
    if s.is_straight() {
        return dist(s.a, s.b) * (t1 - t0).abs();
    }
    // Five places of Gauss in each of sixteen parts.
    const G: [(f64, f64); 5] = [
        (0.0, 0.568_888_888_888_888_9),
        (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (0.906_179_845_938_664, 0.236_926_885_056_189_1),
        (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    ];
    const N: usize = 16;
    let h = (t1 - t0) / N as f64;
    let part = |k: usize| {
        let mid = t0 + (k as f64 + 0.5) * h;
        G.iter().map(|(x, w)| w * { let v = s.speed(mid + 0.5 * h * x); dot(v, v).sqrt() }).sum::<f64>()
    };
    ((0..N).map(part).sum::<f64>() * 0.5 * h).abs()
}

fn at(piece: &Piece, u: f64) -> Pt {
    let n = piece.sides.len();
    let i = (u.floor() as usize).min(if piece.closed { usize::MAX } else { n - 1 });
    piece.sides[i % n].at(u - i as f64)
}

fn stretch_length(piece: &Piece, from: f64, to: f64) -> f64 {
    sides_between(piece, from, to).iter().map(|s| length(s, 0.0, 1.0)).sum()
}

/// The outline of one shape, of one or more leaves: only what lies between its
/// area and the rest.
fn plain_outline(leaves: &[Outline]) -> Outline {
    region(&[leaves.to_vec()], |c| c[0], Whose::All).outline()
}

/// The line cut into stretches that lie in one way to each of the shapes.
pub fn stretches(line: &[Piece], shapes: &[Vec<Outline>]) -> Vec<Stretch> {
    let outlines: Vec<Outline> = shapes.iter().map(|s| plain_outline(s)).collect();
    let mut out = Vec::new();
    for (i, piece) in line.iter().enumerate() {
        if piece.sides.is_empty() {
            continue;
        }
        let n = piece.sides.len() as f64;
        let each: Vec<Vec<(f64, Cover)>> = outlines.iter().map(|o| along(piece, o)).collect();
        let mut cuts: Vec<f64> = each.iter().flatten().map(|c| c.0).chain([0.0]).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        for (k, from) in cuts.iter().enumerate() {
            let to = cuts.get(k + 1).copied().unwrap_or(n);
            let covers = each.iter().map(|e| e.iter().rev().find(|c| c.0 <= *from).map_or(Cover::Out, |c| c.1)).collect();
            out.push(Stretch { piece: i, from: *from, to, covers });
        }
    }
    out
}

/// How a piece lies to one outline: from each of these places on, in this way.
/// The first place is 0.
fn along(piece: &Piece, outline: &Outline) -> Vec<(f64, Cover)> {
    let n = piece.sides.len();
    let end = n as f64;
    let raw = |p: Pt| inside(PolyFillRule::EvenOdd, winding(&outline.rings, p, false));
    if outline.is_empty() {
        return vec![(0.0, Cover::Out)];
    }
    let near = |p: Pt| outline.sides().any(|s| s.is_near(p, TOUCH));
    // The places where something can happen, and whether it is an anchor that
    // touches there or a crossing.
    let mut marks: Vec<(f64, bool)> = Vec::new();
    let anchors = if piece.closed { n } else { n + 1 };
    for k in 0..anchors {
        if near(at(piece, k as f64)) {
            marks.push((k as f64, true));
        }
    }
    for (i, s) in piece.sides.iter().enumerate() {
        let i = i as f64;
        let hull = s.hull().grown(TOUCH);
        for o in outline.sides().filter(|o| o.hull().meets(&hull)) {
            marks.extend(crossings(s, o, 0.4871).into_iter().map(|(t, _)| (i + t, false)));
            marks.extend(s.nearest(o.a, TOUCH).into_iter().map(|(t, _)| (i + t, true)));
        }
    }
    // A crossing or a place beside an anchor of the line is at that anchor.
    for m in &mut marks {
        let k = m.0.round();
        if m.0 != k && dist(at(piece, m.0), at(piece, k)) < TOUCH && stretch_length(piece, m.0.min(k), m.0.max(k)) < 2.0 * TOUCH {
            m.0 = k;
        }
        if piece.closed && m.0 == end {
            m.0 = 0.0;
        }
    }
    marks.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    marks.dedup_by(|b, a| b.0 == a.0);

    // The intervals between them. On a closed piece the last one goes on to
    // the first place.
    let mut cuts: Vec<(f64, bool)> = marks;
    if !piece.closed {
        if cuts.first().is_none_or(|c| c.0 > 0.0) {
            cuts.insert(0, (0.0, false));
        }
        if cuts.last().is_none_or(|c| c.0 < end) {
            cuts.push((end, false));
        }
    } else if cuts.is_empty() {
        cuts.push((0.0, false));
    }
    let count = if piece.closed { cuts.len() } else { cuts.len() - 1 };
    let interval = |i: usize| (cuts[i].0, if i + 1 < cuts.len() { cuts[i + 1].0 } else { cuts[0].0 + end });
    // The way each lies, and None where it is nowhere further off than TOUCH.
    const LOOKS: usize = 32;
    let ways: Vec<Option<Cover>> = (0..count)
        .map(|i| {
            let (from, to) = interval(i);
            let looks = (0..LOOKS).map(|k| at(piece, from + (to - from) * ((k as f64 + 0.5) / LOOKS as f64)));
            let far = looks.into_iter().find(|p| !near(*p));
            far.map(|p| if raw(p) { Cover::In } else { Cover::Out })
        })
        .collect();
    let middle = |i: usize| {
        let (from, to) = interval(i);
        if raw(at(piece, from + (to - from) * 0.493)) { Cover::In } else { Cover::Out }
    };
    let mut said: Vec<Option<Cover>> = ways.clone();
    // Rows of such near ones.
    let begin = if piece.closed { ways.iter().position(|w| w.is_some()).unwrap_or(0) } else { 0 };
    let mut k = 0;
    while k < count {
        let i = (begin + k) % count;
        if ways[i].is_some() {
            k += 1;
            continue;
        }
        let mut m = 1;
        while k + m < count && ways[(begin + k + m) % count].is_none() {
            m += 1;
        }
        let row: Vec<usize> = (k..k + m).map(|j| (begin + j) % count).collect();
        let around = m == count;
        // Between the first and the last anchor in it the line runs along.
        let place = |j: usize| if j < m { cuts[row[j]].1 } else { cuts[(row[m - 1] + 1) % cuts.len()].1 };
        let (first, last) = ((0..=m).find(|j| place(*j)), (0..=m).rev().find(|j| place(*j)));
        let on = match (first, last) {
            (Some(f), Some(l)) if around && piece.closed => 0..if f < l { m } else { 0 },
            (Some(f), Some(l)) => {
                let long: f64 = (f..l).map(|j| { let (a, b) = interval(row[j]); stretch_length(piece, a, b) }).sum();
                if long < TOUCH { 0..0 } else { f..l }
            }
            _ => 0..0,
        };
        let before = (piece.closed && !around || k > 0).then(|| ways[(row[0] + count - 1) % count]).flatten();
        let after = (piece.closed && !around || k + m < count).then(|| ways[(row[m - 1] + 1) % count]).flatten();
        for (j, i) in row.iter().enumerate() {
            said[*i] = Some(if on.contains(&j) {
                Cover::On
            } else {
                // It only touches: it goes with what is beside it.
                let touching = on.is_empty();
                match (before, after) {
                    (Some(b), Some(a)) if touching && a == b => a,
                    (Some(w), None) | (None, Some(w)) if touching => w,
                    (Some(w), _) if !touching && j < on.start => w,
                    (_, Some(w)) if !touching && j >= on.end => w,
                    // The two sides differ: the crossing is where it is.
                    _ => middle(*i),
                }
            });
        }
        k += m;
    }
    let mut out: Vec<(f64, Cover)> = (0..count).map(|i| (cuts[i].0, said[i].unwrap_or(Cover::Out))).collect();
    if out[0].0 > 0.0 {
        let last = out[out.len() - 1].1;
        out.insert(0, (0.0, last));
    }
    out.dedup_by(|b, a| a.1 == b.1);
    out
}

/// Stretches of one label put together. `label` tells to which entry a stretch
/// belongs, None for what goes. The entries stand in the order in which the
/// line first meets them.
pub fn joined(line: &[Piece], stretches: &[Stretch], label: impl Fn(&Stretch) -> Option<usize>) -> Vec<(usize, Left)> {
    // (label, from, to) of the runs of each piece.
    let mut out: Vec<(usize, Left)> = Vec::new();
    for (i, piece) in line.iter().enumerate() {
        let mut runs: Vec<(Option<usize>, f64, f64)> = Vec::new();
        for s in stretches.iter().filter(|s| s.piece == i) {
            runs.push((label(s), s.from, s.to));
        }
        if runs.is_empty() {
            continue;
        }
        let n = piece.sides.len() as f64;
        let join = |runs: &mut Vec<(Option<usize>, f64, f64)>| {
            runs.dedup_by(|b, a| a.0 == b.0 && { a.2 = b.2; true });
            // Over the beginning of a closed piece.
            if piece.closed && runs.len() > 1 && runs[0].0 == runs[runs.len() - 1].0 {
                let first = runs.remove(0);
                if let Some(last) = runs.last_mut() {
                    last.2 = first.2 + n;
                }
            }
        };
        join(&mut runs);
        // A gap that is no gap, then what is too short.
        let count = runs.len();
        let short = |r: &(Option<usize>, f64, f64)| stretch_length(piece, r.1, r.2) < TOUCH;
        if count > 1 {
            let was = runs.clone();
            let mut k = 0;
            while k < count {
                let mut m = 0;
                while k + m < count && short(&was[k + m]) {
                    m += 1;
                }
                if m == 0 {
                    k += 1;
                    continue;
                }
                let beside = |j: usize| (piece.closed || j < count).then(|| was[j % count].0);
                let before = if k > 0 { beside(k - 1) } else if piece.closed { beside(count - 1) } else { None };
                let after = beside(k + m);
                let total: f64 = was[k..k + m].iter().map(|r| stretch_length(piece, r.1, r.2)).sum();
                if total < TOUCH && before.is_some() && before == after {
                    runs[k..k + m].iter_mut().for_each(|r| r.0 = before.flatten());
                }
                k += m;
            }
            join(&mut runs);
            if runs.len() > 1 {
                runs.iter_mut().filter(|r| short(r)).for_each(|r| r.0 = None);
            }
        }
        let is_all = runs.len() == 1;
        for (l, from, to) in runs {
            let Some(l) = l else { continue };
            let one = if is_all { (i, 0.0, n) } else { (i, from, to) };
            match out.iter_mut().find(|e| e.0 == l) {
                Some(e) => e.1.stretches.push(one),
                None => out.push((l, Left { stretches: vec![one] })),
            }
        }
    }
    out
}

/// What is left of a line when only the stretches stay of which `keep` says so.
pub fn kept(line: &[Piece], stretches: &[Stretch], keep: impl Fn(&[Cover]) -> bool) -> Left {
    joined(line, stretches, |s| keep(&s.covers).then_some(0)).pop().map_or_else(Left::default, |e| e.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: f64 = 0.5522847498307933;

    fn disc(cx: f64, cy: f64, r: f64) -> Vec<Outline> {
        let k = K * r;
        let p = |x: f64, y: f64| (cx + x, cy + y);
        vec![Outline::non_zero(vec![vec![
            Side::curve(p(0.0, -r), p(k, -r), p(r, -k), p(r, 0.0)),
            Side::curve(p(r, 0.0), p(r, k), p(k, r), p(0.0, r)),
            Side::curve(p(0.0, r), p(-k, r), p(-r, k), p(-r, 0.0)),
            Side::curve(p(-r, 0.0), p(-r, -k), p(-k, -r), p(0.0, -r)),
        ]])]
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Outline> {
        vec![Outline::non_zero(vec![ring_of_points(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])])]
    }

    fn open(points: &[Pt]) -> Vec<Piece> {
        vec![Piece { sides: points.windows(2).map(|w| Side::line(w[0], w[1])).collect(), closed: false }]
    }

    fn closed(points: &[Pt]) -> Vec<Piece> {
        vec![Piece { sides: ring_of_points(points), closed: true }]
    }

    /// The two ends of each stretch that is left.
    fn ends(line: &[Piece], shapes: &[Vec<Outline>], keep: impl Fn(&[Cover]) -> bool) -> Vec<(Pt, Pt)> {
        let left = kept(line, &stretches(line, shapes), keep);
        left.stretches
            .iter()
            .map(|(i, a, b)| {
                let s = sides_between(&line[*i], *a, *b);
                (s[0].a, s[s.len() - 1].b)
            })
            .collect()
    }

    fn less(c: &[Cover]) -> bool {
        c[0] != Cover::In
    }
    fn within(c: &[Cover]) -> bool {
        c[0] != Cover::Out
    }

    fn same(got: &[(Pt, Pt)], want: &[(Pt, Pt)]) {
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!(dist(g.0, w.0) < 1e-6 && dist(g.1, w.1) < 1e-6, "{got:?} is not {want:?}");
        }
    }

    #[test]
    fn a_line_less_a_disc_and_within_it() {
        let l = open(&[(0.0, 50.0), (100.0, 50.0)]);
        let d = [disc(50.0, 50.0, 20.0)];
        same(&ends(&l, &d, less), &[((0.0, 50.0), (30.0, 50.0)), ((70.0, 50.0), (100.0, 50.0))]);
        same(&ends(&l, &d, within), &[((30.0, 50.0), (70.0, 50.0))]);
    }

    #[test]
    fn a_curve_less_a_disc_is_two_parts_of_it() {
        let c = Side::curve((0.0, 60.0), (30.0, 0.0), (70.0, 120.0), (100.0, 60.0));
        let line = [Piece { sides: vec![c], closed: false }];
        let left = kept(&line, &stretches(&line, &[disc(50.0, 50.0, 20.0)]), less);
        let parts: Vec<Side> = left.stretches.iter().flat_map(|(i, a, b)| sides_between(&line[*i], *a, *b)).collect();
        let want = [
            Side::curve((0.0, 60.0), (9.391821, 41.216359), (19.763711, 40.073976), (30.502029, 45.527284)),
            Side::curve((59.283656, 67.719379), (73.619953, 78.901546), (87.656440, 84.687119), (100.0, 60.0)),
        ];
        assert_eq!(parts.len(), 2);
        for (p, w) in parts.iter().zip(&want) {
            let (p, w) = ((p.a, p.h.unwrap(), p.b), (w.a, w.h.unwrap(), w.b));
            for (p, w) in [(p.0, w.0), (p.1 .0, w.1 .0), (p.1 .1, w.1 .1), (p.2, w.2)] {
                assert!(dist(p, w) < 2e-6, "{p:?} is not {w:?}");
            }
        }
    }

    #[test]
    fn a_stretch_along_an_outline_stays() {
        let l = open(&[(-5.0, 0.0), (15.0, 0.0)]);
        let r = [rect(0.0, 0.0, 10.0, 10.0)];
        same(&ends(&l, &r, less), &[((-5.0, 0.0), (15.0, 0.0))]);
        same(&ends(&l, &r, within), &[((0.0, 0.0), (10.0, 0.0))]);
        // A little beside it is the same, further off it is not.
        let l = open(&[(-5.0, 0.005), (15.0, 0.005)]);
        same(&ends(&l, &r, less), &[((-5.0, 0.005), (15.0, 0.005))]);
        let l = open(&[(-5.0, 0.02), (15.0, 0.02)]);
        same(&ends(&l, &r, less), &[((-5.0, 0.02), (0.0, 0.02)), ((10.0, 0.02), (15.0, 0.02))]);
    }

    #[test]
    fn a_line_that_touches_is_not_cut() {
        let r = [rect(0.0, 0.0, 10.0, 10.0)];
        // Through a corner, along a disc's top, and just into it.
        let whole = |l: &[Piece], s: &[Vec<Outline>]| kept(l, &stretches(l, s), less).is_whole(l);
        assert!(whole(&open(&[(-5.0, 5.0), (5.0, -5.0)]), &r));
        assert!(whole(&open(&[(0.0, 30.0), (100.0, 30.0)]), &[disc(50.0, 50.0, 20.0)]));
        assert!(whole(&open(&[(0.0, 30.005), (100.0, 30.005)]), &[disc(50.0, 50.0, 20.0)]));
        assert!(!whole(&open(&[(0.0, 30.02), (100.0, 30.02)]), &[disc(50.0, 50.0, 20.0)]));
        // The table's line whose end lies just inside.
        assert!(whole(&open(&[(-5.0, 5.0), (0.005, 5.0)]), &r));
        same(&ends(&open(&[(-5.0, 5.0), (0.02, 5.0)]), &r, less), &[((-5.0, 5.0), (0.0, 5.0))]);
        // One that only reaches the side from within is cropped to all of it.
        let l = open(&[(0.0, 5.0), (7.0, 5.0)]);
        assert!(kept(&l, &stretches(&l, &r), within).is_whole(&l));
        assert!(kept(&l, &stretches(&l, &r), less).stretches.is_empty());
    }

    #[test]
    fn a_closed_piece_goes_on_over_its_beginning() {
        // A square whose right side is bitten.
        let l = closed(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]);
        let left = kept(&l, &stretches(&l, &[disc(20.0, 10.0, 5.0)]), less);
        assert_eq!(left.stretches.len(), 1);
        let (i, a, b) = left.stretches[0];
        let s = sides_between(&l[i], a, b);
        let corners: Vec<Pt> = s.iter().map(|s| s.a).collect();
        assert_eq!(corners.len(), 5, "{corners:?}");
        assert!(corners.contains(&(0.0, 0.0)));
        // Bitten at its beginning it does not.
        let left = kept(&l, &stretches(&l, &[disc(0.0, 0.0, 5.0)]), less);
        assert_eq!(left.stretches.len(), 1);
        // Beside it the piece is whole and closed.
        assert!(kept(&l, &stretches(&l, &[disc(50.0, 10.0, 5.0)]), less).is_whole(&l));
        // Closed all in one: a disc as a line in a larger one, and beside it.
        let d = [Piece { sides: disc(0.0, 0.0, 5.0)[0].rings[0].clone(), closed: true }];
        assert!(kept(&d, &stretches(&d, &[disc(0.0, 0.0, 9.0)]), within).is_whole(&d));
        assert!(kept(&d, &stretches(&d, &[disc(0.0, 0.0, 9.0)]), less).stretches.is_empty());
        assert!(kept(&d, &stretches(&d, &[disc(0.0, 0.0, 5.0)]), less).is_whole(&d));
    }

    #[test]
    fn two_shapes_side_by_side_cover_a_line_without_a_gap() {
        let l = open(&[(-5.0, 5.0), (25.0, 5.0)]);
        let two = [rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 0.0, 10.0, 10.0)];
        let none = |c: &[Cover]| !c.contains(&Cover::In);
        same(&ends(&l, &two, none), &[((-5.0, 5.0), (0.0, 5.0)), ((20.0, 5.0), (25.0, 5.0))]);
        // A gap of 0.005 between them is none either.
        let two = [rect(0.0, 0.0, 10.0, 10.0), rect(10.005, 0.0, 10.0, 10.0)];
        assert_eq!(ends(&l, &two, none).len(), 2);
        let two = [rect(0.0, 0.0, 10.0, 10.0), rect(10.02, 0.0, 10.0, 10.0)];
        assert_eq!(ends(&l, &two, none).len(), 3);
    }

    #[test]
    fn a_length_along_a_curve() {
        let q = disc(0.0, 0.0, 10.0)[0].rings[0][0];
        assert!((length(&q, 0.0, 1.0) - 15.7).abs() < 0.02);
        assert!((length(&q, 0.0, 0.3) + length(&q, 0.3, 1.0) - length(&q, 0.0, 1.0)).abs() < 1e-9);
    }
}
