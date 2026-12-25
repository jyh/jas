//! SVG opacity normalizer.
//!
//! Extracts color alpha into fill/stroke opacity (multiplicative),
//! then sets color alpha to 1.0.  This ensures that element
//! transparency is expressed through opacity attributes rather than
//! color alpha channels.

use crate::document::document::Document;
use crate::geometry::element::*;

/// Normalize all elements in a document: extract color alpha into
/// fill/stroke opacity and set color alpha to 1.0.
pub fn normalize_document(doc: &Document) -> Document {
    let mut layers = doc.layers.clone();
    for l in layers.iter_mut() {
        for_each_part_mut(l, &mut normalize_element_in_place);
    }
    // Masters get the same opacity normalization as layer content.
    let mut symbols = doc.symbols.clone();
    for m in symbols.iter_mut() {
        for_each_part_mut(m, &mut normalize_element_in_place);
    }
    Document {
        layers,
        symbols,
        selected_layer: doc.selected_layer,
        selection: doc.selection.clone(),
        artboards: doc.artboards.clone(),
        artboard_options: doc.artboard_options.clone(),
        document_setup: doc.document_setup.clone(),
        print_preferences: doc.print_preferences.clone(),
    }
}

/// Enforce the unique-id invariant after import (REFERENCE_GRAPH.md §2.5):
/// walk the document in canonical pre-order; the FIRST element to use a given
/// id keeps it, and every later element carrying the same id has its id
/// cleared to None (first-pre-order-wins). Element ids are then unique within
/// the document, so the live-reference index never collides. A no-op on a
/// document whose ids are already unique (the normal case) — well-formed
/// documents round-trip unchanged; only ill-formed (e.g. foreign-SVG)
/// duplicates are normalized. Called by every document reader.
///
/// The walk descends into the operands a live `CompoundShape` OWNS as well as
/// into group/layer children: an operand is a real element carrying its own
/// `common.id`, so it is part of the one document-wide id space the invariant
/// speaks about. Swift's `dedupeElementIds` is the twin.
pub fn dedupe_element_ids(doc: &Document) -> Document {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut layers: Vec<Element> = doc.layers.clone();
    for l in layers.iter_mut() {
        dedupe_ids_walk(l, &mut seen);
    }
    // The id space spans layers + symbols (SYMBOLS.md §6): the master store is
    // part of the same pre-order walk so a master id can never collide with a
    // layer-element id. Layers walk first (first-pre-order-wins), then symbols.
    let mut symbols: Vec<Element> = doc.symbols.clone();
    for m in symbols.iter_mut() {
        dedupe_ids_walk(m, &mut seen);
    }
    Document {
        layers,
        symbols,
        selected_layer: doc.selected_layer,
        selection: doc.selection.clone(),
        artboards: doc.artboards.clone(),
        artboard_options: doc.artboard_options.clone(),
        document_setup: doc.document_setup.clone(),
        print_preferences: doc.print_preferences.clone(),
    }
}

fn dedupe_ids_walk(elem: &mut Element, seen: &mut std::collections::HashSet<String>) {
    for_each_part_mut(elem, &mut |e| {
        // `insert` returns false when the id was already present: a later
        // duplicate, so it is cleared.
        if let Some(id) = e.common().id.clone() && !seen.insert(id) {
            e.common_mut().id = None;
        }
    });
}

fn normalize_fill(fill: &Fill) -> Fill {
    let alpha = fill.color.alpha();
    Fill {
        color: fill.color.with_alpha(1.0),
        opacity: fill.opacity * alpha,
    }
}

pub(crate) fn normalize_stroke(stroke: &Stroke) -> Stroke {
    let alpha = stroke.color.alpha();
    let dash_offset = if stroke.dash_offset.is_finite() && stroke.dash_offset != 0.0 {
        stroke.dash_offset
    } else {
        0.0
    };
    Stroke {
        color: stroke.color.with_alpha(1.0),
        opacity: stroke.opacity * alpha,
        dash_offset,
        ..*stroke
    }
}

fn normalize_tspan(ts: &mut crate::geometry::tspan::Tspan) {
    if let Some(crate::geometry::tspan::TspanFill::Paint(f)) = &mut ts.fill {
        *f = normalize_fill(f);
    }
    if let Some(crate::geometry::tspan::TspanStroke::Paint(s)) = &mut ts.stroke {
        *s = normalize_stroke(s);
    }
}

fn normalize_element_in_place(elem: &mut Element) {
    match elem {
        Element::Line(e) => {
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Rect(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Ellipse(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Polyline(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Polygon(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Path(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
        }
        Element::Text(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
            for ts in &mut e.tspans { normalize_tspan(ts); }
        }
        Element::TextPath(e) => {
            if let Some(f) = &mut e.fill { *f = normalize_fill(f); }
            if let Some(s) = &mut e.stroke { *s = normalize_stroke(s); }
            for ts in &mut e.tspans { normalize_tspan(ts); }
        }
        Element::Group(_) | Element::Layer(_) => {}
        Element::Live(v) => match v {
            crate::geometry::live::LiveVariant::CompoundShape(cs) => {
                if let Some(f) = &mut cs.fill { *f = normalize_fill(f); }
                if let Some(s) = &mut cs.stroke { *s = normalize_stroke(s); }
            }
            crate::geometry::live::LiveVariant::Reference(r) => {
                if let Some(f) = &mut r.fill { *f = normalize_fill(f); }
                if let Some(s) = &mut r.stroke { *s = normalize_stroke(s); }
            }
            crate::geometry::live::LiveVariant::Recorded(rec) => {
                if let Some(f) = &mut rec.fill { *f = normalize_fill(f); }
                if let Some(s) = &mut rec.stroke { *s = normalize_stroke(s); }
            }
            crate::geometry::live::LiveVariant::Generated(ge) => {
                if let Some(f) = &mut ge.fill { *f = normalize_fill(f); }
                if let Some(s) = &mut ge.stroke { *s = normalize_stroke(s); }
            }
            crate::geometry::live::LiveVariant::Transformed(_) => {}
        },
    }
}
