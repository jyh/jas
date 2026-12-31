//! What a file keeps of an element beyond its shape and its paint: how it
//! blends, whether it is hidden, and the live elements SVG has no word for.
//!
//! Where SVG can say a thing it is said in SVG's own words, so every other
//! program shows it and the same thing is read from their files: a blend mode
//! is `mix-blend-mode`, a hidden element is `display="none"`. The rest is in
//! the app's own attributes.
//!
//! A live element another program cannot draw (a concept, a recipe, a live
//! copy with a colour of its own) is a group that says what it is and HOLDS
//! THE SHAPES IT DRAWS. Another program shows the shapes; this one makes the
//! element again from what the group says and does not read them.
//!
//! Mirrored in JasSwift's `SvgKept.swift` and the reference's `svg.py`; the
//! shared vectors are `test_fixtures/svg/kept_*.svg`.

use super::{element_svg, escape_xml, fill_attrs, matrix_value, parse_fill, parse_matrix_attr, parse_stroke, strip_ns, stroke_attrs, XmlNode};
use crate::document::id_index::{rebuild_id_index, IdIndex};
use crate::geometry::element::*;
use crate::geometry::live::{ConceptDef, ElementRef, ElementResolver, GeneratedElem, LiveVariant, RecordedElem, ReferenceElem, TransformedElem, VisitSet};
use crate::geometry::test_json;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Blending and hiding
// ---------------------------------------------------------------------------

/// The attributes every kind of element says these in, put right after the
/// tag's name: nothing for an element that is shown and blends normally.
pub(super) fn attrs(elem: &Element) -> String {
    match elem.visibility() {
        Visibility::Invisible => " display=\"none\"".into(),
        Visibility::Outline => " jas:visibility=\"outline\"".into(),
        Visibility::Preview => String::new(),
    }
}

/// `out`, its first tag blending/isolating as `elem` does. Both have no
/// attribute in SVG, only a place in `style`, after what is there.
pub(super) fn say_blend(elem: &Element, out: String, name_end: usize) -> String {
    let mode = elem.mode();
    let iso = matches!(elem, Element::Group(g) if g.isolated_blending)
        || matches!(elem, Element::Layer(l) if l.isolated_blending);
    let mut parts: Vec<String> = Vec::new();
    if mode != BlendMode::Normal {
        parts.push(format!("mix-blend-mode: {}", test_json::blend_mode_str(mode).replace('_', "-")));
    }
    if iso {
        parts.push("isolation: isolate".to_string());
    }
    if parts.is_empty() { return out; }
    let said = parts.join("; ");
    let tag = &out[..out.find('>').unwrap_or(out.len())];
    const STYLE: &str = " style=\"";
    let start = tag.find(STYLE).map(|i| i + STYLE.len());
    let at = start.and_then(|i| tag[i..].find('"').map(|n| (i, i + n)));
    match at {
        Some((st, end)) => {
            let existing = out[st..end].trim_end();
            let sep = if existing.is_empty() || existing.ends_with(';') { " " } else { "; " };
            format!("{}{}{}{}", &out[..end], sep, said, &out[end..])
        }
        None => format!("{}{STYLE}{}\"{}", &out[..name_end], said, &out[name_end..]),
    }
}

fn is_our_text_transform(v: &str) -> bool {
    if v == "none" {
        return true;
    }
    let mut n_case = 0usize;
    let mut n_fw = 0usize;
    let mut n_fsk = 0usize;
    let mut count = 0usize;
    for tok in v.split_ascii_whitespace() {
        count += 1;
        if count > 3 {
            return false;
        }
        match tok {
            "uppercase" | "lowercase" | "capitalize" => {
                n_case += 1;
                if n_case > 1 {
                    return false;
                }
            }
            "full-width" => {
                n_fw += 1;
                if n_fw > 1 {
                    return false;
                }
            }
            "full-size-kana" => {
                n_fsk += 1;
                if n_fsk > 1 {
                    return false;
                }
            }
            _ => return false,
        }
    }
    count > 0
}

/// Whether a `style` is one this app writes on a text: an area text's width and
/// its wrapping, a `text-transform`, and a blend mode, and no more.
pub(super) fn is_our_text_style(style: &str) -> bool {
    style.split(';').all(|said| {
        let (p, v) = said.split_once(':').unwrap_or((said, ""));
        match (super::trim_svg_ws(p), super::trim_svg_ws(v)) {
            ("", _) | ("inline-size" | "mix-blend-mode", _) | ("white-space", "pre-wrap") => true,
            ("text-transform", v) => is_our_text_transform(v),
            _ => false,
        }
    })
}

