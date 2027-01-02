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


/// The Symbols panel's picture of the master `id` (PANELS.md, *The Symbols
/// panel*): [`preview_svg`] of the master as an instance shows it, never
/// hidden, with every instance inside it drawn as what it refers to. Empty for
/// no such master and for one without extent. Twin of Swift's
/// `symbolPictureElement`.
pub fn symbol_preview_svg(doc: &Document, id: &str) -> String {
    use crate::geometry::element::CommonProps;
    use crate::geometry::live::{ElementRef, ReferenceElem};
    let resolver = crate::document::id_index::DocResolver::new(doc);
    if !doc.symbols.iter().any(|m| m.common().id.as_deref() == Some(id)) {
        return String::new();
    }
    ReferenceElem::new(ElementRef(id.to_string()), CommonProps::default()).drawn(&resolver)
        .map_or_else(String::new, |master| preview_svg(&instances_drawn(&master, &resolver, &mut vec![id.to_string()], &mut PICTURE_PARTS.clone())))
}

/// After so many parts a picture shows no more instances. Thirty masters, each
/// with two instances of the next, would be a thousand million parts.
const PICTURE_PARTS: usize = 1000;

/// `elem` with what each instance in it shows in the instance's place. One met
/// inside what it shows itself (`open`) is left out of the picture, and so is
/// one when `room` is used up, which every part takes one of.
fn instances_drawn(elem: &Element, resolver: &crate::document::id_index::DocResolver, open: &mut Vec<String>, room: &mut usize) -> Element {
    use crate::geometry::live::LiveVariant;
    use std::rc::Rc;
    *room = room.saturating_sub(1);
    let mut all = |kids: &[Rc<Element>]| -> Vec<Rc<Element>> {
        kids.iter().map(|k| Rc::new(instances_drawn(k, resolver, open, room))).collect()
    };
    match elem {
        Element::Group(g) => Element::Group(crate::geometry::element::GroupElem { children: all(&g.children), ..g.clone() }),
        Element::Layer(l) => Element::Layer(crate::geometry::element::LayerElem { children: all(&l.children), ..l.clone() }),
        Element::Live(LiveVariant::CompoundShape(c)) => Element::Live(LiveVariant::CompoundShape(
            crate::geometry::live::CompoundShape { operands: all(&c.operands), ..c.clone() })),
        Element::Live(LiveVariant::Transformed(t)) => Element::Live(LiveVariant::Transformed(
            crate::geometry::live::TransformedElem { child: Rc::new(instances_drawn(&t.child, resolver, open, room)), ..t.clone() })),
        Element::Live(LiveVariant::Reference(r)) if *room > 0 && !open.contains(&r.target.0) => match r.detached(resolver) {
            Some(shown) => {
                open.push(r.target.0.clone());
                let shown = instances_drawn(&shown, resolver, open, room);
                open.pop();
                shown
            }
            None => elem.clone(),
        },
        _ => elem.clone(),
    }
}

/// The thumbnail's body with the gradients it paints with, in a `<defs>`
/// (flask STATUS-flask §911: without them a gradient fill drew blank). Each
/// gradient id is renamed `jt<FNV-1a of its own markup>-<n>`: the web inlines
/// every row into one page, where ids are global, and an id derived from the
/// gradient itself makes two thumbnails collide only when they define the same
/// gradient, which is harmless. Twin of Swift's `thumbnailBodyWithDefs`.
fn body_and_defs(elem: &Element) -> (String, String) {
    let (mut body, defs0) = crate::geometry::svg::element_svg_with_defs(elem, "");
    if defs0.is_empty() {
        return (String::new(), body);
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
    (format!("<defs>{defs}</defs>"), body)
}

fn body_with_defs(elem: &Element) -> String {
    let (defs, body) = body_and_defs(elem);
    format!("{defs}{body}")
}

/// What an Opacity panel preview tile (`preview: content` or `preview: mask`)
/// draws, per `OPACITY.md §States / §Multi-selection` and row 664.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpacityPreviewKind {
    Empty,
    EmptyGlyph,
    Element,
    Mask,
}

