//! The colour that a fill has at a point, worked out from the pages
//! (specification/CANVAS.md, *Gradients*; STROKES.md, *Gradients on a part of an
//! element*), without jas's own painting.

use jas_dioxus::geometry::element::{Element, Fill, Gradient, GradientStop, GradientType, SpreadMethod};

type Point = (f64, f64);
/// Red, green, blue and opacity, each from 0 to 1.
pub type Rgba = [f64; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Colour {
    /// There is no fill.
    Nothing,
    Is(Rgba),
    /// This page does not say it: a freeform gradient, a focus outside its oval,
    /// midpoints that are not in the middle.
    Unknown,
}

impl Colour {
    pub fn opaque(&self) -> Colour {
        match self {
            Colour::Is([r, g, b, _]) => Colour::Is([*r, *g, *b, 1.0]),
            other => *other,
        }
    }

    /// The ends of a gradient are rounded to a 255th, and so may each side be.
    pub fn is_near(&self, other: &Colour) -> bool {
        const NEAR: f64 = 2.5 / 255.0;
        match (self, other) {
            (Colour::Unknown, _) | (_, Colour::Unknown) => true,
            (Colour::Is(a), Colour::Is(b)) => a.iter().zip(b).all(|(x, y)| (x - y).abs() <= NEAR),
            _ => self == other,
        }
    }
}

/// The fill of a leaf at a point in the leaf's own coordinates.
pub fn fill_at(leaf: &Element, p: Point) -> Colour {
    let (fill, gradient) = match leaf {
        Element::Rect(e) => (&e.fill, &e.fill_gradient),
        Element::Ellipse(e) => (&e.fill, &e.fill_gradient),
        Element::Polygon(e) => (&e.fill, &e.fill_gradient),
        Element::Polyline(e) => (&e.fill, &e.fill_gradient),
        Element::Path(e) => (&e.fill, &e.fill_gradient),
        _ => return Colour::Unknown,
    };
    match gradient {
        Some(g) => {
            // On a path the gradient lies over the painted box.
            let (x, y, w, h) = if matches!(leaf, Element::Path(_)) { leaf.bounds() } else { leaf.geometric_bounds() };
            let opacity = fill.map_or(1.0, |f: Fill| f.opacity);
            match gradient_at(g, [x, y, w, h], p) {
                Colour::Is([r, g, b, a]) => Colour::Is([r, g, b, a * opacity]),
                other => other,
            }
        }
        None => fill.map_or(Colour::Nothing, |f| {
            let (r, g, b, a) = f.color.to_rgba();
            Colour::Is([r, g, b, a * f.opacity])
        }),
    }
}

fn gradient_at(g: &Gradient, [x, y, w, h]: [f64; 4], p: Point) -> Colour {
    let plain = g.stops.len() >= 2
        && g.stops.iter().all(|s| s.midpoint_to_next == 50.0)
        && g.stops.windows(2).all(|s| s[0].location <= s[1].location);
    if !plain || w.max(h) <= 0.0 {
        return Colour::Unknown;
    }
    let angle = g.angle.to_radians();
    let (first, last) = (g.stops[0].location, g.stops[g.stops.len() - 1].location);
    let place = match g.gtype {
        GradientType::Linear => {
            let half = w.hypot(h) / 2.0;
            let along = (p.0 - x - w / 2.0) * angle.cos() - (p.1 - y - h / 2.0) * angle.sin();
            Some(50.0 * (along / half + 1.0))
        }
        GradientType::Radial => {
            let radius = g.radius / 100.0 * w.max(h) / 2.0;
            let ratio = g.aspect_ratio / 100.0;
            // Where the oval is a circle of radius 1 about 0, 0.
            let level = |q: Point| {
                let (dx, dy) = (q.0 - x - w * g.center_x, q.1 - y - h * g.center_y);
                let (u, v) = (dx * angle.cos() - dy * angle.sin(), dx * angle.sin() + dy * angle.cos());
                (u / radius, v / radius / ratio)
            };
            let focus = level((x + w * g.focus_x.unwrap_or(g.center_x), y + h * g.focus_y.unwrap_or(g.center_y)));
            radial_place(level(p), focus).map(|t| t * 100.0)
        }
        _ => None,
    };
    let Some(place) = place.filter(|t| t.is_finite()) else { return Colour::Unknown };
    // One length is from the first stop to the last; a radial's from its focus.
    let begin = if g.gtype == GradientType::Linear { first } else { 0.0 };
    let length = last - begin;
    let place = match g.spread_method {
        SpreadMethod::Pad => place,
        _ if length <= 0.0 => return Colour::Unknown,
        SpreadMethod::Repeat => begin + (place - begin).rem_euclid(length),
        SpreadMethod::Reflect => {
            let t = (place - begin).rem_euclid(2.0 * length);
            begin + if t > length { 2.0 * length - t } else { t }
        }
    };
    Colour::Is(between_stops(&g.stops, place))
}

/// How far out `p` lies: on the circle that is `t` times the whole one and
/// whose middle has gone from the focus towards 0, 0 by `t`.
fn radial_place(p: Point, focus: Point) -> Option<f64> {
    if focus.0.hypot(focus.1) > 0.999 {
        return None;
    }
    // |p − focus·(1 − t)| = t
    let d = (p.0 - focus.0, p.1 - focus.1);
    let a = 1.0 - focus.0 * focus.0 - focus.1 * focus.1;
    let b = d.0 * focus.0 + d.1 * focus.1;
    let c = d.0 * d.0 + d.1 * d.1;
    Some((b + (b * b + a * c).sqrt()) / a)
}

fn between_stops(stops: &[GradientStop], place: f64) -> Rgba {
    let of = |s: &GradientStop| {
        let (r, g, b, a) = s.color.to_rgba();
        [r, g, b, a * s.opacity / 100.0]
    };
    let after = stops.iter().position(|s| s.location > place);
    match after {
        Some(0) => of(&stops[0]),
        None => of(&stops[stops.len() - 1]),
        Some(i) => {
            let (from, to) = (&stops[i - 1], &stops[i]);
            let t = (place - from.location) / (to.location - from.location);
            let (a, b) = (of(from), of(to));
            [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
        }
    }
}