/// Whether a `style` is one this app writes on a tspan: only `text-transform`.
pub(super) fn is_our_tspan_style(style: &str) -> bool {
    let mut saw = false;
    for said in style.split(';') {
        let (p, v) = said.split_once(':').unwrap_or((said, ""));
        let p = super::trim_svg_ws(p);
        if p.is_empty() {
            continue;
        }
        if p != "text-transform" || !is_our_text_transform(super::trim_svg_ws(v)) {
            return false;
        }
        saw = true;
    }
    saw
}

pub(super) fn blend_mode(node: &XmlNode) -> BlendMode {
    node.attrs.get("mix-blend-mode")
        .map(|v| test_json::parse_blend_mode(&super::trim_svg_ws(v).replace('-', "_").into())).unwrap_or_default()
}

pub(super) fn visibility(node: &XmlNode) -> Visibility {
    let says = |p: &str, v: &str| node.attrs.get(p).is_some_and(|s| super::trim_svg_ws(s) == v);
    if says("display", "none") { Visibility::Invisible }
    else if says("jas:visibility", "outline") { Visibility::Outline }
    else { Visibility::Preview }
}

// ---------------------------------------------------------------------------
// Live elements, written
// ---------------------------------------------------------------------------

/// What the document being written can look up by name. Nothing outside an
/// export, so an element written alone says what it is and holds no shape it
/// would have to look up.
struct Originals {
    index: IdIndex,
    /// Those whose copies no `<use>` can say: the hidden ones, wherever they
    /// stand, for the index does not know them all, and the children that keep
    /// a name of their own inside a transformed element.
    copied: HashSet<String>,
    /// The originals being written, so one that holds its own copy ends.
    inside: Vec<ElementRef>,
}

thread_local! {
    static ORIGINALS: RefCell<Option<Originals>> = const { RefCell::new(None) };
    /// True while emitting the static drawn fallback of a Scale Strokes OFF
    /// TransformedElem: inner OFF wrappers emit their drawn geometry alone
    /// without nested hidden source groups.
    static IN_DRAWN_FALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct DrawnFallbackScope(bool);

impl DrawnFallbackScope {
    fn enter() -> Self {
        DrawnFallbackScope(IN_DRAWN_FALLBACK.with(|f| f.replace(true)))
    }
}

impl Drop for DrawnFallbackScope {
    fn drop(&mut self) {
        IN_DRAWN_FALLBACK.with(|f| f.set(self.0));
    }
}

/// The static/mapped element that `t` (with `scale_strokes == false`) draws for
/// foreign SVG viewers, with its ids cleared so it never collides with the
/// hidden source child. `None` when `t.child` resolves to nothing (dangling or
/// cyclic live copy, empty evaluated rings).
fn drawn_for_transformed_off(t: &TransformedElem) -> Option<Element> {
    use crate::geometry::transformed::map_element_geometry;
    let mut mapped = match &*t.child {
        Element::Live(LiveVariant::Reference(copy)) => {
            let original = copy.drawn(&Lookup)?;
            let there = GroupElem {
                children: vec![original],
                common: copy.common.clone(),
                isolated_blending: false,
                knockout_group: false,
            };
            map_element_geometry(&Element::Group(there), &t.matrix)
        }
        Element::Live(LiveVariant::Recorded(rec)) => {
            let rings = rec.evaluate_with(&Lookup, &mut VisitSet::new());
            let d = rings.to_path();
            if d.is_empty() || (rec.fill.is_none() && rec.stroke.is_none()) {
                return None;
            }
            let path = Element::Path(PathElem {
                d,
                fill: rec.fill,
                stroke: rec.stroke,
                width_points: Vec::new(),
                common: rec.common.clone(),
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            });
            map_element_geometry(&path, &t.matrix)
        }
        Element::Live(LiveVariant::Generated(ge)) => {
            let rings = ge.evaluate_with(&Lookup, &mut VisitSet::new());
            let d = rings.to_path();
            if d.is_empty() || (ge.fill.is_none() && ge.stroke.is_none()) {
                return None;
            }
            let path = Element::Path(PathElem {
                d,
                fill: ge.fill,
                stroke: ge.stroke,
                width_points: Vec::new(),
                common: ge.common.clone(),
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            });
            map_element_geometry(&path, &t.matrix)
        }
        child => map_element_geometry(child, &t.matrix),
    };
    clear_ids(&mut mapped);
    Some(mapped)
}

/// The attribute of a transformed element without an id whose child has one.
/// Files from before it say such an id for the transformed element itself.
pub(super) const CHILD_KEEPS_ID: &str = "data-jas-child-keeps-id";

fn child_keeps_id(t: &TransformedElem) -> bool {
    t.common.id.is_none() && t.child.common().id.is_some()
}

/// [`CHILD_KEEPS_ID`] where it is needed.
pub(super) fn child_id_attr(t: &TransformedElem) -> String {
    if child_keeps_id(t) { format!(" {CHILD_KEEPS_ID}=\"true\"") } else { String::new() }
}

/// Emit a Scale Strokes OFF `TransformedElem` (Row 594): the outer `<g>` holds
/// ONLY the wrapper's own transform `W` (never `M`, which would scale strokes
/// in foreign viewers), the visible mapped child as drawn, and a hidden
/// `<g display="none" data-jas-transformed-source="true">` holding `t.child`
/// intact so opening restores the live operation whole.
pub(super) fn transformed_off(t: &TransformedElem, common: &str, indent: &str) -> String {
    let drawn_indent = format!("{indent}  ");
    let emit_drawn = |inner_indent: &str| -> Option<String> {
        let _fb = DrawnFallbackScope::enter();
        let drawn = drawn_for_transformed_off(t)?;
        let target_pushed = if let Element::Live(LiveVariant::Reference(copy)) = &*t.child {
            ORIGINALS.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.inside.push(copy.target.clone()); });
            true
        } else {
            false
        };
        let out = element_svg(&drawn, inner_indent);
        if target_pushed {
            ORIGINALS.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.inside.pop(); });
        }
        Some(out)
    };
    if IN_DRAWN_FALLBACK.with(|f| f.get()) {
        return match emit_drawn(&drawn_indent) {
            Some(d) => format!("{indent}<g{common}>\n{d}\n{indent}</g>"),
            None => format!("{indent}<g{common}></g>"),
        };
    }
    let own = match &t.common.transform {
        Some(w) => format!(" data-jas-own-transform=\"{}\"", matrix_value(w)),
        None => String::new(),
    };
    let mut lines = vec![format!(
        "{indent}<g data-jas-live=\"transformed\" data-jas-scale-strokes=\"false\" data-jas-matrix=\"{}\"{own}{}{common}>",
        matrix_value(&t.matrix),
        child_id_attr(t),
    )];
    if let Some(d) = emit_drawn(&drawn_indent) {
        lines.push(d);
    }
    let src_indent = format!("{indent}    ");
    lines.push(format!("{drawn_indent}<g display=\"none\" data-jas-transformed-source=\"true\">"));
    lines.push(element_svg(&t.child, &src_indent));
    lines.push(format!("{drawn_indent}</g>"));
    lines.push(format!("{indent}</g>"));
    lines.join("\n")
}

