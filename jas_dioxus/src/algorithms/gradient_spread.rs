//! A gradient that goes on past its last stop, `repeat` or `reflect`
//! (GRADIENT.md, *How it is drawn*). Two halves: what is kept of one that
//! another program wrote ([`spread_linear`]), and the brush that goes on
//! ([`said_again`]), with the plain stops of it for a painter whose gradients only
//! pad ([`Again::said`]).

use crate::algorithms::gradient_remap::cut_to_line;
use crate::geometry::element::{GradientStop, SpreadMethod};
use crate::painter::{Again, Brush, ColorStop, LinearGradient, RadialGradient};

/// The most lengths that are drawn. The colour that the last one ends with goes on.
const LENGTHS: f64 = 256.0;

/// The stops of a linear gradient that repeats or reflects, whose one length goes
/// from `lo` to `hi` on the line it has here: with a stop at each end of the
/// length, moved along by whole lengths where it lies outside the line. One that
/// no move brings inside is longer than half the line, and at most two of it are
/// seen: they are said, as a pad. Mirrors the reference's `_spread_linear`.
pub fn spread_linear(stops: &[GradientStop], spread: SpreadMethod, lo: f64, hi: f64) -> (Vec<GradientStop>, SpreadMethod) {
    let (Some(&first), Some(&last)) = (stops.first(), stops.last()) else { return (Vec::new(), spread) };
    let mut said = stops.to_vec();
    if first.location > 0.0 {
        said.insert(0, GradientStop { location: 0.0, ..first });
    }
    if last.location < 100.0 {
        said.push(GradientStop { location: 100.0, ..last });
    }
    let back: Vec<GradientStop> = said.iter().rev().map(|s| GradientStop { location: 100.0 - s.location, ..*s }).collect();
    let length = hi - lo;
    let say = |start: f64, turn: f64| -> Vec<GradientStop> {
        let turned = spread == SpreadMethod::Reflect && turn.rem_euclid(2.0) == 1.0;
        (if turned { &back } else { &said }).iter().map(|s| GradientStop { location: start + length * s.location / 100.0, ..*s }).collect()
    };
    if lo >= -1e-9 && hi <= 100.0 + 1e-9 {
        return (say(lo, 0.0), spread);
    }
    let turn = (lo / length).floor();
    let start = lo - turn * length;
    if start + length <= 100.0 + 1e-9 {
        return (say(start, turn), spread);
    }
    let mut two = if start > 0.0 { say(start - length, turn + 1.0) } else { Vec::new() };
    // A reflection goes on with the colour that the length before ends with.
    let again = usize::from(!two.is_empty() && spread == SpreadMethod::Reflect);
    two.extend(say(start, turn).into_iter().skip(again));
    (cut_to_line(&two), SpreadMethod::Pad)
}

