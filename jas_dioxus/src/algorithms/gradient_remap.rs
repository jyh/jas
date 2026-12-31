//! Re-express a LINEAR gradient's stop locations on a sub-region of the
//! element it was authored on. Geometry-only: no document, no element.
//!
//! # Why this exists
//!
//! A gradient in this model carries **no position**. A linear gradient is an
//! `angle` plus a list of stops, and the painter resolves it against the
//! element's OWN bounding box: the ramp runs from `centre - half_diag * u` to
//! `centre + half_diag * u`, where `u = (cos θ, −sin θ)` and `half_diag` is
//! half the bbox diagonal (`painter::element_render::resolve_gradient`).
//!
//! So when an element is SPLIT — a severing path erase, whose fragments each
//! inherit the parent's gradient verbatim — every fragment re-fits the whole
//! ramp to its own smaller box. Three fragments of a red-to-blue hull each run
//! the full red-to-blue instead of each showing its slice.
//!
//! # The remap
//!
//! Parent and fragment share the angle, so they project onto the SAME
//! direction `u` and every parent stop has a well-defined absolute position
//! along it. Re-expressing that position as a fraction of the fragment's own
//! span is a plain affine map of `location`, which this module applies, then
//! clips to `[0, 100]` with interpolated colours inserted at the endpoints so
//! the visible ramp is exact.
//!
//! # What it does NOT do
//!
//! - **RADIAL** is remapped by [`remap_radial_gradient`]: its oval's centre,
//!   focus and first half-axis are re-expressed in `fragment`'s box fractions
//!   (`center_x`, `center_y`, `focus_x`, `focus_y`, `radius`) so `place_on`
//!   draws the exact same oval on `fragment` without touching `stops`,
//!   `angle`, `aspect_ratio` or `spread_method` (row 633).
//! - **FREEFORM is not remapped.** Freeform gradients carry nodes, not stops,
//!   and `resolve_gradient` returns `None` for them — nothing is painted, so
//!   there is nothing to preserve.
//! - **`midpoint_to_next` is carried through unchanged.** It is the one field
//!   this remap does not correct, and the reason it is not a visible error
//!   today is that `resolve_gradient` never reads it: it builds its
//!   `ColorStop`s from `location`, `color` and `opacity` only. If the painter
//!   ever honours midpoints, a clipped first or last segment will need its
//!   midpoint recomputed and this note is the place that says so.

use crate::geometry::element::{Color, Gradient, GradientStop, GradientType, SpreadMethod, Transform};

/// A bounding box as `(x, y, w, h)` — the same shape
/// `painter::element_render::resolve_gradient` receives.
pub type BBox = (f64, f64, f64, f64);

/// Scalar position of a bbox centre along the gradient direction, and half the
/// bbox diagonal — the two numbers that place a linear ramp.
///
/// `u = (cos θ, −sin θ)` matches the painter exactly, y-down negation
/// included. The centre's projection is `centre · u`; because both boxes use
/// the same `u`, the difference of two such projections is the signed distance
/// between the two ramp centres along the ramp.
fn axis_frame(bbox: BBox, angle_deg: f64) -> (f64, f64) {
    let (bx, by, bw, bh) = bbox;
    let rad = angle_deg.to_radians();
    let ux = rad.cos();
    let uy = -rad.sin();
    let cx = bx + bw / 2.0;
    let cy = by + bh / 2.0;
    let half_diag = (bw * bw + bh * bh).sqrt() / 2.0;
    (cx * ux + cy * uy, half_diag)
}

/// Linear blend of two stops' colour and opacity at fraction `t` of the way
/// from `a` to `b`.
///
/// Channel-wise in **sRGB**, because that is the space the ramp is
/// interpolated in downstream: `resolve_gradient` hands the painter plain
/// `ColorStop`s and the renderer blends their RGBA. A consequence worth
/// stating rather than discovering: an endpoint inserted between two CMYK or
/// HSB stops comes out as `Color::Rgb`, since it is the colour that space
/// produced at that position and there is no round trip back.
fn blend(a: &GradientStop, b: &GradientStop, t: f64) -> (Color, f64) {
    let (ar, ag, ab, aa) = a.color.to_rgba();
    let (br, bg, bb, ba) = b.color.to_rgba();
    let mix = |x: f64, y: f64| x + (y - x) * t;
    // Match Swift and Python's 8-bit `#rrggbb` stop representation (round half
    // away from zero) so all three ports hold identical cut-stop colours.
    let q8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    (
        Color::Rgb {
            r: q8(mix(ar, br)),
            g: q8(mix(ag, bg)),
            b: q8(mix(ab, bb)),
            a: mix(aa, ba),
        },
        mix(a.opacity, b.opacity),
    )
}