impl OpacityPreviewKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::EmptyGlyph => "empty_glyph",
            Self::Element => "element",
            Self::Mask => "mask",
        }
    }
}

/// The tile's background ground: white for content / unclipped mask / empty
/// glyph; black for a clipping mask (`mask.clip == true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewGround {
    White,
    Black,
}

impl PreviewGround {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Black => "black",
        }
    }

    pub fn hex(self) -> &'static str {
        match self {
            Self::White => "#ffffff",
            Self::Black => "#000000",
        }
    }
}

/// Resolved decision for one Opacity preview tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacityPreviewSpec {
    pub kind: OpacityPreviewKind,
    pub element_path: Option<Vec<usize>>,
    pub ground: PreviewGround,
    pub dimmed: bool,
}

/// One law across ports (`resolve_opacity_preview` / `resolveOpacityPreview`):
/// `(document, selection, key) -> OpacityPreviewSpec`.
pub fn resolve_opacity_preview(
    doc: &Document,
    selection: &[Vec<usize>],
    key: &str,
) -> OpacityPreviewSpec {
    let mut valid: Vec<Vec<usize>> = selection
        .iter()
        .filter(|p| doc.get_element(p).is_some())
        .cloned()
        .collect();
    valid.sort();
    valid.dedup();

    match key {
        "content" => match valid.into_iter().next() {
            Some(first) => OpacityPreviewSpec {
                kind: OpacityPreviewKind::Element,
                element_path: Some(first),
                ground: PreviewGround::White,
                dimmed: false,
            },
            None => OpacityPreviewSpec {
                kind: OpacityPreviewKind::Empty,
                element_path: None,
                ground: PreviewGround::White,
                dimmed: false,
            },
        },
        "mask" => {
            let empty_glyph = OpacityPreviewSpec {
                kind: OpacityPreviewKind::EmptyGlyph,
                element_path: None,
                ground: PreviewGround::White,
                dimmed: false,
            };
            if valid.is_empty() {
                return empty_glyph;
            }
            let mut masks = Vec::with_capacity(valid.len());
            for p in &valid {
                let Some(mask) = doc.get_element(p).and_then(|e| e.common().mask.as_deref()) else {
                    return empty_glyph;
                };
                masks.push(mask);
            }
            let first = masks[0];
            if !masks[1..].iter().all(|m| *m == first) {
                return empty_glyph;
            }
            OpacityPreviewSpec {
                kind: OpacityPreviewKind::Mask,
                element_path: Some(valid[0].clone()),
                ground: if first.clip { PreviewGround::Black } else { PreviewGround::White },
                dimmed: first.disabled,
            }
        }
        _ => OpacityPreviewSpec {
            kind: OpacityPreviewKind::Empty,
            element_path: None,
            ground: PreviewGround::White,
            dimmed: false,
        },
    }
}

/// Fixed empty-mask glyph (OPACITY.md §States: circle with a diagonal slash)
/// on a white ground.
const EMPTY_MASK_GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" preserveAspectRatio="xMidYMid meet" style="display:block;width:100%;height:100%;"><rect width="40" height="40" fill="#ffffff"/><circle cx="20" cy="20" r="11" fill="none" stroke="#888888" stroke-width="2"/><line x1="12.2" y1="27.8" x2="27.8" y2="12.2" stroke="#888888" stroke-width="2" stroke-linecap="round"/></svg>"##;

fn blank_ground_svg(ground: PreviewGround, dimmed: bool) -> String {
    let hex = ground.hex();
    let dim_marker = if dimmed { r#"<g opacity="0.3333"/>"# } else { "" };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" preserveAspectRatio="xMidYMid meet" style="display:block;width:100%;height:100%;"><rect width="40" height="40" fill="{hex}"/>{dim_marker}</svg>"#
    )
}