/// `brush`, going on as `spread` says over all of `seen` (the corners of what is
/// painted, in the brush's own space). One of which no more than its one length is
/// seen does not go on, and a radial whose focus is not inside its circle is left
/// as it is.
pub fn said_again(brush: Brush, spread: SpreadMethod, seen: &[(f64, f64)]) -> Brush {
    if spread == SpreadMethod::Pad {
        return brush;
    }
    match brush {
        Brush::Linear(g) => {
            let (Some(first), Some(last)) = (g.stops.first(), g.stops.last()) else { return Brush::Linear(g) };
            let (a, length) = (first.offset, last.offset - first.offset);
            let (dx, dy) = (g.x1 - g.x0, g.y1 - g.y0);
            let line = dx * dx + dy * dy;
            if length <= 1e-9 || line <= 0.0 {
                return Brush::Linear(g);
            }
            // Which length each corner is in; the first one is number 0.
            let (lo, hi) = seen.iter().map(|(x, y)| (((x - g.x0) * dx + (y - g.y0) * dy) / line - a) / length)
                .fold((0.0_f64, 1.0_f64), |(lo, hi), t| (lo.min(t.floor()), hi.max(t.ceil())));
            let (from, to) = (lo.max(-LENGTHS / 2.0) as i64, hi.min(LENGTHS / 2.0) as i64);
            if (from, to) == (0, 1) {
                return Brush::Linear(g);
            }
            let at = |t: f64| (g.x0 + t * dx, g.y0 + t * dy);
            let ((x0, y0), (x1, y1)) = (at(a), at(last.offset));
            let stops = g.stops.iter().map(|s| ColorStop { offset: (s.offset - a) / length, ..*s }).collect();
            let one = Brush::Linear(LinearGradient { x0, y0, x1, y1, stops });
            Brush::Again(Box::new(Again { one, mirror: spread == SpreadMethod::Reflect, from, to }))
        }
        Brush::Radial(g) => {
            let (Some(first), Some(last)) = (g.stops.first(), g.stops.last()) else { return Brush::Radial(g) };
            let length = last.offset;
            let (dx, dy) = (g.x1 - g.x0, g.y1 - g.y0);
            let k = g.r1 * g.r1 - dx * dx - dy * dy;
            if length <= 1e-9 || k <= 0.0 {
                return Brush::Radial(g);
            }
            // The circles go from the focus outwards; a corner is on number t.
            let far = seen.iter().map(|(x, y)| {
                let (wx, wy) = (x - g.x0, y - g.y0);
                let along = wx * dx + wy * dy;
                ((along * along + k * (wx * wx + wy * wy)).sqrt() - along) / k
            }).fold(0.0_f64, f64::max);
            let to = (far / length).ceil().clamp(1.0, LENGTHS) as i64;
            if to == 1 {
                return Brush::Radial(g);
            }
            let mut stops: Vec<ColorStop> = g.stops.iter().map(|s| ColorStop { offset: s.offset / length, ..*s }).collect();
            if first.offset > 0.0 {
                stops.insert(0, ColorStop { offset: 0.0, ..*first });
            }
            let one = Brush::Radial(RadialGradient { x1: g.x0 + length * dx, y1: g.y0 + length * dy, r1: length * g.r1, stops, ..g });
            Brush::Again(Box::new(Again { one, mirror: spread == SpreadMethod::Reflect, from: 0, to }))
        }
        other => other,
    }
}

impl Again {
    /// The same picture with stops alone: one gradient as long as all the lengths
    /// that are seen, and the stops said for each of them.
    pub fn said(&self) -> Brush {
        let (from, to) = (self.from as f64, self.to as f64);
        match &self.one {
            Brush::Linear(g) => {
                let at = |n: f64| (g.x0 + n * (g.x1 - g.x0), g.y0 + n * (g.y1 - g.y0));
                let ((x0, y0), (x1, y1)) = (at(from), at(to));
                Brush::Linear(LinearGradient { x0, y0, x1, y1, stops: self.lengths(&g.stops) })
            }
            // The circles all come out of the focus, so there is none before number 0.
            Brush::Radial(g) => Brush::Radial(RadialGradient {
                x1: g.x0 + to * (g.x1 - g.x0), y1: g.y0 + to * (g.y1 - g.y0), r1: to * g.r1,
                stops: self.lengths(&g.stops),
                ..*g
            }),
            other => other.clone(),
        }
    }

