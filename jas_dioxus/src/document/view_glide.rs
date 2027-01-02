//! A step of the view that glides (EFFECTS.md, *Changing the view*): the way
//! from the view that is shown to the one the step leads to. Twin of Swift's
//! `ViewGlide.swift`.

/// Zoom and offsets, as the model holds them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}

/// How long a step glides, in milliseconds.
pub(crate) const GLIDE_MS: f64 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    pub from: View,
    pub to: View,
    /// The time of its first frame; none until there was one.
    pub begun: Option<f64>,
}

/// The view at the part `t` of the way, 0 to 1. It starts fast and ends slowly;
/// the zoom grows by the same factor in the same way, and the offsets go with
/// it in a straight line, so the point that both views show at the same place
/// stays there all the way.
pub fn on_the_way(from: View, to: View, t: f64) -> View {
    if t >= 1.0 {
        return to;
    }
    let p = 1.0 - (1.0 - t.max(0.0)).powi(3);
    let zoom = from.zoom * (to.zoom / from.zoom).powf(p);
    let q = if (to.zoom / from.zoom - 1.0).abs() < 1e-6 { p } else { (zoom - from.zoom) / (to.zoom - from.zoom) };
    View { zoom, x: from.x + (to.x - from.x) * q, y: from.y + (to.y - from.y) * q }
}
