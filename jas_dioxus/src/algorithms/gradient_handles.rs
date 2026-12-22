//! The Gradient tool's handles: where they stand, and what a drag of one
//! writes (`transcripts/GRADIENT_TOOL.md`). The reference is
//! `workspace_interpreter/gradient_handles.py`; the corpus the three read is
//! `test_fixtures/gradient_tool/handles.json`.
//!
//! Everything is in the space of the element's own box, on which its gradient
//! is laid out: a caller takes the pointer back through the element's
//! transforms first, and the handles forward after. A drag is always asked with
//! the gradient AS IT WAS AT THE PRESS, so it has no memory: a pointer that
//! comes back finds what was there.

use crate::geometry::element::{Gradient, GradientType};

type Point = (f64, f64);
type Bounds = (f64, f64, f64, f64);

/// One handle, in the order that a tie between two is settled: the first wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Focus,
    First,
    Second,
    Center,
    End,
    Start,
}

impl Handle {
    const ORDER: [Handle; 6] = [Handle::Focus, Handle::First, Handle::Second, Handle::Center, Handle::End, Handle::Start];

    /// The name the tool's state holds.
    pub fn name(self) -> &'static str {
        match self {
            Handle::Focus => "focus",
            Handle::First => "first",
            Handle::Second => "second",
            Handle::Center => "center",
            Handle::End => "end",
            Handle::Start => "start",
        }
    }

    pub fn named(name: &str) -> Option<Handle> {
        Self::ORDER.into_iter().find(|h| h.name() == name)
    }
}

/// Shorter than this a pull has no direction.
const NO_LENGTH: f64 = 1e-9;

/// Half away from zero, and never a negative zero.
fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k + 0.0
}

/// The counter-clockwise angle of `p` about `origin`, in (-180, 180], to a
/// tenth of a degree; with `shift` to the nearest 45.
fn angle_to(origin: Point, p: Point, shift: bool) -> Option<f64> {
    let (dx, dy) = (p.0 - origin.0, origin.1 - p.1);
    if dx.hypot(dy) < NO_LENGTH {
        return None;
    }
    let mut a = dy.atan2(dx).to_degrees();
    if shift {
        a = round(a / 45.0, 0) * 45.0;
    }
    let a = round(a, 1);
    Some(if a == -180.0 { 180.0 } else { a })
}

/// The unit step at `angle`, on a page whose y grows downward.
fn toward(angle: f64) -> Point {
    let r = angle.to_radians();
    (r.cos(), -r.sin())
}

/// A percent of a radial, as the panel's fields are bounded.
fn percent(v: f64) -> f64 {
    round(v.clamp(1.0, 1000.0), 1)
}

fn fraction(at: f64, start: f64, side: f64) -> f64 {
    if side > 0.0 { round((at - start) / side, 4) } else { 0.5 }
}

/// `p`; with `shift` on the nearer of the two lines through `origin`.
fn held(origin: Point, p: Point, shift: bool) -> Point {
    if !shift {
        p
    } else if (p.0 - origin.0).abs() >= (p.1 - origin.1).abs() {
        (p.0, origin.1)
    } else {
        (origin.0, p.1)
    }
}

fn own_focus(g: &Gradient) -> bool {
    g.focus_x.is_some() || g.focus_y.is_some()
}

/// Half the longer side of the box, which a radial's `radius` is a percent of.
fn half_longer(bounds: Bounds) -> f64 {
    bounds.2.max(bounds.3) / 2.0
}

fn center(g: &Gradient, (x, y, w, h): Bounds) -> Point {
    (x + w * g.center_x, y + h * g.center_y)
}

fn focus(g: &Gradient, (x, y, w, h): Bounds) -> Point {
    (x + w * g.focus_x.unwrap_or(g.center_x), y + h * g.focus_y.unwrap_or(g.center_y))
}