/// Looks names up in `doc` until it is dropped.
pub(super) struct OriginalsScope(Option<Originals>);

impl OriginalsScope {
    pub(super) fn enter(doc: &crate::document::document::Document) -> Self {
        let mut copied = HashSet::new();
        let mut left: Vec<&Element> = doc.layers.iter().chain(&doc.symbols).collect();
        while let Some(e) = left.pop() {
            if e.visibility() == Visibility::Invisible {
                copied.extend(e.common().id.clone());
            }
            match e {
                Element::Live(LiveVariant::CompoundShape(cs)) => left.extend(cs.operands.iter().map(|o| &**o)),
                Element::Live(LiveVariant::Transformed(t)) => {
                    if child_keeps_id(t) {
                        copied.extend(t.child.common().id.clone());
                    }
                    left.push(&t.child);
                }
                _ => left.extend(e.children().unwrap_or(&[]).iter().map(|c| &**c)),
            }
        }
        let now = Originals { index: rebuild_id_index(doc), copied, inside: Vec::new() };
        OriginalsScope(ORIGINALS.with(|o| o.replace(Some(now))))
    }
}

impl Drop for OriginalsScope {
    fn drop(&mut self) { ORIGINALS.with(|o| *o.borrow_mut() = self.0.take()); }
}

struct Lookup;

impl ElementResolver for Lookup {
    fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
        ORIGINALS.with(|o| o.borrow().as_ref().filter(|o| !o.inside.contains(id)).and_then(|o| o.index.get(&id.0).cloned()))
    }
    fn resolve_concept(&self, concept_id: &str) -> Option<ConceptDef> { crate::geometry::live::workspace_concept(concept_id) }
}

/// What `elem` draws inside the `<g>` that wears its mask: a live copy its
/// original and a scaled shape its child, which `bounds` alone does not follow.
/// Mirrors Python `_drawn_inside` and Swift `drawnInside`.
pub(super) fn drawn_inside(elem: &Element) -> Element {
    match elem {
        Element::Live(LiveVariant::Transformed(t)) => {
            use crate::geometry::transformed::{keeps_its_operation, map_element_geometry};
            let child = if t.scale_strokes {
                drawn_under(&t.child)
            } else if !keeps_its_operation(&t.child) {
                drawn_under(&map_element_geometry(&t.child, &t.matrix))
            } else {
                Element::Group(GroupElem {
                    children: vec![Rc::new(drawn_under(&t.child))],
                    common: CommonProps { transform: Some(t.matrix), ..CommonProps::default() },
                    isolated_blending: false,
                    knockout_group: false,
                })
            };
            Element::Group(GroupElem {
                children: vec![Rc::new(child)],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            })
        }
        Element::Live(LiveVariant::Reference(r)) => {
            let Some(drawn) = r.drawn(&Lookup) else {
                return elem.clone();
            };
            ORIGINALS.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.inside.push(r.target.clone());
                }
            });
            let inner = drawn_under(&drawn);
            ORIGINALS.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.inside.pop();
                }
            });
            Element::Group(GroupElem {
                children: vec![Rc::new(inner)],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            })
        }
        Element::Group(g) => Element::Group(GroupElem {
            children: g.children.iter().map(|c| Rc::new(drawn_under(c))).collect(),
            ..g.clone()
        }),
        Element::Layer(l) => Element::Layer(LayerElem {
            children: l.children.iter().map(|c| Rc::new(drawn_under(c))).collect(),
            ..l.clone()
        }),
        _ => elem.clone(),
    }
}