/// Colour and opacity of the ramp at remapped location `at`, given stops whose
/// `location`s are the REMAPPED ones (already possibly outside `[0, 100]`) in
/// non-decreasing order. Before the first stop and after the last, a linear
/// gradient paints the end colour flat, which is what the clamped arms return.
fn sample(remapped: &[GradientStop], at: f64) -> (Color, f64) {
    let first = &remapped[0];
    let last = &remapped[remapped.len() - 1];
    if at <= first.location {
        return (first.color, first.opacity);
    }
    if at >= last.location {
        return (last.color, last.opacity);
    }
    for w in remapped.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if at >= a.location && at <= b.location {
            let span = b.location - a.location;
            // Coincident stops are a hard colour break; take the later one,
            // which is what a zero-width segment means.
            if span <= 0.0 {
                return (b.color, b.opacity);
            }
            return blend(a, b, (at - a.location) / span);
        }
    }
    (last.color, last.opacity)
}

/// Remap `stops` (a LINEAR gradient's, authored against `parent`) onto the
/// sub-region `fragment`, both at the same `angle_deg`.
///
/// Returns stops whose `location`s all lie in `[0, 100]` and which paint the
/// same colours over `fragment` that the parent's ramp painted there.
///
/// Returns the input unchanged when there is nothing to do or nothing to do it
/// with: fewer than two stops (the painter refuses to build a brush at all),
/// or a fragment whose diagonal is zero (a degenerate box has no span to map
/// onto, and dividing by it would produce infinities).
pub fn remap_linear_stops(
    stops: &[GradientStop],
    angle_deg: f64,
    parent: BBox,
    fragment: BBox,
) -> Vec<GradientStop> {
    if stops.len() < 2 {
        return stops.to_vec();
    }
    let (parent_centre, parent_half) = axis_frame(parent, angle_deg);
    let (frag_centre, frag_half) = axis_frame(fragment, angle_deg);
    if frag_half <= 0.0 {
        return stops.to_vec();
    }

    // A stop at parent location L sits at absolute position
    //   parent_centre + (2L/100 − 1) · parent_half
    // and the fragment's own ramp spans frag_centre ± frag_half, so
    //   L' = 50 · ( (absolute − frag_centre) / frag_half + 1 ).
    let remapped: Vec<GradientStop> = stops
        .iter()
        .map(|s| {
            let absolute =
                parent_centre + (2.0 * s.location / 100.0 - 1.0) * parent_half;
            GradientStop {
                location: 50.0 * ((absolute - frag_centre) / frag_half + 1.0),
                ..*s
            }
        })
        .collect();
    cut_to_line(&remapped)
}

/// `remapped` (at least one stop) clipped to `[0, 100]`. Interior stops survive
/// as they are; the two ends are replaced by SAMPLES of the remapped ramp, so
/// the colour at the fragment's own edges is the colour the parent's ramp had
/// there.
pub fn cut_to_line(remapped: &[GradientStop]) -> Vec<GradientStop> {
    let mut out: Vec<GradientStop> = Vec::with_capacity(remapped.len() + 2);
    let (c0, o0) = sample(remapped, 0.0);
    out.push(GradientStop {
        color: c0,
        opacity: o0,
        location: 0.0,
        midpoint_to_next: remapped[0].midpoint_to_next,
    });
    for s in remapped {
        if s.location > 0.0 && s.location < 100.0 {
            out.push(*s);
        }
    }
    let (c1, o1) = sample(remapped, 100.0);
    out.push(GradientStop {
        color: c1,
        opacity: o1,
        location: 100.0,
        midpoint_to_next: remapped[remapped.len() - 1].midpoint_to_next,
    });
    out
}