/// Each handle's place; none for a freeform gradient.
pub fn handles(g: &Gradient, bounds: Bounds) -> Vec<(Handle, Point)> {
    let (x, y, w, h) = bounds;
    match g.gtype {
        GradientType::Linear => {
            let (mid, half) = ((x + w / 2.0, y + h / 2.0), w.hypot(h) / 2.0);
            let (ux, uy) = toward(g.angle);
            vec![(Handle::Start, (mid.0 - ux * half, mid.1 - uy * half)),
                 (Handle::End, (mid.0 + ux * half, mid.1 + uy * half))]
        }
        GradientType::Radial => {
            let c = center(g, bounds);
            let first = half_longer(bounds) * g.radius / 100.0;
            let second = first * g.aspect_ratio / 100.0;
            let (u, v) = (toward(g.angle), toward(g.angle + 90.0));
            let mut out = vec![(Handle::Center, c), (Handle::First, (c.0 + u.0 * first, c.1 + u.1 * first)),
                               (Handle::Second, (c.0 + v.0 * second, c.1 + v.1 * second))];
            if own_focus(g) {
                out.push((Handle::Focus, focus(g, bounds)));
            }
            out
        }
        GradientType::Freeform => Vec::new(),
    }
}

/// `g`, the gradient at the press, after a drag of `handle` from `press` to
/// `p`; none when nothing is to be written. A focus within `near` of the centre
/// goes back to it.
pub fn drag(g: &Gradient, bounds: Bounds, handle: Handle, press: Point, p: Point, shift: bool, near: f64) -> Option<Gradient> {
    if p == press {
        return None;
    }
    let (x, y, w, h) = bounds;
    let mut out = g.clone();
    match (&g.gtype, handle) {
        (GradientType::Linear, Handle::Start | Handle::End) => {
            let a = angle_to((x + w / 2.0, y + h / 2.0), p, shift)?;
            out.angle = match handle {
                Handle::Start if a > 0.0 => round(a - 180.0, 1),
                Handle::Start => round(a + 180.0, 1),
                _ => a,
            };
        }
        (GradientType::Radial, Handle::Center) => {
            let at = center(g, bounds);
            let to = held(at, (at.0 + p.0 - press.0, at.1 + p.1 - press.1), shift);
            (out.center_x, out.center_y) = (fraction(to.0, x, w), fraction(to.1, y, h));
            if own_focus(g) {
                let f = focus(g, bounds);
                out.focus_x = Some(fraction(f.0 + to.0 - at.0, x, w));
                out.focus_y = Some(fraction(f.1 + to.1 - at.1, y, h));
            }
        }
        (GradientType::Radial, Handle::Focus) => {
            let (at, c) = (focus(g, bounds), center(g, bounds));
            let to = held(at, (at.0 + p.0 - press.0, at.1 + p.1 - press.1), shift);
            let back = (to.0 - c.0).hypot(to.1 - c.1) <= near;
            out.focus_x = (!back).then(|| fraction(to.0, x, w));
            out.focus_y = (!back).then(|| fraction(to.1, y, h));
        }
        (GradientType::Radial, Handle::First) => {
            let c = center(g, bounds);
            let longer = half_longer(bounds);
            out.angle = angle_to(c, p, shift).filter(|_| longer > 0.0)?;
            out.radius = percent((p.0 - c.0).hypot(p.1 - c.1) / longer * 100.0);
        }
        (GradientType::Radial, Handle::Second) => {
            let c = center(g, bounds);
            let first = half_longer(bounds) * g.radius / 100.0;
            if first <= 0.0 {
                return None;
            }
            let v = toward(g.angle + 90.0);
            out.aspect_ratio = percent(((p.0 - c.0) * v.0 + (p.1 - c.1) * v.1).abs() / first * 100.0);
        }
        _ => return None,
    }
    Some(out)
}

/// `g` after a drag that began on no handle; none when nothing is to be
/// written.
pub fn anew(g: &Gradient, bounds: Bounds, press: Point, p: Point, shift: bool) -> Option<Gradient> {
    let (x, y, w, h) = bounds;
    let mut out = g.clone();
    out.angle = angle_to(press, p, shift)?;
    match g.gtype {
        GradientType::Linear => {}
        GradientType::Radial => {
            let longer = half_longer(bounds);
            if longer <= 0.0 {
                return None;
            }
            (out.center_x, out.center_y) = (fraction(press.0, x, w), fraction(press.1, y, h));
            (out.focus_x, out.focus_y) = (None, None);
            out.radius = percent((p.0 - press.0).hypot(p.1 - press.1) / longer * 100.0);
        }
        GradientType::Freeform => return None,
    }
    Some(out)
}