/// [`drawn_inside`] under the transform that `elem`'s `<g>` wears.
fn drawn_under(elem: &Element) -> Element {
    let mut inside = drawn_inside(elem);
    match elem {
        Element::Live(LiveVariant::Transformed(t)) => {
            let tf = if t.scale_strokes {
                Some(match t.common.transform {
                    Some(w) => w.multiply(&t.matrix),
                    None => t.matrix,
                })
            } else {
                t.common.transform
            };
            inside.common_mut().transform = tf;
            inside
        }
        Element::Live(LiveVariant::Reference(r)) => {
            inside.common_mut().transform = r.common.transform;
            inside
        }
        Element::Group(_) | Element::Layer(_) => inside,
        _ => inside,
    }
}

/// Whether a `<use>` draws the copy right in every program: it has no paint of
/// its own, no instance transform (a `<use>` cannot carry a second transform in
/// foreign viewers; row 579), and its original is not hidden (a `<use>` of a
/// hidden element draws nothing, and a live copy of one is drawn) nor the child
/// of a transformed element, which stands in a hidden group there.
fn use_says_it(r: &ReferenceElem) -> bool {
    r.fill.is_none()
        && r.stroke.is_none()
        && r.transform.is_none()
        && Lookup.resolve(&r.target).is_none_or(|o| o.visibility() != Visibility::Invisible)
        && !ORIGINALS.with(|o| o.borrow().as_ref().is_some_and(|o| o.copied.contains(&r.target.0)))
}

/// A live copy no `<use>` can say. `None` for any other.
pub(super) fn painted_copy(r: &ReferenceElem, common: &str, indent: &str) -> Option<String> {
    if use_says_it(r) { return None; }
    let mut said = format!("reference\" data-jas-target=\"{}\"", escape_xml(&r.target.0));
    if r.fill.is_some() { said += &format!(" data-jas-own-fill=\"{}\"", escape_xml(&test_json::fill_json(&r.fill))); }
    if r.stroke.is_some() { said += &format!(" data-jas-own-stroke=\"{}\"", escape_xml(&test_json::stroke_json(&r.stroke))); }
    if let Some(t) = &r.transform { said += &format!(" data-jas-instance-transform=\"{}\"", matrix_value(t)); }
    let drawn = r.drawn(&Lookup).map(|o| {
        let mut o = (*o).clone();
        // The names are the original's.
        clear_ids(&mut o);
        ORIGINALS.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.inside.push(r.target.clone()) });
        let drawn = element_svg(&o, &format!("{indent}  "));
        ORIGINALS.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.inside.pop(); });
        drawn
    });
    Some(group(&said, common, drawn, indent))
}

pub(super) fn recorded(rec: &RecordedElem, common: &str, indent: &str) -> String {
    let inputs = rec.inputs.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join(",");
    let said = format!("recorded\" data-jas-inputs=\"{}\" data-jas-ops=\"{}\"{}", escape_xml(&inputs),
        escape_xml(&test_json::ops_json(&rec.ops)), own_paint(&rec.fill, &rec.stroke));
    let rings = rec.evaluate_with(&Lookup, &mut VisitSet::new());
    group(&said, common, rings_svg(&rings, &rec.fill, &rec.stroke, indent), indent)
}

pub(super) fn generated(ge: &GeneratedElem, common: &str, indent: &str) -> String {
    let said = format!("generated\" data-jas-concept=\"{}\" data-jas-params=\"{}\"{}", escape_xml(&ge.concept_id),
        escape_xml(&test_json::canonical_json_value(&ge.params)), own_paint(&ge.fill, &ge.stroke));
    let rings = ge.evaluate_with(&Lookup, &mut VisitSet::new());
    group(&said, common, rings_svg(&rings, &ge.fill, &ge.stroke, indent), indent)
}

fn group(said: &str, common: &str, drawn: Option<String>, indent: &str) -> String {
    match drawn {
        Some(d) => format!("{indent}<g data-jas-live=\"{said}{common}>\n{d}\n{indent}</g>"),
        None => format!("{indent}<g data-jas-live=\"{said}{common}></g>"),
    }
}