/// Re-express a RADIAL gradient authored against `parent` onto `fragment` so
/// `place_on(fragment)` places the exact same oval (same centre, focus, first
/// half-axis, aspect ratio, angle, stops and spread method) in local space
/// (row 633).
///
/// Returns `g` unchanged when there is nothing to preserve (fewer than two
/// stops, identical boxes, or a degenerate zero-span box). On a 1D fragment
/// where one axis has zero extent (`fw == 0` or `fh == 0`), that axis's
/// fractional coordinates are left untouched so no division by zero occurs.
pub fn remap_radial_gradient(g: &Gradient, parent: BBox, fragment: BBox) -> Gradient {
    if g.stops.len() < 2 || parent == fragment {
        return g.clone();
    }
    let (px, py, pw, ph) = parent;
    let (fx, fy, fw, fh) = fragment;
    let parent_span = pw.max(ph);
    let frag_span = fw.max(fh);
    if parent_span <= 0.0 || frag_span <= 0.0 {
        return g.clone();
    }
    let map_x = |t: f64| if fw > 0.0 { (px + pw * t - fx) / fw } else { t };
    let map_y = |t: f64| if fh > 0.0 { (py + ph * t - fy) / fh } else { t };
    let mut out = g.clone();
    out.center_x = map_x(g.center_x);
    out.center_y = map_y(g.center_y);
    out.focus_x = g.focus_x.map(map_x);
    out.focus_y = g.focus_y.map(map_y);
    out.radius = g.radius * (parent_span / frag_span);
    out
}

// ---------------------------------------------------------------------------
// The boolean operations (specification/BOOLEAN.md, *Gradients*)
// ---------------------------------------------------------------------------

/// How near a stop lies to an end of the scale that is on it.
const ON_END: f64 = 1e-9;

/// `g`, which lay on the box `old`, told anew for the box `new`, so that every
/// place keeps its colour. `k` leads from the coordinates of `old` into those of
/// `new`; None when they are the same. The path eraser does less: it has
/// [`remap_linear_stops`].
pub fn kept_in_place(g: &Gradient, old: BBox, new: BBox, k: Option<Transform>) -> Gradient {
    if g.stops.len() < 2 || g.gtype == GradientType::Freeform || k.is_some_and(|k| k.inverse().is_none()) {
        return g.clone();
    }
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-5;
    let same = near(old.0, new.0) && near(old.1, new.1) && near(old.0 + old.2, new.0 + new.2) && near(old.1 + old.3, new.1 + new.3);
    match (g.gtype, k) {
        (_, None) if same => g.clone(),
        (GradientType::Radial, None) => remap_radial_gradient(g, old, new),
        (GradientType::Radial, Some(k)) => radial_through(g, old, new, &k),
        _ => linear_through(g, old, new, k),
    }
}

fn linear_through(g: &Gradient, old: BBox, new: BBox, k: Option<Transform>) -> Gradient {
    // A stop outside the scale is not painted.
    let mut row: Vec<GradientStop> = g.stops.iter().filter(|s| (0.0..=100.0).contains(&s.location)).copied().collect();
    row.sort_by(|a, b| a.location.total_cmp(&b.location));
    let half = |b: BBox| b.2.hypot(b.3) / 2.0;
    let middle = |b: BBox| (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0);
    if row.is_empty() || !(half(new) > 0.0) {
        return g.clone();
    }
    let u = (g.angle.to_radians().cos(), -g.angle.to_radians().sin());
    // The new direction is square to where K takes the lines of one colour.
    let (v, angle) = match k {
        None => (u, g.angle),
        Some(k) => {
            let along = |p: (f64, f64)| (k.a * p.0 + k.c * p.1, k.b * p.0 + k.d * p.1);
            let (w, on) = (along((-u.1, u.0)), along(u));
            let l = w.0.hypot(w.1);
            let v = (w.1 / l, -w.0 / l);
            let v = if v.0 * on.0 + v.1 * on.1 < 0.0 { (-v.0, -v.1) } else { v };
            (v, (-v.1).atan2(v.0).to_degrees())
        }
    };
    let (c0, k0, c1, k1) = (middle(old), half(old), middle(new), half(new));
    for s in &mut row {
        let out = (2.0 * s.location / 100.0 - 1.0) * k0;
        let p = (c0.0 + out * u.0, c0.1 + out * u.1);
        let p = k.map_or(p, |k| k.apply_point(p.0, p.1));
        s.location = 50.0 * (((p.0 - c1.0) * v.0 + (p.1 - c1.1) * v.1) / k1 + 1.0);
        for end in [0.0, 100.0] {
            if (s.location - end).abs() < ON_END { s.location = end; }
        }
    }
    let (stops, spread_method) = match g.spread_method {
        SpreadMethod::Pad => (cut_inside(&row), SpreadMethod::Pad),
        SpreadMethod::Repeat => one_length(row, false),
        SpreadMethod::Reflect => one_length(row, true),
    };
    Gradient { stops, spread_method, angle, ..g.clone() }
}

