//! The Brushes panel's `brush_preview` thumbnail (BRUSHES.md §Panel body): the
//! brush applied to one short demo stroke, for every kind of brush.
//!
//! The law is `test_fixtures/brush_preview/previews.json`, generated from the
//! reference's own brush algorithms; Swift's `brushPreview` draws the same
//! cases. The box is the small tile less its border, so a small tile shows a nib
//! at its true size, and the larger tiles scale the drawing.
//!
//! One copy, two readers here: the web renderer wraps [`preview_svg`] in its
//! `<svg>` element, and `panel_plan` sends the same markup in the entry's
//! `display` map. Paint is `currentColor`, never a CSS variable, because the
//! shell has no stylesheet: each reader sets the colour it draws in.

use serde_json::Value;

use crate::algorithms::brush_json::{art_from_json, bristle_from_json, calligraphic_from_json, pattern_from_json};
use crate::geometry::element::PathCommand;

/// The coordinate box every preview is drawn in: the small tile, 48 x 16, less
/// its 1 point border.
pub const VIEWBOX: &str = "0 0 46 14";

/// The stroke every tile shows its brush on.
const DEMO: [PathCommand; 2] = [
    PathCommand::MoveTo { x: 6.0, y: 9.0 },
    PathCommand::CurveTo { x1: 18.0, y1: 0.0, x2: 28.0, y2: 14.0, x: 40.0, y: 5.0 },
];

/// An art brush's ribbon, a pattern brush's, and a bristle brush's stroke
/// weight; and the widest a nib or a bristle brush is drawn.
const ART_HEIGHT: f64 = 9.0;
const PATTERN_HEIGHT: f64 = 7.0;
const BRISTLE_WEIGHT: f64 = 3.0;
const WIDEST: f64 = 10.0;

type Points = Vec<(f64, f64)>;

/// A tile's drawing: filled `polygons`, or `lines` stroked at one width and
/// one opacity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    pub polygons: Vec<Points>,
    pub lines: Vec<Points>,
    pub line_width: f64,
    pub opacity: f64,
}

/// What a tile draws for `brush` in [`VIEWBOX`], or `None` for a brush with no
/// drawing (the tile stays empty).
pub fn preview(brush: &Value) -> Option<Preview> {
    let filled = |polygons: Vec<Points>| Preview {
        polygons: polygons.into_iter().filter(|p| p.len() >= 3).collect(), ..Preview::default()
    };
    match brush.get("type").and_then(Value::as_str)? {
        "calligraphic" => {
            let mut nib = calligraphic_from_json(brush)?;
            nib.size = nib.size.clamp(1.0, WIDEST);
            Some(filled(vec![crate::algorithms::calligraphic_outline::calligraphic_outline(&DEMO, &nib)]))
        }
        "art" => {
            // A fixed ribbon height, whatever the brush's own scale.
            let mut art = art_from_json(brush, ART_HEIGHT)?;
            art.scale = 100.0;
            Some(filled(crate::algorithms::art_along_path::art_along_path(&DEMO, &art)))
        }
        "pattern" => {
            let mut pat = pattern_from_json(brush, PATTERN_HEIGHT)?;
            pat.scale = 100.0;
            Some(filled(crate::algorithms::pattern_along_path::pattern_along_path(&DEMO, &pat)))
        }
        "bristle" => {
            let mut br = bristle_from_json(brush, BRISTLE_WEIGHT)?;
            br.size = (br.size * BRISTLE_WEIGHT).clamp(1.0, WIDEST) / BRISTLE_WEIGHT;
            Some(Preview {
                lines: crate::algorithms::bristle_stroke::bristle_stroke(&DEMO, &br),
                line_width: br.line_width(), opacity: br.alpha(), ..Preview::default()
            })
        }
        _ => None,
    }
}

