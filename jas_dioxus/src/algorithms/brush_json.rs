//! The brush libraries a paint draws with, and the readers of one brush
//! (BRUSHES.md §Brush libraries): a library entry into the parameters its stroke
//! algorithm takes.

use super::art_along_path::ArtBrush;
use super::bristle_stroke::BristleBrush;
use super::calligraphic_outline::CalligraphicBrush;
use super::pattern_along_path::PatternBrush;

thread_local! {
    /// The libraries of the paint in hand, by id. A path names its brush as
    /// `<library>/<brush>`; threading the libraries through every drawing call
    /// would put them in signatures that have no other use for them.
    static INSTALLED: std::cell::RefCell<serde_json::Value> = const { std::cell::RefCell::new(serde_json::Value::Null) };
}

/// Puts the libraries that were installed before back, when it is dropped.
pub struct BrushLibsGuard {
    prior: serde_json::Value,
}

impl Drop for BrushLibsGuard {
    fn drop(&mut self) {
        let prior = std::mem::take(&mut self.prior);
        INSTALLED.with(|c| *c.borrow_mut() = prior);
    }
}

/// Install `libs` (the store's `data.brush_libraries`) for the paints that follow.
pub fn register_brush_libraries(libs: serde_json::Value) -> BrushLibsGuard {
    BrushLibsGuard { prior: INSTALLED.with(|c| c.replace(libs)) }
}

/// The installed brush `slug` (`<library>/<brush>`) names. None where there is
/// none, and then the plain stroke is drawn (BRUSHES.md §Selection model).
pub(crate) fn lookup_brush(slug: &str) -> Option<serde_json::Value> {
    INSTALLED.with(|c| brush_in(&c.borrow(), slug).cloned())
}

/// The brush `slug` (`<library>/<brush>`) names in `libs`.
fn brush_in<'a>(libs: &'a serde_json::Value, slug: &str) -> Option<&'a serde_json::Value> {
    let (library, brush) = slug.split_once('/')?;
    libs.get(library)?.get("brushes")?.as_array()?.iter()
        .find(|b| b.get("slug").and_then(|v| v.as_str()) == Some(brush))
}

/// Whether the brush `slug` of `libs`, with `overrides` laid over it, draws a
/// stroke itself: it is found, and is of a type a stroke is drawn with and has
/// what that type needs. Otherwise the plain stroke is drawn (STROKES.md,
/// *Brushes*).
pub(crate) fn brush_draws(libs: &serde_json::Value, slug: &str, overrides: Option<&str>) -> bool {
    brush_in(libs, slug).is_some_and(|master| {
        let brush = effective_brush(master, overrides);
        calligraphic_from_json(&brush).is_some()
            || art_from_json(&brush, 1.0).is_some()
            || pattern_from_json(&brush, 1.0).is_some()
            || bristle_from_json(&brush, 1.0).is_some()
    })
}

/// A calligraphic brush's angle, roundness and size.
pub(crate) fn calligraphic_from_json(brush: &serde_json::Value) -> Option<CalligraphicBrush> {
    let num = |key: &str, or: f64| brush.get(key).and_then(|v| v.as_f64()).unwrap_or(or);
    (brush.get("type").and_then(|v| v.as_str()) == Some("calligraphic")).then(|| CalligraphicBrush {
        angle: num("angle", 0.0), roundness: num("roundness", 100.0), size: num("size", 5.0),
    })
}

/// Build a `BristleBrush` from the library JSON. Shared with the
/// Brushes-panel `brush_preview` thumbnail.
pub(crate) fn bristle_from_json(brush: &serde_json::Value, stroke_weight: f64) -> Option<BristleBrush> {
    if brush.get("type").and_then(|v| v.as_str()) != Some("bristle") {
        return None;
    }
    Some(BristleBrush {
        size: brush.get("size").and_then(|v| v.as_f64()).unwrap_or(3.0),
        density: brush.get("density").and_then(|v| v.as_f64()).unwrap_or(50.0),
        thickness: brush.get("thickness").and_then(|v| v.as_f64()).unwrap_or(30.0),
        opacity: brush.get("opacity").and_then(|v| v.as_f64()).unwrap_or(30.0),
        stroke_weight,
    })
}

/// Parse a `{ width, height, polygons: [[[x,y],...],...] }` object into a
/// (width, height, polygons) tuple. Shared by the art / pattern parsers.
pub(crate) fn parse_inline_artwork(
    aw: &serde_json::Value,
) -> Option<(f64, f64, Vec<Vec<(f64, f64)>>)> {
    let width = aw.get("width").and_then(|v| v.as_f64())?;
    let height = aw.get("height").and_then(|v| v.as_f64())?;
    let polys = aw.get("polygons").and_then(|v| v.as_array())?;
    let polygons: Vec<Vec<(f64, f64)>> = polys
        .iter()
        .filter_map(|p| {
            p.as_array().map(|pts| {
                pts.iter()
                    .filter_map(|pt| {
                        let a = pt.as_array()?;
                        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
                    })
                    .collect()
            })
        })
        .collect();
    Some((width, height, polygons))
}