/// The row of a gradient that goes on over and over: the length from the first
/// stop to the last, moved into 0 to 100. Where it does not fit in there, what
/// is seen of it, which goes on no more.
fn one_length(row: Vec<GradientStop>, turns: bool) -> (Vec<GradientStop>, SpreadMethod) {
    let (first, last) = (row[0].location, row[row.len() - 1].location);
    let (length, goes_on) = (last - first, if turns { SpreadMethod::Reflect } else { SpreadMethod::Repeat });
    if length <= ON_END {
        return (cut_inside(&row), SpreadMethod::Pad);
    }
    if first >= 0.0 && last <= 100.0 {
        return (row, goes_on);
    }
    let moved = |n: f64| -> Vec<GradientStop> {
        let begin = first + n * length;
        if !turns || n.rem_euclid(2.0) == 0.0 {
            return row.iter().map(|s| GradientStop { location: begin + (s.location - first), ..*s }).collect();
        }
        let m = row.len();
        (0..m)
            .map(|i| {
                let s = row[m - 1 - i];
                // The middle between two stops is told by the first of them.
                let midpoint_to_next = if i + 1 < m { 100.0 - row[m - 2 - i].midpoint_to_next } else { s.midpoint_to_next };
                GradientStop { location: begin + (last - s.location), midpoint_to_next, ..s }
            })
            .collect()
    };
    let n = (-(first + ON_END) / length).ceil();
    let mut this = moved(n);
    if this[this.len() - 1].location <= 100.0 + ON_END {
        for s in &mut this {
            s.location = s.location.clamp(0.0, 100.0);
        }
        return (this, goes_on);
    }
    let two: Vec<GradientStop> = moved(n - 1.0).into_iter().chain(this).collect();
    (cut_inside(&two), SpreadMethod::Pad)
}

/// `row` cut to 0 to 100, with a stop at each end in the colour that it has
/// there; on a hard edge that of the inner side.
fn cut_inside(row: &[GradientStop]) -> Vec<GradientStop> {
    let (first, last) = (row[0], row[row.len() - 1]);
    let between = |a: &GradientStop, b: &GradientStop, at: f64| {
        let t = (at - a.location) / (b.location - a.location);
        if t <= 0.0 { (a.color, a.opacity) } else if t >= 1.0 { (b.color, b.opacity) } else { blend(a, b, t) }
    };
    let begin = match row.iter().rposition(|s| s.location <= 0.0) {
        None => (first.color, first.opacity),
        Some(i) if i + 1 == row.len() => (last.color, last.opacity),
        Some(i) => between(&row[i], &row[i + 1], 0.0),
    };
    let end = match row.iter().position(|s| s.location >= 100.0) {
        None => (last.color, last.opacity),
        Some(0) => (first.color, first.opacity),
        Some(i) => between(&row[i - 1], &row[i], 100.0),
    };
    let stop = |(color, opacity), location, midpoint_to_next| GradientStop { color, opacity, location, midpoint_to_next };
    let mut out = vec![stop(begin, 0.0, first.midpoint_to_next)];
    out.extend(row.iter().filter(|s| s.location > 0.0 && s.location < 100.0));
    out.push(stop(end, 100.0, last.midpoint_to_next));
    out
}