fn framed_preview_svg(elem: &Element, ground: PreviewGround, dimmed: bool) -> String {
    let (x, y, w, h) = crate::geometry::element::box_in_parent(elem, elem.bounds());
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return blank_ground_svg(ground, dimmed);
    }
    const PT_TO_PX: f64 = 96.0 / 72.0;
    let (x, y, w, h) = (x * PT_TO_PX, y * PT_TO_PX, w * PT_TO_PX, h * PT_TO_PX);
    let side = (w.max(h) * 1.12).max(1.0);
    let vx = x + w * 0.5 - side * 0.5;
    let vy = y + h * 0.5 - side * 0.5;
    let hex = ground.hex();
    let (defs, body) = body_and_defs(elem);
    let content = if dimmed {
        format!(r#"<g opacity="0.3333">{body}</g>"#)
    } else {
        body
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox="{vx} {vy} {side} {side}" preserveAspectRatio="xMidYMid meet" style="display:block;width:100%;height:100%;">{defs}<rect x="{vx}" y="{vy}" width="{side}" height="{side}" fill="{hex}"/>{content}</svg>"#
    )
}

/// Build the ground and complete, self-declaring SVG thumbnail for an Opacity
/// panel preview tile (`key` = `"content"` or `"mask"`).
pub fn opacity_preview_svg(doc: &Document, key: &str) -> (PreviewGround, String) {
    let sel: Vec<Vec<usize>> = doc.selection.iter().map(|es| es.path.clone()).collect();
    let spec = resolve_opacity_preview(doc, &sel, key);
    let svg = match spec.kind {
        OpacityPreviewKind::Empty => blank_ground_svg(spec.ground, false),
        OpacityPreviewKind::EmptyGlyph => EMPTY_MASK_GLYPH_SVG.to_string(),
        OpacityPreviewKind::Element => {
            if let Some(elem) = spec.element_path.as_ref().and_then(|p| doc.get_element(p)) {
                // Content preview shows the element's own artwork without its
                // opacity mask hiding it (e.g. a newly created empty mask).
                let mut unmasked = elem.clone();
                unmasked.common_mut().mask = None;
                framed_preview_svg(&unmasked, spec.ground, false)
            } else {
                blank_ground_svg(spec.ground, false)
            }
        }
        OpacityPreviewKind::Mask => {
            if let Some(mask) = spec
                .element_path
                .as_ref()
                .and_then(|p| doc.get_element(p))
                .and_then(|e| e.common().mask.as_deref())
            {
                framed_preview_svg(&mask.subtree, spec.ground, spec.dimmed)
            } else {
                EMPTY_MASK_GLYPH_SVG.to_string()
            }
        }
    };
    (spec.ground, svg)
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
/// leaf whose `bind.element_path` names an element of `doc` or whose
/// `bind.symbol` names a master ([`symbol_preview_svg`]). A leaf whose path
/// names nothing, or whose element has no extent, gets no key and draws its
/// blank square, as the spec says an empty container does. Every other leaf is
/// left untouched.
#[allow(dead_code)] // Called by ffi::jas_panel_plan; the web-only and bin builds do not compile ffi.
pub fn attach_to_plan(plan: &mut Value, doc: &Document) {
    let Some(leaves) = plan.get_mut("leaves").and_then(Value::as_array_mut) else { return };
    for leaf in leaves {
        let kind = leaf.get("type").and_then(Value::as_str);
        if kind == Some("element_preview") {
            let bound = |k: &str| leaf.get("values").and_then(|v| v.get(k));
            let svg = if let Some(id) = bound("bind.symbol").and_then(Value::as_str) {
                symbol_preview_svg(doc, id)
            } else if let Some(elem) = bound("bind.element_path").and_then(path_of).and_then(|p| doc.get_element(&p)) {
                preview_svg(elem)
            } else {
                continue;
            };
            if svg.is_empty() {
                continue;
            }
            if !leaf.get("display").is_some_and(Value::is_object) {
                leaf["display"] = Value::Object(serde_json::Map::new());
            }
            leaf["display"]["thumbnail.svg"] = Value::String(svg);
        } else if kind == Some("placeholder")
            && let Some(preview_key) = leaf.get("static").and_then(|s| s.get("preview")).and_then(Value::as_str)
            && matches!(preview_key, "content" | "mask")
        {
            let (ground, svg) = opacity_preview_svg(doc, preview_key);
            if !leaf.get("display").is_some_and(Value::is_object) {
                leaf["display"] = Value::Object(serde_json::Map::new());
            }
            leaf["display"]["thumbnail.svg"] = Value::String(svg);
            // The picture is square and the tile is not: its sides are the ground's.
            leaf["display"]["thumbnail.ground"] = Value::String(ground.hex().to_string());
        }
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

    /// Thirty masters, each of two instances of the next: 2^30 rects if all were
    /// drawn. Twin of the Mac's `aPictureUnfoldsOnlySoMuch`.
    #[test]
    fn a_picture_unfolds_only_so_much() {
        use crate::geometry::element::{CommonProps, GroupElem};
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
        let named = |i: usize| CommonProps { id: Some(format!("m{i}")), ..CommonProps::default() };
        let mut doc = Document::default();
        doc.symbols = (0..30).map(|i| {
            let next = || std::rc::Rc::new(Element::Live(LiveVariant::Reference(
                ReferenceElem::new(ElementRef(format!("m{}", i + 1)), CommonProps::default()))));
            Element::Group(GroupElem { children: vec![next(), next()], common: named(i), isolated_blending: false, knockout_group: false })
        }).collect();
        let mut last = graded((1.0, 0.0, 0.0));
        *last.common_mut() = named(30);
        doc.symbols.push(last);
        let (deep, near) = (symbol_preview_svg(&doc, "m0"), symbol_preview_svg(&doc, "m27"));
        assert_eq!(near.matches("<rect").count(), 8, "{near}");
        assert!(deep.matches("<rect").count() <= PICTURE_PARTS, "{} rects", deep.matches("<rect").count());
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

    /// Row 664 (Item 33): shared Opacity preview decision corpus.
    #[test]
    fn opacity_preview_corpus() {
        let raw = include_str!(concat!("../../test_fixtures/", "opacity_preview/previews.json"));
        let data: Value = serde_json::from_str(raw).expect("valid opacity_preview/previews.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 18);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let doc = crate::geometry::svg::svg_to_document(c["svg"].as_str().unwrap());
            let sel: Vec<Vec<usize>> = c["selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
                .collect();
            let key = c["key"].as_str().unwrap();
            let got = resolve_opacity_preview(&doc, &sel, key);
            let exp = &c["expect"];
            assert_eq!(got.kind.as_str(), exp["kind"].as_str().unwrap(), "{name}: kind");
            let exp_path: Option<Vec<usize>> = exp["element_path"].as_array().map(|a| {
                a.iter().map(|i| i.as_u64().unwrap() as usize).collect()
            });
            assert_eq!(got.element_path, exp_path, "{name}: element_path");
            assert_eq!(got.ground.as_str(), exp["ground"].as_str().unwrap(), "{name}: ground");
            assert_eq!(got.dimmed, exp["dimmed"].as_bool().unwrap(), "{name}: dimmed");
        }
    }

    /// Verify SVG output of `opacity_preview_svg` for empty, glyph, element,
    /// clipping mask, unclipped mask, and disabled mask.
    #[test]
    fn opacity_preview_svg_emits_ground_glyph_and_dimmed_group() {
        use crate::document::document::ElementSelection;
        let svg_src = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100"><defs><mask id="m1" jas:disabled="true"><circle cx="50" cy="50" r="30" fill="#ffffff"/></mask></defs><rect x="10" y="10" width="80" height="80" fill="#e00" jas:mask="url(#m1)"/></svg>"##;
        let mut doc = crate::geometry::svg::svg_to_document(svg_src);
        let (g0, s0) = opacity_preview_svg(&doc, "mask");
        assert_eq!(g0, PreviewGround::White);
        assert!(s0.contains("<circle") && s0.contains("<line"), "empty glyph: {s0}");

        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        let (gc, sc) = opacity_preview_svg(&doc, "content");
        assert_eq!(gc, PreviewGround::White);
        assert!(sc.contains("#ffffff") && sc.contains("<rect") && !sc.contains("jas:mask="), "content svg: {sc}");

        let (gm, sm) = opacity_preview_svg(&doc, "mask");
        assert_eq!(gm, PreviewGround::Black);
        assert!(sm.contains("#000000") && sm.contains("opacity=\"0.3333\"") && sm.contains("<circle"), "disabled mask svg: {sm}");
    }
}