/// The handle under `p`, of `places` in the space that `reach` is measured in:
/// the nearest, and of two at one distance the first in [`Handle::ORDER`]. With
/// `alt` a press on the centre takes the focus that stands there.
pub fn hit(places: &[(Handle, Point)], p: Point, reach: f64, alt: bool) -> Option<Handle> {
    let mut best: Option<(Handle, f64)> = None;
    for h in Handle::ORDER {
        let Some((_, at)) = places.iter().find(|(name, _)| *name == h) else { continue };
        let d = (at.0 - p.0).hypot(at.1 - p.1);
        if best.map_or(d <= reach, |(_, b)| d < b) {
            best = Some((h, d));
        }
    }
    let (h, _) = best?;
    let bare = !places.iter().any(|(name, _)| *name == Handle::Focus);
    Some(if h == Handle::Center && alt && bare { Handle::Focus } else { h })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::test_json::parse_gradient;
    use serde_json::Value;

    fn corpus() -> Value {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/", "gradient_tool/handles.json");
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    fn cases(c: &Value, section: &str, least: usize) -> Vec<Value> {
        let all = c[section].as_array().unwrap().clone();
        assert!(all.len() >= least, "{section}: {} cases", all.len());
        all
    }

    fn point(v: &Value) -> Point {
        (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
    }

    fn bounds(v: &Value) -> Bounds {
        (v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap(), v[3].as_f64().unwrap())
    }

    /// The case's gradient with the fields that the case expects; none when it
    /// expects none.
    fn expected(case: &Value) -> Option<Gradient> {
        let fields = case["expected"].as_object().unwrap();
        let mut g = *parse_gradient(&case["gradient"]).unwrap();
        for (k, v) in fields {
            match k.as_str() {
                "angle" => g.angle = v.as_f64().unwrap(),
                "radius" => g.radius = v.as_f64().unwrap(),
                "aspect_ratio" => g.aspect_ratio = v.as_f64().unwrap(),
                "center_x" => g.center_x = v.as_f64().unwrap(),
                "center_y" => g.center_y = v.as_f64().unwrap(),
                "focus_x" => g.focus_x = v.as_f64(),
                "focus_y" => g.focus_y = v.as_f64(),
                other => panic!("{other}"),
            }
        }
        (!fields.is_empty()).then_some(g)
    }

    #[test]
    fn a_handle_stands_where_the_corpus_says() {
        for case in cases(&corpus(), "places", 11) {
            let got = handles(&parse_gradient(&case["gradient"]).unwrap(), bounds(&case["box"]));
            let want = case["expected"].as_object().unwrap();
            assert_eq!(got.len(), want.len(), "{}", case["name"]);
            for (h, at) in got {
                let to = point(&want[h.name()]);
                assert!((at.0 - to.0).hypot(at.1 - to.1) <= 1e-6, "{}: {} at {at:?}, not {to:?}", case["name"], h.name());
            }
        }
    }

    #[test]
    fn a_drag_writes_what_the_corpus_says() {
        let c = corpus();
        let near = c["near"].as_f64().unwrap();
        for case in cases(&c, "drags", 31) {
            let g = parse_gradient(&case["gradient"]).unwrap();
            let handle = Handle::named(case["handle"].as_str().unwrap()).unwrap();
            let got = drag(&g, bounds(&case["box"]), handle, point(&case["press"]), point(&case["pointer"]),
                           case["shift"].as_bool().unwrap(), near);
            assert_eq!(got, expected(&case), "{}", case["name"]);
        }
    }

    #[test]
    fn a_drag_on_no_handle_writes_what_the_corpus_says() {
        for case in cases(&corpus(), "anew", 6) {
            let g = parse_gradient(&case["gradient"]).unwrap();
            let got = anew(&g, bounds(&case["box"]), point(&case["press"]), point(&case["pointer"]), case["shift"].as_bool().unwrap());
            assert_eq!(got, expected(&case), "{}", case["name"]);
        }
    }

    #[test]
    fn a_press_takes_the_handle_the_corpus_says() {
        for case in cases(&corpus(), "hits", 10) {
            let places: Vec<_> = case["places"].as_object().unwrap().iter()
                .map(|(k, v)| (Handle::named(k).unwrap(), point(v))).collect();
            let got = hit(&places, point(&case["pointer"]), case["reach"].as_f64().unwrap(), case["alt"].as_bool().unwrap());
            assert_eq!(got.map(Handle::name), case["expected"].as_str(), "{}", case["name"]);
        }
    }
}