    /// The stops of `one`, said for each length from `from` up to `to`.
    fn lengths(&self, one: &[ColorStop]) -> Vec<ColorStop> {
        let back: Vec<ColorStop> = one.iter().rev().map(|s| ColorStop { offset: 1.0 - s.offset, ..*s }).collect();
        let count = (self.to - self.from) as f64;
        (self.from..self.to).flat_map(|m| {
            let stops: &[ColorStop] = if self.mirror && m.rem_euclid(2) == 1 { &back } else { one };
            stops.iter().map(move |s| ColorStop { offset: (((m - self.from) as f64 + s.offset) / count).clamp(0.0, 1.0), ..*s })
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::Color;

    fn stop(offset: f64, r: f64) -> ColorStop {
        ColorStop { offset, color: Color::rgb(r, 0.0, 0.0) }
    }

    /// The red that `stops` have at `at`.
    fn red(stops: &[ColorStop], at: f64) -> f64 {
        let r = |s: &ColorStop| s.color.to_rgba().0;
        let after = stops.iter().position(|s| s.offset > at).unwrap_or(stops.len());
        match (after.checked_sub(1).map(|i| &stops[i]), stops.get(after)) {
            (Some(a), Some(b)) => r(a) + (r(b) - r(a)) * (at - a.offset) / (b.offset - a.offset),
            (Some(s), None) | (None, Some(s)) => r(s),
            (None, None) => panic!("no stops"),
        }
    }

    /// Where on its one length a backend that repeats by itself is at `t`.
    fn native(again: &Again, t: f64) -> f64 {
        let f = t - t.floor();
        if again.mirror && t.floor().rem_euclid(2.0) == 1.0 { 1.0 - f } else { f }
    }

    /// A line from 0 to 100 whose length is its 40 to 60, seen from -50 to 210:
    /// at every place it has the colour that the length has there, from the stops
    /// said again and from the one length alone.
    #[test]
    fn a_line_is_said_again_as_far_as_it_is_seen() {
        for (spread, name) in [(SpreadMethod::Repeat, "repeat"), (SpreadMethod::Reflect, "reflect")] {
            let g = LinearGradient { x0: 0.0, y0: 0.0, x1: 100.0, y1: 0.0, stops: vec![stop(0.4, 0.0), stop(0.45, 1.0), stop(0.6, 0.2)] };
            let one = [stop(0.0, 0.0), stop(0.25, 1.0), stop(1.0, 0.2)];
            let Brush::Again(again) = said_again(Brush::Linear(g), spread, &[(-50.0, 0.0), (210.0, 30.0)]) else { panic!("it goes on") };
            assert_eq!((again.mirror, again.from, again.to), (spread == SpreadMethod::Reflect, -5, 9), "{name}");
            let Brush::Linear(alone) = &again.one else { panic!("a line") };
            let Brush::Linear(out) = again.said() else { panic!("a line") };
            assert!(out.x0 <= -50.0 && out.x1 >= 210.0 && out.x1 - out.x0 < 320.0, "{name}: {} to {}", out.x0, out.x1);
            for x in (0..259).map(|i| f64::from(i) - 49.5) {
                let t = (x / 100.0 - 0.4) / 0.2;
                let turned = spread == SpreadMethod::Reflect && t.floor().rem_euclid(2.0) == 1.0;
                let f = t - t.floor();
                let (got, want) = (red(&out.stops, (x - out.x0) / (out.x1 - out.x0)), red(&one, if turned { 1.0 - f } else { f }));
                assert!((got - want).abs() < 1e-9, "{name} at {x}: {got}, not {want}");
                let got = red(&alone.stops, native(&again, (x - alone.x0) / (alone.x1 - alone.x0)));
                assert!((got - want).abs() < 1e-9, "{name} at {x}, by a backend that repeats: {got}, not {want}");
            }
        }
    }

    /// The same of a radial with its focus moved: along two rays from the focus.
    #[test]
    fn a_circle_is_said_again_as_far_as_it_is_seen() {
        let g = RadialGradient { x0: 4.0, y0: 0.0, r0: 0.0, x1: 0.0, y1: 0.0, r1: 10.0, stops: vec![stop(0.2, 0.0), stop(0.8, 1.0)] };
        // One length is 0.8 of the circle, and its first quarter is flat.
        let one = [stop(0.0, 0.0), stop(0.25, 0.0), stop(1.0, 1.0)];
        for spread in [SpreadMethod::Repeat, SpreadMethod::Reflect] {
            let Brush::Again(again) = said_again(Brush::Radial(g.clone()), spread, &[(-60.0, 0.0), (60.0, 0.0)]) else { panic!("it goes on") };
            let Brush::Radial(alone) = &again.one else { panic!("a circle") };
            assert_eq!((again.from, alone.x0, alone.y0, alone.r0, alone.y1), (0, 4.0, 0.0, 0.0, 0.0));
            let Brush::Radial(out) = again.said() else { panic!("a circle") };
            assert_eq!((out.x0, out.y0, out.r0, out.y1), (4.0, 0.0, 0.0, 0.0));
            // To the right the circle t ends at 4 + 6t, to the left at 4 - 14t.
            for (x, t) in [(59.0, 55.0 / 6.0), (5.0, 1.0 / 6.0), (30.0, 26.0 / 6.0), (-59.0, 63.0 / 14.0), (-9.0, 13.0 / 14.0)] {
                let reach = if x > 4.0 { out.x1 + out.r1 - 4.0 } else { 4.0 - (out.x1 - out.r1) };
                let n = t / 0.8_f64;
                let f = n - n.floor();
                let f = if spread == SpreadMethod::Reflect && n.floor().rem_euclid(2.0) == 1.0 { 1.0 - f } else { f };
                let got = red(&out.stops, (x - 4.0_f64).abs() / reach);
                assert!((got - red(&one, f)).abs() < 1e-9, "{spread:?} at {x}: {got}, not {}", red(&one, f));
                let reach = if x > 4.0 { alone.x1 + alone.r1 - 4.0 } else { 4.0 - (alone.x1 - alone.r1) };
                let got = red(&alone.stops, native(&again, (x - 4.0_f64).abs() / reach));
                assert!((got - red(&one, f)).abs() < 1e-9, "{spread:?} at {x}, by a backend that repeats: {got}, not {}", red(&one, f));
            }
        }
    }

    #[test]
    fn a_gradient_that_pads_or_has_no_length_is_left_alone() {
        let line = |a: f64, b: f64| Brush::Linear(LinearGradient { x0: 0.0, y0: 0.0, x1: 10.0, y1: 0.0, stops: vec![stop(a, 0.0), stop(b, 1.0)] });
        let cone = Brush::Radial(RadialGradient { x0: 10.0, y0: 0.0, r0: 0.0, x1: 0.0, y1: 0.0, r1: 10.0, stops: vec![stop(0.0, 0.0), stop(1.0, 1.0)] });
        let seen = [(-100.0, 0.0), (100.0, 0.0)];
        assert_eq!(said_again(line(0.2, 0.4), SpreadMethod::Pad, &seen), line(0.2, 0.4));
        assert_eq!(said_again(line(0.4, 0.4), SpreadMethod::Repeat, &seen), line(0.4, 0.4));
        assert_eq!(said_again(cone.clone(), SpreadMethod::Repeat, &seen), cone);
    }

    /// Where no more than the one length is seen nothing goes on, and the brush is
    /// the plain one: no backend is asked to join its end to its start.
    #[test]
    fn a_gradient_seen_for_one_length_only_does_not_go_on() {
        let line = Brush::Linear(LinearGradient { x0: 0.0, y0: 0.0, x1: 10.0, y1: 0.0, stops: vec![stop(0.0, 0.0), stop(1.0, 1.0)] });
        let circle = Brush::Radial(RadialGradient { x0: 0.0, y0: 0.0, r0: 0.0, x1: 0.0, y1: 0.0, r1: 10.0, stops: vec![stop(0.5, 0.0), stop(1.0, 1.0)] });
        for plain in [line, circle] {
            assert_eq!(said_again(plain.clone(), SpreadMethod::Repeat, &[(0.0, 0.0), (10.0, 0.0)]), plain);
            assert!(matches!(said_again(plain, SpreadMethod::Repeat, &[(0.0, 0.0), (10.1, 0.0)]), Brush::Again(_)));
        }
    }

    /// However short one length is, there is an end to them.
    #[test]
    fn no_more_than_256_lengths_are_said() {
        let g = LinearGradient { x0: 0.0, y0: 0.0, x1: 1.0, y1: 0.0, stops: vec![stop(0.0, 0.0), stop(0.001, 1.0)] };
        let Brush::Again(again) = said_again(Brush::Linear(g), SpreadMethod::Repeat, &[(-1e6, 0.0), (1e6, 0.0)]) else { panic!("it goes on") };
        let Brush::Linear(out) = again.said() else { panic!("a line") };
        assert_eq!(out.stops.len(), 512);
        assert!(out.stops.windows(2).all(|w| w[0].offset <= w[1].offset));
    }
}