/// The paint a live element says on its own group, only what it has.
fn own_paint(fill: &Option<Fill>, stroke: &Option<Stroke>) -> String {
    let mut s = String::new();
    if fill.is_some() { s += &fill_attrs(fill); }
    if stroke.is_some() { s += &stroke_attrs(stroke); }
    s
}

/// The evaluated rings as the one path the painter draws. Nothing when there
/// is nothing to see.
fn rings_svg(rings: &crate::algorithms::outline::Outline, fill: &Option<Fill>, stroke: &Option<Stroke>, indent: &str) -> Option<String> {
    let d = rings.to_path();
    if d.is_empty() || (fill.is_none() && stroke.is_none()) { return None; }
    Some(element_svg(&Element::Path(PathElem {
        d, fill: *fill, stroke: *stroke, width_points: Vec::new(), common: CommonProps::default(),
        fill_gradient: None, stroke_gradient: None, stroke_brush: None, stroke_brush_overrides: None,
        fill_rule: FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
    }), &format!("{indent}  ")))
}

// ---------------------------------------------------------------------------
// Live elements, read
// ---------------------------------------------------------------------------

/// The kinds whose group holds shapes for other programs only.
fn holds_what_it_draws(node: &XmlNode) -> bool {
    strip_ns(&node.tag) == "g" && match node.attrs.get("data-jas-live").map(String::as_str) {
        Some("reference") => node.attrs.contains_key("data-jas-target"),
        Some("generated") => node.attrs.contains_key("data-jas-concept"),
        // A file saved before 2026-12-18 holds no recipe, and no shape.
        Some("recorded") => node.attrs.contains_key("data-jas-ops"),
        _ => false,
    }
}

