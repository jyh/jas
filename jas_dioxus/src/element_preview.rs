//! The Layers row's `element_preview` thumbnail (SCHEMA.md `element_preview`,
//! STATUS-jas row 52), as a complete, self-declaring SVG document.
//!
//! One copy, three readers: the web's Layers tree (`renderer::tree_preview_svg`),
//! the panel plan a native shell draws ([`attach_to_plan`], called by
//! `ffi::jas_panel_plan`), and, by the same rule, the Mac's `buildPreviewSvg`
//! (`LayersThumbnailBoxTests` is its twin). This module is NOT gated, because
//! `interpreter::renderer` is web-only and the FFI build could not reach a
//! thumbnail living there.

use crate::document::document::Document;
use crate::geometry::element::Element;
use serde_json::Value;

/// Build a fitted-viewBox SVG thumbnail for a single element.
/// Returns an empty string for zero-extent or degenerate bounds.
pub fn preview_svg(elem: &Element) -> String {
    // Where the element is DRAWN: the body carries its own `transform`, so
    // the stored box alone frames a turned shape's unturned place (row 521).
    let (x, y, w, h) = crate::geometry::element::box_in_parent(elem, elem.bounds());
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return String::new();
    }
    // element_svg() applies a pt → px scale (96/72 ≈ 1.333) to every
    // coordinate, since its primary callers export to standard SVG
    // files. The viewBox needs the same scale so the inner geometry
    // sits inside the declared box — otherwise content extends 1.333×
    // past the right/bottom and the SVG viewport clips it to the
    // upper-left of the thumbnail container.
    const PT_TO_PX: f64 = 96.0 / 72.0;
    let (x, y, w, h) = (x * PT_TO_PX, y * PT_TO_PX, w * PT_TO_PX, h * PT_TO_PX);
    let pad = (w.max(h) * 0.02).max(0.5);
    let vb = format!("{} {} {} {}", x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad);
    let inner = body_with_defs(elem);
    format!(
        // DECLARES xmlns:inkscape, because `element_svg` emits
        // `inkscape:label` for any element that HAS a name. Without it every
        // named element's row thumbnail is XML with an undeclared namespace
        // prefix -- which a strict parser rejects outright, and which this
        // codebase already learned once for the `jas:` prefix (see the
        // xmlns:jas assertion in CrossLanguageTests). It surfaced the day
        // renaming became easy in both ports: the thumbnails only carry a
        // label once elements have names.
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox="{vb}" preserveAspectRatio="xMidYMid meet" style="display:block;width:100%;height:100%;">{inner}</svg>"#
    )
}


/// The thumbnail's body with the gradients it paints with, in a `<defs>`
/// (flask STATUS-flask §911: without them a gradient fill drew blank). Each
/// gradient id is renamed `jt<FNV-1a of its own markup>-<n>`: the web inlines
/// every row into one page, where ids are global, and an id derived from the
/// gradient itself makes two thumbnails collide only when they define the same
/// gradient, which is harmless. Twin of Swift's `thumbnailBodyWithDefs`.
fn body_with_defs(elem: &Element) -> String {
    let (mut body, defs0) = crate::geometry::svg::element_svg_with_defs(elem, "");
    if defs0.is_empty() {
        return body;
    }
    let mut defs = String::new();
    for (i, d) in defs0.iter().enumerate() {
        let mut h: u32 = 0x811c9dc5;
        for b in d.bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
        let old = format!("jas-g{}", i + 1);
        let new = format!("jt{:x}-{}", h, i + 1);
        defs.push_str(&d.replace(&format!("id=\"{old}\""), &format!("id=\"{new}\"")));
        body = body.replace(&format!("url(#{old})"), &format!("url(#{new})"));
    }
    format!("<defs>{defs}</defs>{body}")
}

/// The element path a plan leaf's `bind.element_path` names. A bind value
/// reaches the plan as a canonical STRING (`bind_values`: a list is `[0,1]`),
/// so the path is read back from its digit runs; `None` for an empty or
/// unreadable path.
#[allow(dead_code)] // Read only by attach_to_plan (below).
fn path_of(v: &Value) -> Option<Vec<usize>> {
    let s = v.as_str()?;
    let mut out = Vec::new();
    let mut cur: Option<usize> = None;
    for c in s.chars() {
        if let Some(d) = c.to_digit(10) {
            cur = Some(cur.unwrap_or(0) * 10 + d as usize);
        } else if let Some(n) = cur.take() {
            out.push(n);
        }
    }
    if let Some(n) = cur {
        out.push(n);
    }
    (!out.is_empty()).then_some(out)
}