/// Build a `PatternBrush` from the library JSON. Side tile stored inline as
/// `tiles: { side: { width, height, polygons } }` (Phase 1: side only).
/// Shared with the Brushes-panel `brush_preview` thumbnail.
pub(crate) fn pattern_from_json(brush: &serde_json::Value, stroke_weight: f64) -> Option<PatternBrush> {
    if brush.get("type").and_then(|v| v.as_str()) != Some("pattern") {
        return None;
    }
    let side = brush.get("tiles")?.get("side")?;
    let (width, height, polygons) = parse_inline_artwork(side)?;
    Some(PatternBrush {
        tile_width: width,
        tile_height: height,
        side: polygons,
        scale: brush.get("scale").and_then(|v| v.as_f64()).unwrap_or(100.0),
        spacing: brush.get("spacing").and_then(|v| v.as_f64()).unwrap_or(0.0),
        flip_across: brush.get("flip_across").and_then(|v| v.as_bool()).unwrap_or(false),
        flip_along: brush.get("flip_along").and_then(|v| v.as_bool()).unwrap_or(false),
        stroke_weight,
    })
}

/// Build an `ArtBrush` from the library JSON. Artwork is stored inline as
/// `artwork: { width, height, polygons: [[[x,y], ...], ...] }` (BRUSHES.md
/// §Brush libraries; inline polygon form for Phase 1). Shared with the
/// Brushes-panel `brush_preview` thumbnail.
pub(crate) fn art_from_json(brush: &serde_json::Value, stroke_weight: f64) -> Option<ArtBrush> {
    if brush.get("type").and_then(|v| v.as_str()) != Some("art") {
        return None;
    }
    let aw = brush.get("artwork")?;
    let width = aw.get("width").and_then(|v| v.as_f64())?;
    let height = aw.get("height").and_then(|v| v.as_f64())?;
    let polys = aw.get("polygons").and_then(|v| v.as_array())?;
    let artwork: Vec<Vec<(f64, f64)>> = polys
        .iter()
        .filter_map(|p| {
            p.as_array().map(|pts| {
                pts.iter()
                    .filter_map(|pt| {
                        let a = pt.as_array()?;
                        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
                    })
                    .collect()
            })
        })
        .collect();
    Some(ArtBrush {
        artwork_width: width,
        artwork_height: height,
        artwork,
        scale: brush.get("scale").and_then(|v| v.as_f64()).unwrap_or(100.0),
        flip_across: brush.get("flip_across").and_then(|v| v.as_bool()).unwrap_or(false),
        flip_along: brush.get("flip_along").and_then(|v| v.as_bool()).unwrap_or(false),
        stroke_weight,
    })
}

/// The brush a canvas draws a brushed path with (row 410): the master library
/// brush, with the element's `stroke_brush_overrides` laid over it.
///
/// `workspace/state.yaml`: the overrides are "a partial dict layered over the
/// master library brush at render time". THE LAW, pinned for every active port
/// by `test_fixtures/brush_overrides/effective_brush.json`: parse `overrides`
/// as JSON; when it is an OBJECT, each of its keys replaces (or adds) the
/// master's key, SHALLOW (an object value replaces the master's object whole);
/// when it is absent, empty, unparseable or any other JSON value, the result
/// is the master. The master is never modified.
pub(crate) fn effective_brush(
    master: &serde_json::Value,
    overrides: Option<&str>,
) -> serde_json::Value {
    let Some(raw) = overrides.filter(|s| !s.is_empty()) else {
        return master.clone();
    };
    let Ok(serde_json::Value::Object(obj)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return master.clone();
    };
    let mut out = master.clone();
    if let Some(map) = out.as_object_mut() {
        for (key, value) in obj {
            map.insert(key, value);
        }
    }
    out
}

/// How far perpendicular to a path's spine the brush `slug` (with `overrides`
/// and `stroke_weight`) can paint, for `painted_box`.
/// - `None`: `slug` is not in the installed libraries (box unknown).
/// - `Some(Some(reach))`: a brush type this renderer draws; no pixel reaches
///   further than `reach` from the path geometry.
/// - `Some(None)`: a brush type that falls back to the plain stroke.
pub(crate) fn brush_stroke_reach(
    slug: &str,
    overrides: Option<&str>,
    stroke_weight: f64,
) -> Option<Option<f64>> {
    let master = lookup_brush(slug)?;
    let brush = effective_brush(&master, overrides);
    if let Some(b) = calligraphic_from_json(&brush) {
        return Some(Some(b.size.abs() * (b.roundness.abs() / 100.0).max(1.0) / 2.0));
    }
    if let Some(b) = art_from_json(&brush, stroke_weight) {
        let h_out = ((b.scale / 100.0) * b.stroke_weight).abs();
        let max_rel = if b.artwork_height > 0.0 {
            b.artwork.iter().flatten()
                .map(|&(_, ay)| ((ay - b.artwork_height / 2.0) / b.artwork_height).abs())
                .fold(0.0_f64, f64::max)
        } else {
            0.0
        };
        return Some(Some(max_rel * h_out));
    }
    if let Some(b) = pattern_from_json(&brush, stroke_weight) {
        let ribbon = ((b.scale / 100.0) * b.stroke_weight).abs();
        let max_rel = if b.tile_height > 0.0 {
            b.side.iter().flatten()
                .map(|&(_, ay)| ((ay - b.tile_height / 2.0) / b.tile_height).abs())
                .fold(0.0_f64, f64::max)
        } else {
            0.0
        };
        return Some(Some(max_rel * ribbon));
    }
    if let Some(b) = bristle_from_json(&brush, stroke_weight) {
        let bw = (b.size * b.stroke_weight).abs();
        // Each bristle polyline is offset by at most bw/2 and stroked at
        // line_width() with miter joins (default miter limit 10).
        return Some(Some(bw / 2.0 + b.line_width() * 10.0));
    }
    Some(None)
}
