//! Idle anchors (specification/BOOLEAN.md, *The options*): those without
//! which an outline would be the same. The option *Remove Redundant Points*
//! takes them out.

use super::outline::*;

/// Nearer than this is the same.
const SAME: f64 = 1e-3;

/// `ring` without its idle anchors.
pub fn without_idle(ring: &[Side]) -> Ring {
    let n = ring.len();
    let idle: Vec<bool> = (0..n).map(|i| n > 1 && joined(&[ring[(i + n - 1) % n], ring[i]]).is_some()).collect();
    // Begin with an anchor that stays. A ring all of idle ones stays as it is.
    let Some(first) = idle.iter().position(|i| !i) else { return ring.to_vec() };
    let turned: Vec<Side> = (0..n).map(|k| ring[(first + k) % n]).collect();
    let marks: Vec<bool> = (1..n).map(|k| idle[(first + k) % n]).collect();
    let mut out = runs_joined(&turned, &marks);
    if out.len() < 3 && ring.iter().all(Side::is_straight) {
        return ring.to_vec();
    }
    // The first anchor stays the first one, if it is there still.
    if let Some(k) = out.iter().position(|s| s.a == ring[0].a) {
        out.rotate_left(k);
    }
    out
}

/// An open piece without its idle anchors; its two ends are none.
pub fn open_without_idle(sides: &[Side]) -> Vec<Side> {
    let marks: Vec<bool> = sides.windows(2).map(|w| joined(w).is_some()).collect();
    runs_joined(sides, &marks)
}

/// `idle[i]`: the anchor between side i and side i + 1 is idle. Idle ones that
/// follow one another go together or stay together.
fn runs_joined(sides: &[Side], idle: &[bool]) -> Vec<Side> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < sides.len() {
        let mut j = i;
        while j < idle.len() && idle[j] {
            j += 1;
        }
        match joined(&sides[i..=j]) {
            Some(one) => out.push(one),
            None => out.extend_from_slice(&sides[i..=j]),
        }
        i = j + 1;
    }
    out
}