/// The SVG elements (no enclosing `<svg>`) that draw `brush` in [`VIEWBOX`],
/// or `None` for a brush with no drawing.
pub fn preview_svg(brush: &Value) -> Option<String> {
    let points = |pts: &Points| pts.iter()
        .map(|(x, y)| format!("{:.2},{:.2}", x, y))
        .collect::<Vec<_>>()
        .join(" ");
    let p = preview(brush)?;
    let filled = p.polygons.iter()
        .map(|q| format!(r#"<polygon points="{}" fill="currentColor"/>"#, points(q)));
    // Bristle lines overlap and build up, each at the brush's own opacity.
    let stroked = p.lines.iter().map(|l| format!(
        r#"<polyline points="{}" fill="none" stroke="currentColor" stroke-width="{}" stroke-opacity="{}" stroke-linecap="round"/>"#,
        points(l), p.line_width, p.opacity));
    Some(filled.chain(stroked).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn corpus() -> Value {
        serde_json::from_str(include_str!(concat!("../../test_fixtures/", "brush_preview/previews.json"))).expect("previews.json")
    }

    fn near(got: &[Points], want: &Value) -> bool {
        let want = want.as_array().expect("a list");
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| {
            let w = w.as_array().expect("points");
            g.len() == w.len() && g.iter().zip(w).all(|(p, q)| {
                (p.0 - q[0].as_f64().unwrap()).abs() < 0.011 && (p.1 - q[1].as_f64().unwrap()).abs() < 0.011
            })
        })
    }

    /// Every case of the shared corpus, whose expected drawings the reference's
    /// own algorithms made.
    #[test]
    fn the_shared_previews() {
        let c = corpus();
        let b = &c["box"];
        assert_eq!(VIEWBOX, format!("0 0 {} {}", b[0], b[1]));
        let cases = c["cases"].as_array().expect("cases");
        assert!(cases.len() >= 23, "{} cases", cases.len());
        for case in cases {
            let (name, want) = (&case["name"], &case["expected"]);
            let got = preview(&case["brush"]);
            if want.is_null() {
                assert_eq!(got, None, "{name}");
                assert_eq!(preview_svg(&case["brush"]), None, "{name}");
                continue;
            }
            let got = got.unwrap_or_else(|| panic!("{name}: no drawing"));
            assert!(near(&got.polygons, &want["polygons"]), "{name}: polygons {:?}", got.polygons);
            assert!(near(&got.lines, &want["lines"]), "{name}: lines {:?}", got.lines);
            if !got.lines.is_empty() {
                assert!((got.line_width - want["line_width"].as_f64().unwrap()).abs() < 1e-3, "{name}: {}", got.line_width);
                assert!((got.opacity - want["opacity"].as_f64().unwrap()).abs() < 1e-3, "{name}: {}", got.opacity);
            }
        }
    }

    /// The markup: one element a shape, each point of it, in `currentColor` (a
    /// CSS variable reaches no native shell).
    #[test]
    fn the_markup_draws_every_shape_in_the_current_colour() {
        for case in corpus()["cases"].as_array().expect("cases") {
            let Some(p) = preview(&case["brush"]) else { continue };
            let svg = preview_svg(&case["brush"]).expect("markup");
            let name = &case["name"];
            assert_eq!(svg.matches("<polygon ").count(), p.polygons.len(), "{name}");
            assert_eq!(svg.matches("<polyline ").count(), p.lines.len(), "{name}");
            assert_eq!(svg.matches("currentColor").count(), p.polygons.len() + p.lines.len(), "{name}");
            assert!(!svg.contains("var("), "{name}: {svg}");
            let points: usize = p.polygons.iter().chain(&p.lines).map(Vec::len).sum();
            assert_eq!(svg.matches(',').count(), points, "{name}: a point lost");
        }
        let bristle = preview_svg(&json!({"type": "bristle", "size": 3.0, "density": 50.0, "thickness": 40.0, "opacity": 35.0})).unwrap();
        assert!(bristle.contains(r#"stroke-width="0.9" stroke-opacity="0.35""#), "{bristle}");
    }
}