/// The live element a group says it is, or `None` for any other group. Its
/// shapes are not read.
pub(super) fn live(node: &XmlNode, common: &CommonProps) -> Option<Element> {
    if !holds_what_it_draws(node) { return None; }
    let json = |p: &str| node.attrs.get(p).and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()).unwrap_or_default();
    let name = |p: &str| node.attrs.get(p).cloned().unwrap_or_default();
    let common = common.clone();
    Some(Element::Live(match node.attrs.get("data-jas-live").map(String::as_str) {
        Some("reference") => {
            let mut r = ReferenceElem::new(ElementRef(name("data-jas-target")), common);
            r.transform = parse_matrix_attr(node, "data-jas-instance-transform");
            r.fill = test_json::parse_fill(&json("data-jas-own-fill"));
            r.stroke = test_json::parse_stroke(&json("data-jas-own-stroke"));
            LiveVariant::Reference(r)
        }
        Some("generated") => {
            let mut ge = GeneratedElem::new(name("data-jas-concept"), json("data-jas-params"), common);
            (ge.fill, ge.stroke) = (parse_fill(node), parse_stroke(node));
            LiveVariant::Generated(ge)
        }
        _ => {
            let inputs = name("data-jas-inputs").split(',').filter(|i| !i.is_empty()).map(|i| ElementRef(i.to_string())).collect();
            let mut rec = RecordedElem::new(test_json::parse_ops(&json("data-jas-ops")), inputs, common);
            (rec.fill, rec.stroke) = (parse_fill(node), parse_stroke(node));
            LiveVariant::Recorded(rec)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::super::{document_to_svg, svg_to_document};
    use super::*;
    use crate::document::document::Document;
    use serde_json::{json, Value};

    /// EVERY FIELD OF EVERY KIND OF ELEMENT IS IN THE FILE. The fields are not
    /// listed here: each leaf of the model is found in the element itself,
    /// given another value, saved and opened. A field added to the model is
    /// asked about the day it is added, and one nothing here can give another
    /// value is a failure too.
    ///
    /// Until 2026-12-18 a blend mode, a mask, a stroke's side and a hidden
    /// element were lost by every kind, a live copy lost its own paint, and a
    /// concept and a recorded element came back as empty groups. The three
    /// programs agreed on all of it, so no comparison between them could tell.
    #[test]
    fn every_field_of_every_kind_is_in_the_file() {
        let mut wrong = Vec::new();
        let mut asked = 0;
        for (name, base) in kinds() {
            let base = said(&elem(&base).unwrap_or_else(|e| panic!("{name}: {e}")));
            for at in leaves(&base) {
                let Some(changed) = another_value(&base, &at) else {
                    if !NO_OTHER_VALUE.iter().any(|w| at.ends_with(w)) { wrong.push(format!("{name}{at}: no other value found")); }
                    continue;
                };
                asked += 1;
                let back = reopened(&changed);
                let (want, got) = (said(&changed), back.iter().map(said).collect::<Vec<_>>());
                let kept = matches!(&got[..], [one] if same(want.pointer(&at), one.pointer(&at)));
                // Only the Blob Brush marks what it makes, always a path, and
                // Swift's model has the mark on a path alone.
                let by_rule = NOT_AS_SAID.iter().any(|(end, _)| at.contains(end)) || (at.ends_with("/tool_origin") && name != "path");
                if kept == by_rule { wrong.push(format!("{name}{at}: {:?} -> {:?}", want.pointer(&at), got.first().map(|g| g.pointer(&at)))); }
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
        // A field left out of the form while it is empty is found only in an
        // element that has it, so each such field must be in one of [`kinds`].
        let keys: Vec<String> = kinds().iter().flat_map(|(_, v)| leaves(v)).collect();
        for source in [include_str!("../element.rs"), include_str!("../live.rs"), include_str!("../tspan.rs")] {
            for after in source.split("skip_serializing_if").skip(1) {
                let Some(field) = after.lines().nth(1).and_then(|l| l.trim().strip_prefix("pub ")).and_then(|l| l.split(':').next()) else { continue };
                assert!(keys.iter().any(|k| k.contains(&format!("/{field}"))), "no kind here has a `{field}`");
            }
        }
        assert!(asked > 600, "only {asked} fields were asked about");
    }

    /// What comes back otherwise by a rule of its own.
    const NOT_AS_SAID: &[(&str, &str)] = &[
        ("/fill/color/Rgb/a", "a colour's alpha is folded into the paint's opacity (normalize.rs)"),
        ("/stroke/color/Rgb/a", "the same"),
        ("tspans/0/id", "a tspan's id is its place in the text"),
        ("tspans/1/id", "a tspan's id is its place in the text"),
    ];
    /// A live element says its kind twice in this form; one value reads.
    const NO_OTHER_VALUE: &[&str] = &["/Live/kind"];

    fn elem(v: &Value) -> Result<Element, String> { serde_json::from_value(v.clone()).map_err(|e| e.to_string()) }
    fn said(e: &Element) -> Value { serde_json::to_value(e).unwrap() }

    fn reopened(e: &Element) -> Vec<Element> {
        let layer = LayerElem { children: vec![Rc::new(e.clone())], common: CommonProps::default(), isolated_blending: false, knockout_group: false, color: None };
        let doc = Document { layers: vec![Element::Layer(layer)], ..Document::default() };
        svg_to_document(&document_to_svg(&doc)).layers.iter().flat_map(|l| l.children().into_iter().flatten()).map(|c| (**c).clone()).collect()
    }

    /// Every value in `v` that holds no other, the elements inside it aside.
    fn leaves(v: &Value) -> Vec<String> {
        fn walk(v: &Value, at: String, out: &mut Vec<String>) {
            match v {
                Value::Object(o) if !o.is_empty() => for (k, x) in o {
                    if !matches!(k.as_str(), "children" | "operands" | "child" | "subtree") { walk(x, format!("{at}/{k}"), out); }
                },
                Value::Array(a) if !a.is_empty() => for (i, x) in a.iter().enumerate() { walk(x, format!("{at}/{i}"), out); },
                _ => out.push(at),
            }
        }
        let mut out = Vec::new();
        walk(v, String::new(), &mut out);
        out
    }

    /// `base` with another value at `at`, one the model itself takes.
    fn another_value(base: &Value, at: &str) -> Option<Element> {
        let was = base.pointer(at)?;
        let put = |v: Value| { let mut t = base.clone(); *t.pointer_mut(at).unwrap() = v; elem(&t) };
        let mut tries: Vec<Value> = match was {
            Value::Bool(b) => vec![json!(!b)],
            // On the grid a colour is written on, and over 1 for a length.
            Value::Number(n) if at.contains("/color/Rgb/") => vec![json!(if n.as_f64() == Some(1.0) { 51.0 / 255.0 } else { 1.0 })],
            Value::Number(n) => { let f = n.as_f64().unwrap(); vec![json!(if f > 0.0 && f <= 1.0 { f / 2.0 } else { f + 3.0 }), json!(f as i64 - 1), json!(f as i64 + 1)] }
            _ if at.ends_with("/text_anchor") => vec![json!("middle")],
            _ if at.ends_with("/font_family") => vec![json!("Source Sans 3")],
            _ if at.ends_with("/font_style") => vec![json!("italic")],
            _ if at.ends_with("/font_variant") => vec![json!("small-caps")],
            _ if at.ends_with("/text_transform") => vec![json!("lowercase"), json!("uppercase")],
            _ if at.ends_with("/text_decoration") => vec![json!("underline"), json!(["underline"])],
            _ if at.ends_with("/Layer/color") => vec![json!("#112233")],
            // In the units the panels write.
            _ if at.ends_with("/letter_spacing") => vec![json!("0.1em"), json!(0.1)],
            _ if at.ends_with("/line_height") => vec![json!("9pt"), json!(1.5)],
            _ if at.ends_with("/stroke") && at.contains("/tspans/") => vec![
                serde_json::to_value(crate::geometry::tspan::TspanStroke::Paint(
                    Stroke::new(Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }, 3.0),
                )).unwrap(),
                serde_json::to_value(crate::geometry::tspan::TspanStroke::None).unwrap(),
            ],
            _ => vec![json!(true), json!(3.0), json!("12"), paint(), json!({"a": 2.0, "b": 0.0, "c": 0.0, "d": 3.0, "e": 5.25, "f": 7.5}),
                json!(["12"]), json!([3.0]), json!([{"t": 0.0, "width_left": 1.0, "width_right": 2.0}]),
                json!({"gtype": "linear", "angle": 30.0, "aspect_ratio": 100.0, "method": "classic", "dither": false, "stroke_sub_mode": "within",
                       "stops": [], "nodes": []}),
                json!([{"x": 0.25, "y": 0.5, "color": {"Rgb": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}}, "opacity": 50.0, "spread": 25.0}]),
                json!([{"op": "copy", "params": {"id": "a"}, "targets": ["b"]}]),
                json!({"subtree": said(&rect()), "clip": true, "invert": false})],
        };
        // A word of a list is answered with the list.
        if let Err(e) = put(json!("zzz")) && e.contains("unknown variant") {
            tries.splice(0..0, e.split('`').skip(3).step_by(2).map(|w| json!(w)));
        }
        tries.into_iter().filter_map(|v| put(v).ok()).find(|e| said(e).pointer(at) != Some(was))
    }

    fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
        match (a, b) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-3,
            (Some(Value::Object(a)), Some(Value::Object(b))) => a.len() == b.len() && a.iter().all(|(k, v)| same(Some(v), b.get(k))),
            (Some(Value::Array(a)), Some(Value::Array(b))) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(Some(a), Some(b))),
            _ => a == b,
        }
    }

    fn paint() -> Value { json!({"color": {"Rgb": {"r": 0.0, "g": 1.0, "b": 0.0, "a": 1.0}}, "opacity": 0.75}) }
    fn stroke() -> Stroke {
        Stroke { dash_pattern: [1.5, 3.0, 4.5, 6.0, 7.5, 9.0], dash_len: 6, ..Stroke::new(Color::Rgb { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }, 2.25) }
    }
    fn rect() -> Element {
        Element::Rect(RectElem { x: 1.5, y: 3.0, width: 30.0, height: 15.0, rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None })
    }

    /// One of every kind, painted and named.
    fn kinds() -> Vec<(&'static str, Value)> {
        use crate::geometry::live::*;
        let common = CommonProps { id: Some("e1".into()), name: Some("n".into()), tool_origin: Some("blob_brush".into()), ..CommonProps::default() };
        let (fill, st) = (test_paint(), Some(stroke()));
        let d = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 75.0, y: 15.0 }];
        let points = vec![(0.0, 0.0), (15.0, 1.5), (3.0, 30.0)];
        let tspan = crate::geometry::tspan::Tspan { id: 1, content: "there".into(), font_weight: Some("bold".into()), ..crate::geometry::tspan::Tspan::default_tspan() };
        let mut text = TextElem::from_string(15.0, 30.0, "hello", "Arial", 12.0, "normal", "normal", "none", 150.0, 60.0, fill, st, common.clone());
        let one_run = Element::Text(text.clone());
        text.tspans.push(tspan);
        let mut copy = ReferenceElem::new(ElementRef("m1".into()), common.clone());
        (copy.fill, copy.stroke) = (fill, st);
        copy.transform = Some(Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 3.0, f: 6.0 });
        let mut concept = GeneratedElem::new("regular_polygon".into(), json!({"sides": 3, "radius": 10}), common.clone());
        (concept.fill, concept.stroke) = (fill, st);
        let mut recorded = RecordedElem::new(vec![], vec![ElementRef("m1".into())], common.clone());
        (recorded.fill, recorded.stroke) = (fill, st);
        let mut turned = TransformedElem::new(Rc::new(rect()), Transform { a: 2.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }, false);
        turned.common = common.clone();
        let (c, kids) = (common.clone(), vec![Rc::new(rect())]);
        let stop = |r, location| GradientStop { color: Color::Rgb { r, g: 0.0, b: 0.0, a: 1.0 }, opacity: 100.0, location, midpoint_to_next: 50.0 };
        let ramp = Some(Box::new(Gradient { angle: 30.0, stops: vec![stop(1.0, 0.0), stop(0.0, 100.0)], ..Gradient::default() }));
        [
            ("rect", Element::Rect(RectElem { x: 1.5, y: 3.0, width: 30.0, height: 15.0, rx: 0.0, ry: 0.0, fill, stroke: st, common: c.clone(), fill_gradient: ramp.clone(), stroke_gradient: ramp.clone() })),
            ("line", Element::Line(LineElem { x1: 0.0, y1: 0.0, x2: 30.0, y2: 15.0, stroke: st, width_points: vec![], common: c.clone(), stroke_gradient: ramp.clone() })),
            ("ellipse", Element::Ellipse(EllipseElem { cx: 15.0, cy: 15.0, rx: 6.0, ry: 9.0, fill, stroke: st, common: c.clone(), fill_gradient: ramp.clone(), stroke_gradient: ramp.clone() })),
            ("polygon", Element::Polygon(PolygonElem { points: points.clone(), fill, stroke: st, common: c.clone(), fill_gradient: ramp.clone(), stroke_gradient: ramp.clone() })),
            ("polyline", Element::Polyline(PolylineElem { points, fill, stroke: st, common: c.clone(), fill_gradient: ramp.clone(), stroke_gradient: ramp.clone() })),
            ("path", Element::Path(PathElem { d: d.clone(), fill, stroke: st, width_points: vec![], common: c.clone(), fill_gradient: ramp.clone(), stroke_gradient: ramp,
                fill_rule: FillRule::EvenOdd, stroke_brush: Some("basic/round".into()), stroke_brush_overrides: Some("{}".into()) })),
            ("text", one_run), ("text of two runs", Element::Text(text)),
            ("text on a path", Element::TextPath(TextPathElem::from_string(d, "hello", 0.0, "Arial", 12.0, "normal", "normal", "none", fill, st, c.clone()))),
            ("group", Element::Group(GroupElem { children: kids.clone(), common: c.clone(), isolated_blending: false, knockout_group: false })),
            ("layer", Element::Layer(LayerElem { children: kids.clone(), common: c.clone(), isolated_blending: false, knockout_group: false, color: Some("#4a90d9".into()) })),
            ("live copy", Element::Live(LiveVariant::Reference(copy))),
            ("compound", Element::Live(LiveVariant::CompoundShape(CompoundShape { operation: CompoundOperation::Union, operands: vec![kids[0].clone(), kids[0].clone()], fill, stroke: st, common: c }))),
            ("transformed", Element::Live(LiveVariant::Transformed(turned))),
            ("recorded", Element::Live(LiveVariant::Recorded(recorded))),
            ("concept", Element::Live(LiveVariant::Generated(concept))),
        ].map(|(n, e)| (n, said(&e))).into()
    }
    fn test_paint() -> Option<Fill> { serde_json::from_value(paint()).unwrap() }

    #[test]
    fn mask_flags_and_master_mask_survive_svg() {
        let make_doc = |mask: Mask, as_master: bool| {
            let masked = Element::Rect(RectElem {
                x: 15.0, y: 15.0, width: 60.0, height: 30.0, rx: 0.0, ry: 0.0,
                fill: test_paint(), stroke: None,
                common: CommonProps {
                    id: Some("m_target".into()),
                    transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 12.0, f: 6.0 }),
                    mask: Some(Box::new(mask)),
                    ..CommonProps::default()
                },
                fill_gradient: None, stroke_gradient: None,
            });
            if as_master {
                let copy = Element::Live(LiveVariant::Reference(ReferenceElem::new(
                    ElementRef("m_target".into()),
                    CommonProps::default(),
                )));
                Document {
                    symbols: vec![masked],
                    layers: vec![Element::Layer(LayerElem {
                        children: vec![Rc::new(copy)],
                        common: CommonProps::default(),
                        isolated_blending: false,
                        knockout_group: false,
                        color: None,
                    })],
                    ..Document::default()
                }
            } else {
                Document {
                    layers: vec![Element::Layer(LayerElem {
                        children: vec![Rc::new(masked)],
                        common: CommonProps::default(),
                        isolated_blending: false,
                        knockout_group: false,
                        color: None,
                    })],
                    ..Document::default()
                }
            }
        };
        let base_mask = Mask {
            subtree: Box::new(rect()),
            clip: true,
            invert: false,
            disabled: false,
            linked: true,
            unlink_transform: None,
        };
        let variants = [
            Mask { clip: false, ..base_mask.clone() },
            Mask { invert: true, ..base_mask.clone() },
            Mask { clip: false, invert: true, ..base_mask.clone() },
            Mask { disabled: true, ..base_mask.clone() },
            Mask { linked: false, unlink_transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 9.0, f: 15.0 }), ..base_mask.clone() },
        ];
        for (idx, m) in variants.iter().enumerate() {
            for as_master in [false, true] {
                let doc = make_doc(m.clone(), as_master);
                let svg = document_to_svg(&doc);
                let back = svg_to_document(&svg);
                let got = if as_master {
                    back.symbols.iter().find(|e| e.common().id.as_deref() == Some("m_target")).unwrap()
                } else {
                    &*back.layers[0].children().unwrap()[0]
                };
                assert_eq!(got.common().mask.as_deref(), Some(m), "variant {idx} as_master={as_master}");
            }
        }
    }
}