/// A radial through `k`: its oval becomes another oval.
fn radial_through(g: &Gradient, old: BBox, new: BBox, k: &Transform) -> Gradient {
    let was = g.place_on(old);
    let part = |p: (f64, f64)| {
        let p = k.apply_point(p.0, p.1);
        (if new.2 > 0.0 { (p.0 - new.0) / new.2 } else { 0.5 }, if new.3 > 0.0 { (p.1 - new.1) / new.3 } else { 0.5 })
    };
    let (r, q, (sin, cos)) = (was.first, was.ratio, was.angle.to_radians().sin_cos());
    // The stretch (r, q·r), the turn, and K without its shift.
    let (ta, tb, tc, td) = (cos * r, -sin * r, sin * q * r, cos * q * r);
    let n = (k.a * ta + k.c * tb, k.b * ta + k.d * tb, k.a * tc + k.c * td, k.b * tc + k.d * td);
    let (e, f, h) = (n.0 * n.0 + n.2 * n.2, n.0 * n.1 + n.2 * n.3, n.1 * n.1 + n.3 * n.3);
    let r1 = ((e + h) / 2.0 + ((e - h) / 2.0).hypot(f)).sqrt();
    let r2 = (n.0 * n.3 - n.1 * n.2).abs() / r1;
    let span = new.2.max(new.3) / 2.0;
    if !(r1 > 0.0 && span > 0.0) {
        return g.clone();
    }
    // A circle has no angle.
    let round = (e - h).hypot(2.0 * f) <= 1e-12 * (e + h);
    let mut out = g.clone();
    (out.center_x, out.center_y) = part(was.center);
    if g.focus_x.is_some() || g.focus_y.is_some() {
        let focus = part(was.focus);
        (out.focus_x, out.focus_y) = (Some(focus.0), Some(focus.1));
    }
    out.radius = 100.0 * r1 / span;
    out.aspect_ratio = if round { 100.0 } else { 100.0 * r2 / r1 };
    out.angle = if round { 0.0 } else { -0.5 * (2.0 * f).atan2(e - h).to_degrees() };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    const GREEN: Color = Color::Rgb { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };
    const BLUE: Color = Color::Rgb { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };

    fn stop(color: Color, location: f64) -> GradientStop {
        GradientStop { color, opacity: 100.0, location, midpoint_to_next: 50.0 }
    }

    /// Numbers by chance, the same every time.
    struct Dice(u64);
    impl Dice {
        fn next(&mut self, from: f64, to: f64) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            from + (to - from) * ((self.0 >> 33) as f64 / (1u64 << 31) as f64)
        }
    }

    /// Where a place lies on a linear's scale, by CANVAS.md, *Linear*.
    fn along(g: &Gradient, b: BBox, p: (f64, f64)) -> f64 {
        let (half, a) = (b.2.hypot(b.3) / 2.0, g.angle.to_radians());
        let (x, y) = (p.0 - b.0 - b.2 / 2.0, p.1 - b.1 - b.3 / 2.0);
        50.0 + 50.0 * (x * a.cos() - y * a.sin()) / half
    }

    /// The same for a radial whose focus is its centre.
    fn outward(g: &Gradient, b: BBox, p: (f64, f64)) -> f64 {
        let (r, a) = (b.2.max(b.3) / 2.0 * g.radius / 100.0, g.angle.to_radians());
        let (x, y) = (p.0 - b.0 - b.2 * g.center_x, p.1 - b.1 - b.3 * g.center_y);
        let (u, v) = (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
        100.0 * (u / r).hypot(v / (r * g.aspect_ratio / 100.0))
    }

    /// The colour at a place of the scale, spread and all; None beside a hard edge.
    fn colour(g: &Gradient, at: f64) -> Option<[f64; 3]> {
        let (first, last) = (g.stops[0].location, g.stops[g.stops.len() - 1].location);
        let n = ((at - first) / (last - first)).floor();
        let at = match g.spread_method {
            SpreadMethod::Pad => at,
            SpreadMethod::Reflect if n.rem_euclid(2.0) == 1.0 => last - (at - first - n * (last - first)),
            _ => at - n * (last - first),
        };
        let of = |c: Color| { let c = c.to_rgba(); [c.0, c.1, c.2] };
        if g.stops.windows(2).any(|w| w[1].location - w[0].location < 1e-6 && (at - w[0].location).abs() < 1e-3)
            || g.spread_method == SpreadMethod::Repeat && (at - first).min(last - at) < 1e-3 {
            return None;
        }
        if at <= first { return Some(of(g.stops[0].color)); }
        for w in g.stops.windows(2).filter(|w| at <= w[1].location && w[1].location > w[0].location) {
            let (t, a, b) = ((at - w[0].location) / (w[1].location - w[0].location), of(w[0].color), of(w[1].color));
            return Some([0, 1, 2].map(|i| a[i] + t * (b[i] - a[i])));
        }
        Some(of(g.stops[g.stops.len() - 1].color))
    }

    #[test]
    fn every_place_keeps_its_colour() {
        let mut d = Dice(7);
        let mut looked = 0;
        for round in 0..4000 {
            let old = (d.next(-50.0, 50.0), d.next(-50.0, 50.0), d.next(5.0, 90.0), d.next(5.0, 90.0));
            let new = (d.next(-50.0, 50.0), d.next(-50.0, 50.0), d.next(5.0, 90.0), d.next(5.0, 90.0));
            let mut g = Gradient { angle: d.next(-180.0, 180.0), ..Gradient::default() };
            let (a, b) = (d.next(0.0, 45.0), d.next(55.0, 100.0));
            g.stops = vec![stop(RED, a), stop(GREEN, 50.0), stop(BLUE, 50.0), stop(RED, b)];
            g.spread_method = [SpreadMethod::Pad, SpreadMethod::Repeat, SpreadMethod::Reflect][round % 3];
            let radial = round % 2 == 1;
            if radial {
                g.gtype = GradientType::Radial;
                g.spread_method = SpreadMethod::Pad;
                (g.radius, g.aspect_ratio) = (d.next(20.0, 300.0), d.next(10.0, 200.0));
                (g.center_x, g.center_y) = (d.next(-0.5, 1.5), d.next(-0.5, 1.5));
            }
            let k = (round % 4 > 1).then(|| Transform {
                a: d.next(-2.0, 2.0), b: d.next(-2.0, 2.0), c: d.next(-2.0, 2.0), d: d.next(-2.0, 2.0), e: d.next(-20.0, 20.0), f: d.next(-20.0, 20.0),
            });
            if k.is_some_and(|k| (k.a * k.d - k.b * k.c).abs() < 0.05) { continue; }
            let told = kept_in_place(&g, old, new, k);
            assert!(told.stops.iter().all(|s| (0.0..=100.0).contains(&s.location)), "{told:?}");
            for _ in 0..20 {
                let there = (new.0 + d.next(0.0, 1.0) * new.2, new.1 + d.next(0.0, 1.0) * new.3);
                let here = k.map_or(there, |k| k.inverse().unwrap().apply_point(there.0, there.1));
                let on = |g: &Gradient, b, p| if radial { outward(g, b, p) } else { along(g, b, p) };
                let (Some(was), Some(is)) = (colour(&g, on(&g, old, here)), colour(&told, on(&told, new, there))) else { continue };
                looked += 1;
                assert!((0..3).all(|i| (was[i] - is[i]).abs() < 1.0 / 255.0), "{round}: {was:?} became {is:?}\n{g:?}\n{told:?}");
            }
        }
        assert!(looked > 60_000, "{looked}");
    }

    #[test]
    fn a_hard_edge_on_an_end_has_the_inner_colour() {
        let g = Gradient { stops: vec![stop(RED, 0.0), stop(RED, 50.0), stop(BLUE, 50.0), stop(BLUE, 100.0)], ..Gradient::default() };
        let colours = |g: Gradient| g.stops.iter().map(|s| (s.location, s.color)).collect::<Vec<_>>();
        // On a box without height the scale runs from side to side.
        assert_eq!(colours(kept_in_place(&g, (0.0, 0.0, 100.0, 0.0), (50.0, 0.0, 50.0, 0.0), None)), [(0.0, BLUE), (100.0, BLUE)]);
        assert_eq!(colours(kept_in_place(&g, (0.0, 0.0, 100.0, 0.0), (0.0, 0.0, 50.0, 0.0), None)), [(0.0, RED), (100.0, RED)]);
    }

    #[test]
    fn what_paints_nothing_and_what_does_not_move_keeps_its_numbers() {
        let one = Gradient { stops: vec![stop(RED, 10.0)], ..Gradient::default() };
        assert_eq!(kept_in_place(&one, (0.0, 0.0, 9.0, 9.0), (0.0, 0.0, 5.0, 9.0), None), one);
        let free = Gradient { gtype: GradientType::Freeform, stops: vec![stop(RED, 0.0), stop(BLUE, 90.0)], ..Gradient::default() };
        assert_eq!(kept_in_place(&free, (0.0, 0.0, 9.0, 9.0), (0.0, 0.0, 5.0, 9.0), None), free);
        let two = Gradient { stops: vec![stop(RED, 10.0), stop(BLUE, 90.0)], ..Gradient::default() };
        assert_eq!(kept_in_place(&two, (0.0, 0.0, 9.0, 9.0), (1e-6, 0.0, 9.0, 9.0), None), two);
    }
}