/// Put each `element_preview` leaf's thumbnail into its `display` map as
/// `thumbnail.svg` (a complete SVG document, namespaces declared), for every
/// leaf whose `bind.element_path` names an element of `doc`. A leaf whose path
/// names nothing, or whose element has no extent, gets no key and draws its
/// blank square, as the spec says an empty container does. Every other leaf is
/// left untouched.
#[allow(dead_code)] // Called by ffi::jas_panel_plan; the web-only and bin builds do not compile ffi.
pub fn attach_to_plan(plan: &mut Value, doc: &Document) {
    let Some(leaves) = plan.get_mut("leaves").and_then(Value::as_array_mut) else { return };
    for leaf in leaves {
        if leaf.get("type").and_then(Value::as_str) != Some("element_preview") {
            continue;
        }
        let Some(path) = leaf.get("values").and_then(|v| v.get("bind.element_path")).and_then(path_of) else {
            continue;
        };
        let Some(elem) = doc.get_element(&path) else { continue };
        let svg = preview_svg(elem);
        if svg.is_empty() {
            continue;
        }
        if !leaf.get("display").is_some_and(Value::is_object) {
            leaf["display"] = Value::Object(serde_json::Map::new());
        }
        leaf["display"]["thumbnail.svg"] = Value::String(svg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graded(rgb: (f64, f64, f64)) -> Element {
        use crate::geometry::element::{Color, CommonProps, Gradient, RectElem};
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: Some(Box::new(Gradient::seed(Some(Color::rgb(rgb.0, rgb.1, rgb.2))))),
            stroke_gradient: None,
        })
    }

    fn between<'a>(s: &'a str, open: &str, close: char) -> Vec<&'a str> {
        s.match_indices(open).filter_map(|(i, _)| {
            let from = i + open.len();
            s[from..].find(close).map(|j| &s[from..from + j])
        }).collect()
    }

    /// flask STATUS-flask §911: a gradient fill's thumbnail drew blank, because
    /// the bare serializer writes no `<linearGradient>` outside an export.
    /// Every `url(#id)` it paints with is defined in the same document. Twin
    /// of the Mac's `aGradientThumbnailDefinesTheGradientItPaints`.
    #[test]
    fn a_gradient_thumbnail_defines_the_gradient_it_paints() {
        let svg = preview_svg(&graded((1.0, 0.0, 0.0)));
        assert!(svg.contains("<linearGradient"), "the gradient is defined: {svg}");
        let refs = between(&svg, "url(#", ')');
        assert!(!refs.is_empty(), "the fill points at a gradient: {svg}");
        for id in refs {
            assert!(svg.contains(&format!("id=\"{id}\"")), "url(#{id}) is defined here: {svg}");
        }
    }

    /// Two thumbnails with DIFFERENT gradients do not share an id (the web
    /// inlines every row into one page). Twin of the Mac's
    /// `differentGradientsGetDifferentThumbnailIds`.
    #[test]
    fn different_gradients_get_different_thumbnail_ids() {
        let a = preview_svg(&graded((1.0, 0.0, 0.0)));
        let b = preview_svg(&graded((0.0, 1.0, 0.0)));
        let ids = |s: &str| -> Vec<String> {
            between(s, "Gradient id=\"", '"').into_iter().map(str::to_string).collect()
        };
        let (ia, ib) = (ids(&a), ids(&b));
        assert!(!ia.is_empty() && !ib.is_empty(), "both define a gradient: {a} / {b}");
        assert!(ia.iter().all(|x| !ib.contains(x)), "{ia:?} vs {ib:?}");
    }

    #[test]
    fn path_of_reads_the_canonical_list_string() {
        assert_eq!(path_of(&Value::String("[0,1]".into())), Some(vec![0, 1]));
        assert_eq!(path_of(&Value::String("[12, 3]".into())), Some(vec![12, 3]));
        assert_eq!(path_of(&Value::String("[]".into())), None);
        assert_eq!(path_of(&Value::Null), None);
    }

    /// A turned shape's thumbnail frames it where it is DRAWN (row 521): the
    /// body carries the element's own `transform`, so a viewBox taken from the
    /// stored box frames the shape's unturned place. A 100 by 10 bar turned
    /// 90 degrees about the origin is drawn over x -10..0 and y 0..100 (pt),
    /// and the stored box (0, 0, 100, 10) holds none of it but the corner.
    /// Both sides are read from the emitted SVG's viewBox. Twin of the Mac's
    /// `aTurnedShapesThumbnailFramesItWhereItIsDrawn`.
    #[test]
    fn a_turned_shapes_thumbnail_frames_it_where_it_is_drawn() {
        use crate::geometry::element::{CommonProps, RectElem, Transform};
        let bar = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps { transform: Some(Transform::rotate(90.0)), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        let svg = preview_svg(&bar);
        let vb: Vec<f64> = between(&svg, "viewBox=\"", '"')[0]
            .split(' ')
            .map(|v| v.parse().unwrap())
            .collect();
        let px = 96.0 / 72.0;
        for (x, y) in [(-10.0, 0.0), (0.0, 0.0), (0.0, 100.0), (-10.0, 100.0)] {
            let (x, y) = (x * px, y * px);
            assert!(
                vb[0] <= x + 1e-9 && x <= vb[0] + vb[2] + 1e-9 && vb[1] <= y + 1e-9 && y <= vb[1] + vb[3] + 1e-9,
                "the drawn corner ({x}, {y}) px is outside viewBox {vb:?}: {svg}"
            );
        }
    }

    /// This module's own lane-independent arm (the renderer's thumbnail arms
    /// run only in web builds): the document declares both prefixes and fits
    /// a px-scaled box.
    #[test]
    fn preview_svg_is_a_self_declaring_document() {
        use crate::geometry::element::{CommonProps, RectElem};
        let rect = Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 30.0, height: 30.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let svg = preview_svg(&rect);
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""), "{svg}");
        assert!(svg.contains("xmlns:inkscape=") && svg.contains("xmlns:jas="), "{svg}");
        assert!(svg.contains("<rect"), "{svg}");
    }
}