/// The one side that all these are parts of, if there is one.
fn joined(sides: &[Side]) -> Option<Side> {
    match sides {
        [] => None,
        [one] => Some(*one),
        _ if sides.iter().all(Side::is_straight) => {
            let line = Side::line(sides[0].a, sides[sides.len() - 1].b);
            let way = sub(line.b, line.a);
            let length = dot(way, way);
            let mut last = 0.0;
            let on = |s: &Side| {
                let d = sub(s.b, line.a);
                let t = dot(d, way) / length;
                let beside = cross(way, d).abs() / length.sqrt();
                let ok = beside < SAME && t > last && t < 1.0;
                last = t;
                ok
            };
            (length > 0.0 && sides[..sides.len() - 1].iter().all(on)).then_some(line)
        }
        _ if sides.iter().all(|s| s.h.is_some()) => {
            // The first with the second, that with the third, and so on.
            let mut one = sides[0];
            let mut cuts: Vec<f64> = Vec::new();
            for next in &sides[1..] {
                let ((h, before), (after, k)) = (one.h?, next.h?);
                let (a, b) = (dist(before, one.b), dist(next.a, after));
                if !(a > 0.0 && b > 0.0) {
                    return None;
                }
                let s = a / (a + b);
                cuts.iter_mut().for_each(|c| *c *= s);
                cuts.push(s);
                let longer = |end: Pt, handle: Pt, by: f64| add(end, { let d = sub(handle, end); (d.0 / by, d.1 / by) });
                one = Side::curve(one.a, longer(one.a, h, s), longer(next.b, k, 1.0 - s), next.b);
            }
            let ends = |i: usize| (if i == 0 { 0.0 } else { cuts[i - 1] }, if i == cuts.len() { 1.0 } else { cuts[i] });
            let same = |s: &Side, u: &Side| {
                let points = |s: &Side| s.h.map(|h| [s.a, h.0, h.1, s.b]);
                points(s).zip(points(u)).is_some_and(|(p, q)| p.iter().zip(&q).all(|(p, q)| dist(*p, *q) < SAME))
            };
            sides.iter().enumerate().all(|(i, s)| { let (t0, t1) = ends(i); same(&one.part(t0, t1), s) }).then_some(one)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(points: &[Pt]) -> usize {
        without_idle(&ring_of_points(points)).len()
    }

    #[test]
    fn an_anchor_on_a_straight_line_is_idle() {
        let l = [(0.0, 0.0), (30.0, 0.0), (30.0, 5.0), (30.0, 20.0), (10.0, 20.0), (0.0, 20.0)];
        let out: Vec<Pt> = without_idle(&ring_of_points(&l)).iter().map(|s| s.a).collect();
        assert_eq!(out, [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)]);
        assert_eq!(count(&[(0.0, 0.0), (5.0, 0.0005), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), 4);
        assert_eq!(count(&[(0.0, 0.0), (5.0, 0.002), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), 5);
        // Back over the line is no point between its neighbours.
        assert_eq!(count(&[(0.0, 0.0), (15.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), 5);
    }

    #[test]
    fn idle_ones_in_a_row_go_together_or_stay() {
        // Each of the three is near the line of its neighbours, but not all
        // are near the line from end to end.
        let bent = [(0.0, 0.0), (10.0, 0.0018), (20.0, 0.0027), (30.0, 0.0018), (40.0, 0.0), (40.0, 9.0), (0.0, 9.0)];
        assert_eq!(count(&bent), 7);
        let flat = [(0.0, 0.0), (10.0, 0.0004), (20.0, 0.0006), (30.0, 0.0004), (40.0, 0.0), (40.0, 9.0), (0.0, 9.0)];
        assert_eq!(count(&flat), 4);
    }

    #[test]
    fn a_curve_cut_at_two_places_is_whole_again() {
        let c = Side::curve((0.0, 0.0), (10.0, 30.0), (40.0, 30.0), (60.0, 0.0));
        let cut = [c.part(0.0, 0.2), c.part(0.2, 0.7), c.part(0.7, 1.0)];
        let back = Side::line(c.b, c.a);
        let ring = without_idle(&[cut[0], cut[1], cut[2], back]);
        assert_eq!(ring.len(), 2);
        let h = ring[0].h.unwrap();
        assert!(dist(h.0, (10.0, 30.0)) < 1e-9 && dist(h.1, (40.0, 30.0)) < 1e-9, "{h:?}");
        assert_eq!(open_without_idle(&cut).len(), 1);
        // A handle that has no length says nothing about the curve.
        let bare = [Side::curve((0.0, 0.0), (1.0, 5.0), (9.0, 9.0), (9.0, 9.0)), Side::curve((9.0, 9.0), (12.0, 9.0), (15.0, 5.0), (15.0, 0.0))];
        assert_eq!(open_without_idle(&bare).len(), 2);
        // Between a straight side and a curve an anchor is never idle.
        let mixed = [Side::line((-10.0, 0.0), (0.0, 0.0)), Side::curve((0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0))];
        assert_eq!(open_without_idle(&mixed).len(), 2);
    }

    #[test]
    fn never_below_three_and_a_circle_keeps_its_four() {
        let sliver = [(0.0, 0.0), (10.0, 0.0), (10.0, 0.0004), (5.0, 0.0004)];
        assert_eq!(count(&sliver), 4);
        let k = 0.5522847498307933 * 50.0;
        let q = |a: Pt, h: Pt, j: Pt, b: Pt| Side::curve(a, h, j, b);
        let disc = [
            q((0.0, -50.0), (k, -50.0), (50.0, -k), (50.0, 0.0)), q((50.0, 0.0), (50.0, k), (k, 50.0), (0.0, 50.0)),
            q((0.0, 50.0), (-k, 50.0), (-50.0, k), (-50.0, 0.0)), q((-50.0, 0.0), (-50.0, -k), (-k, -50.0), (0.0, -50.0)),
        ];
        assert_eq!(without_idle(&disc).len(), 4);
    }
}
