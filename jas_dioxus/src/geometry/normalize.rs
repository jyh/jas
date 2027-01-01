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
        for_each_part_including_masks_mut(l, &mut normalize_element_in_place);
    }
    // Masters get the same opacity normalization as layer content.
    let mut symbols = doc.symbols.clone();
    for m in symbols.iter_mut() {
        for_each_part_including_masks_mut(m, &mut normalize_element_in_place);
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
/// The walk descends into group/layer children, the operands a live
/// `CompoundShape` owns, a `TransformedElem`'s child, and `Mask.subtree`:
/// every owned part carries its own `common.id`, so it is part of the one
/// document-wide id space the invariant speaks about. Swift's
/// `dedupeElementIds` is the twin.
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
    for_each_part_including_masks_mut(elem, &mut |e| {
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

#[cfg(test)]
mod mask_normalize_and_ids_tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn mask_normalize_and_ids_corpus() {
        let raw = include_str!(concat!(
            "../../../test_fixtures/",
            "algorithms/mask_normalize_and_ids.json"
        ));
        let data: serde_json::Value =
            serde_json::from_str(raw).expect("valid mask_normalize_and_ids.json");

        let collect_ids = |e: &Element| -> Vec<String> {
            let mut out = Vec::new();
            for_each_part_including_masks(e, &mut |part| {
                if let Some(id) = &part.common().id {
                    out.push(id.clone());
                }
            });
            out
        };

        // 1. normalize_document normalizes rgba inside Mask.subtree
        let doc = crate::geometry::svg::svg_to_document(data["normalize_mask_svg"].as_str().unwrap());
        let host = doc.layers[0].children().unwrap()[0].as_ref();
        let mask = host.common().mask.as_ref().expect("host mask");
        let mut found_rect = false;
        for_each_part_including_masks(&mask.subtree, &mut |part| {
            if let Element::Rect(r) = part {
                found_rect = true;
                let fill = r.fill.as_ref().expect("mask rect fill");
                assert!((fill.color.alpha() - 1.0).abs() < 1e-6);
                assert!((fill.opacity - 0.5).abs() < 1e-6);
                let stroke = r.stroke.as_ref().expect("mask rect stroke");
                assert!((stroke.color.alpha() - 1.0).abs() < 1e-6);
                assert!((stroke.opacity - 0.25).abs() < 1e-6);
            }
        });
        assert!(found_rect);

        // Also TransformedElem.child and CompoundShape.operands in normalize_document
        let raw_rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::new(1.0, 0.0, 0.0, 0.5), opacity: 1.0 }),
            stroke: None,
            fill_gradient: None, stroke_gradient: None,
            common: CommonProps::default(),
        });
        let wrapped = Element::Live(crate::geometry::live::LiveVariant::Transformed(
            crate::geometry::live::TransformedElem::new(
                Rc::new(raw_rect.clone()),
                Transform::scale(2.0, 2.0),
                false,
            ),
        ));
        let comp = Element::Live(crate::geometry::live::LiveVariant::CompoundShape(
            crate::geometry::live::CompoundShape {
                operation: crate::geometry::live::CompoundOperation::Union,
                operands: vec![Rc::new(raw_rect)],
                fill: None,
                stroke: None,
                common: CommonProps::default(),
            },
        ));
        let norm_doc = normalize_document(&Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(wrapped), Rc::new(comp)],
                isolated_blending: false, knockout_group: false,
                color: None, prints: true, common: CommonProps::default(),
            })],
            ..Document::default()
        });
        let children = norm_doc.layers[0].children().unwrap();
        if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = children[0].as_ref()
            && let Element::Rect(r) = t.child.as_ref()
        {
            let f = r.fill.as_ref().unwrap();
            assert!((f.color.alpha() - 1.0).abs() < 1e-6 && (f.opacity - 0.5).abs() < 1e-6);
        } else {
            panic!("expected transformed rect");
        }
        if let Element::Live(crate::geometry::live::LiveVariant::CompoundShape(cs)) = children[1].as_ref()
            && let Element::Rect(r) = cs.operands[0].as_ref()
        {
            let f = r.fill.as_ref().unwrap();
            assert!((f.color.alpha() - 1.0).abs() < 1e-6 && (f.opacity - 0.5).abs() < 1e-6);
        } else {
            panic!("expected compound rect");
        }

        // 2a. canvas element first, mask duplicate cleared
        let d2a = crate::geometry::svg::svg_to_document(
            data["dedupe_canvas_then_mask_svg"].as_str().unwrap(),
        );
        let c2a = d2a.layers[0].children().unwrap();
        assert_eq!(c2a[0].common().id.as_deref(), Some("dup"));
        let mids2a = collect_ids(&c2a[1].common().mask.as_ref().unwrap().subtree);
        assert!(!mids2a.iter().any(|id| id == "dup"), "dup survived: {mids2a:?}");
        assert!(mids2a.iter().any(|id| id == "mg"));

        // 2b. mask first, later canvas duplicate cleared
        let d2b = crate::geometry::svg::svg_to_document(
            data["dedupe_mask_then_canvas_svg"].as_str().unwrap(),
        );
        let c2b = d2b.layers[0].children().unwrap();
        let mids2b = collect_ids(&c2b[0].common().mask.as_ref().unwrap().subtree);
        assert!(mids2b.iter().any(|id| id == "dup"));
        assert_eq!(c2b[1].common().id, None);

        // 2c. host and its own mask share id -> host keeps it, mask cleared
        let d2c = crate::geometry::svg::svg_to_document(
            data["dedupe_host_and_own_mask_svg"].as_str().unwrap(),
        );
        let c2c = d2c.layers[0].children().unwrap();
        assert_eq!(c2c[0].common().id.as_deref(), Some("same"));
        let mids2c = collect_ids(&c2c[0].common().mask.as_ref().unwrap().subtree);
        assert!(!mids2c.iter().any(|id| id == "same"), "same survived: {mids2c:?}");

        // 3. clear_ids & copy_selection clear ids inside mask subtree
        let d3 = crate::geometry::svg::svg_to_document(
            data["copy_and_paste_masked_svg"].as_str().unwrap(),
        );
        let all_doc_ids = d3.element_ids();
        assert!(all_doc_ids.contains("mhost") && all_doc_ids.contains("mg1") && all_doc_ids.contains("mr1"));
        let mut cleared = d3.layers[0].children().unwrap()[0].as_ref().clone();
        clear_ids(&mut cleared);
        assert!(collect_ids(&cleared).is_empty());

        let mut d3_sel = d3.clone();
        d3_sel.selection = vec![crate::document::document::ElementSelection::all(vec![0, 0])];
        let mut m3 = crate::document::model::Model::new(d3_sel, None);
        crate::document::controller::Controller::copy_selection(&mut m3, 10.0, 0.0);
        let copied = m3.document().layers[0].children().unwrap()[1].as_ref();
        assert!(collect_ids(copied).is_empty());

        // 4. paste renames mask ids so no duplicates exist
        let mut m4 = crate::document::model::Model::new(d3.clone(), None);
        let svg_payload = crate::geometry::svg::document_to_svg(&d3);
        assert!(crate::document::op_apply::apply_paste(&mut m4, &svg_payload, 20.0, false));
        let mut pasted_ids = Vec::new();
        for l in &m4.document().layers {
            pasted_ids.extend(collect_ids(l));
        }
        let uniq: std::collections::HashSet<&String> = pasted_ids.iter().collect();
        assert_eq!(pasted_ids.len(), uniq.len(), "duplicate ids after paste: {pasted_ids:?}");
        for want in ["mhost", "mg1", "mr1", "mhost-2", "mg1-2", "mr1-2"] {
            assert!(pasted_ids.iter().any(|id| id == want), "missing {want} in {pasted_ids:?}");
        }

        // 5. Order 345(g): dependency_index walks Mask.subtree for edges only
        // (mask-internal ids stay out of targetable, matching IdIndex), while
        // live copies inside a mask targeting a canvas element register rdeps
        // and trigger orphaned_references when the canvas target is deleted.
        let d5_mask_target = crate::geometry::svg::svg_to_document(
            data["mask_live_copy_svg"].as_str().unwrap(),
        );
        assert!(
            crate::document::id_index::rebuild_id_index(&d5_mask_target)
                .get(&"a".to_string())
                .is_none()
        );
        let idx5_mask = crate::document::dependency_index::dependency_index(&d5_mask_target);
        assert_eq!(idx5_mask.deps.get("c"), Some(&vec!["a".to_string()]));
        assert!(idx5_mask.rdeps.is_empty(), "mask-internal id 'a' must not be targetable");
        assert_eq!(idx5_mask.dangling, vec!["c".to_string()]);

        let d5_canvas_ref = crate::geometry::svg::svg_to_document(
            data["canvas_ref_to_mask_id_svg"].as_str().unwrap(),
        );
        assert!(
            crate::document::id_index::rebuild_id_index(&d5_canvas_ref)
                .get(&"a".to_string())
                .is_none()
        );
        let idx5_canvas = crate::document::dependency_index::dependency_index(&d5_canvas_ref);
        assert!(idx5_canvas.rdeps.is_empty(), "mask-internal id 'a' must not be targetable");
        assert_eq!(idx5_canvas.dangling, vec!["u".to_string()]);

        let d5 = crate::geometry::svg::svg_to_document(
            data["mask_live_copy_of_canvas_svg"].as_str().unwrap(),
        );
        let idx5 = crate::document::dependency_index::dependency_index(&d5);
        assert!(idx5.dangling.is_empty());
        assert_eq!(idx5.rdeps.get("a"), Some(&vec!["c".to_string()]));
        assert_eq!(
            crate::document::dependency_index::orphaned_references(&d5, &[vec![0, 0]]),
            vec!["c".to_string()]
        );
        assert!(
            crate::document::dependency_index::orphaned_references(&d5, &[vec![0, 0], vec![0, 1]])
                .is_empty()
        );
        let mut d5_sel = d5.clone();
        d5_sel.selection = vec![crate::document::document::ElementSelection::all(vec![0, 1])];
        let mut m5 = crate::document::model::Model::new(d5_sel, None);
        crate::document::controller::Controller::copy_selection(&mut m5, 0.0, 50.0);
        assert_eq!(
            crate::document::dependency_index::orphaned_references(m5.document(), &[vec![0, 0]]),
            vec!["/0/2/mask/1".to_string(), "c".to_string()]
        );
        assert_eq!(
            crate::document::dependency_index::orphaned_references(
                m5.document(),
                &[vec![0, 0], vec![0, 1]]
            ),
            vec!["/0/2/mask/1".to_string()]
        );
        assert!(
            crate::document::dependency_index::orphaned_references(
                m5.document(),
                &[vec![0, 0], vec![0, 1], vec![0, 2]]
            )
            .is_empty()
        );

        // 6. Order 345(a): pasting a shape (or group member) whose mask holds a
        // live copy brings its symbol master into an empty target, and renames
        // both master and mask live copy when the target already holds a
        // different symbol of that id.
        let collect_ref_targets = |e: &Element| -> Vec<String> {
            let mut out = Vec::new();
            for_each_part_including_masks(e, &mut |part| {
                if let Element::Live(crate::geometry::live::LiveVariant::Reference(r)) = part {
                    out.push(r.target.0.clone());
                }
            });
            out
        };
        for key in ["paste_mask_ref_shape_svg", "paste_mask_ref_group_member_svg"] {
            let payload = data[key].as_str().unwrap();
            // (i) empty target
            let empty_doc = Document {
                layers: vec![Element::Layer(LayerElem { prints: true,
                    children: vec![],
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                    common: CommonProps { name: Some("L".into()), ..Default::default() },
                })],
                ..Document::default()
            };
            let mut m_empty = crate::document::model::Model::new(empty_doc, None);
            assert!(
                crate::document::op_apply::apply_paste(&mut m_empty, payload, 24.0, false),
                "{key} empty paste failed"
            );
            let sym_ids: Vec<Option<&str>> =
                m_empty.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
            assert_eq!(sym_ids, vec![Some("msym")], "{key} empty symbols");
            let pasted_elem = m_empty.document().layers[0].children().unwrap().last().unwrap().as_ref();
            assert_eq!(collect_ref_targets(pasted_elem), vec!["msym".to_string()], "{key} empty refs");

            // (ii) target holding another symbol with id="msym"
            let conf_doc = crate::geometry::svg::svg_to_document(
                data["paste_mask_ref_conflict_target_svg"].as_str().unwrap(),
            );
            let mut m_conf = crate::document::model::Model::new(conf_doc, None);
            assert!(
                crate::document::op_apply::apply_paste(&mut m_conf, payload, 24.0, false),
                "{key} conflict paste failed"
            );
            let sym_ids_c: Vec<Option<&str>> =
                m_conf.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
            assert_eq!(sym_ids_c, vec![Some("msym"), Some("msym-2")], "{key} conflict symbols");
            let pasted_elem_c = m_conf.document().layers[0].children().unwrap().last().unwrap().as_ref();
            assert_eq!(collect_ref_targets(pasted_elem_c), vec!["msym-2".to_string()], "{key} conflict refs");
        }

        // Control: plain shape with unused symbol brings no symbol.
        let empty_ctrl = Document {
            layers: vec![Element::Layer(LayerElem { prints: true,
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            ..Document::default()
        };
        let mut m_plain = crate::document::model::Model::new(empty_ctrl, None);
        assert!(crate::document::op_apply::apply_paste(
            &mut m_plain,
            data["paste_plain_shape_with_unused_sym_svg"].as_str().unwrap(),
            24.0,
            false,
        ));
        assert!(m_plain.document().symbols.is_empty());

        // 7. Order 345(c) & (i): Scale Strokes OFF live copy whose original wears
        // a mask with an id parses its non-identity matrix and clears mask ids on
        // the drawn stand-in so the saved SVG holds that id once.
        let d7 = crate::geometry::svg::svg_to_document(
            data["scale_strokes_off_ref_masked_svg"].as_str().unwrap(),
        );
        if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t7)) =
            d7.layers[0].children().unwrap()[1].as_ref()
        {
            assert!((t7.matrix.a - 2.0).abs() < 1e-6 && (t7.matrix.d - 2.0).abs() < 1e-6,
                    "expected non-identity scale matrix, got {:?}", t7.matrix);
        } else {
            panic!("expected TransformedElem at [0, 1]");
        }
        let saved7 = crate::geometry::svg::document_to_svg(&d7);
        assert_eq!(saved7.matches(r#"id="mid""#).count(), 1, "expected id=\"mid\" once:\n{saved7}");

        // 8. Order 345(h) & (j): settle_names brings a symbol whose mask holds
        // the referenced id into both an empty target and a target holding a
        // DIFFERENT element of that id inside a mask (is_the_documents walks masks).
        let empty_sym_doc = Document {
            layers: vec![Element::Layer(LayerElem { prints: true,
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            ..Document::default()
        };
        let mut m_sym_empty = crate::document::model::Model::new(empty_sym_doc, None);
        assert!(crate::document::op_apply::apply_paste(
            &mut m_sym_empty,
            data["paste_ref_to_symbol_mask_id_svg"].as_str().unwrap(),
            10.0,
            false,
        ));
        let sym_empty_ids: Vec<Option<&str>> =
            m_sym_empty.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
        assert_eq!(sym_empty_ids, vec![Some("sym_host")]);

        let conf_sym_doc = crate::geometry::svg::svg_to_document(
            data["paste_ref_to_symbol_mask_id_conflict_target_svg"].as_str().unwrap(),
        );
        let mut m_sym_conf = crate::document::model::Model::new(conf_sym_doc, None);
        assert!(crate::document::op_apply::apply_paste(
            &mut m_sym_conf,
            data["paste_ref_to_symbol_mask_id_svg"].as_str().unwrap(),
            10.0,
            false,
        ));
        let sym_conf_ids: Vec<Option<&str>> =
            m_sym_conf.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
        assert_eq!(sym_conf_ids, vec![Some("sym_host")]);
        let sym_mask_ids = collect_ids(
            &m_sym_conf.document().symbols[0].common().mask.as_ref().unwrap().subtree,
        );
        assert_eq!(sym_mask_ids, vec!["inner_mid-2".to_string()]);
        let pasted_u = m_sym_conf.document().layers[0].children().unwrap().last().unwrap().as_ref();
        assert_eq!(collect_ref_targets(pasted_u), vec!["inner_mid-2".to_string()]);

        // 9. Order 345(j): copy side (selection_clipboard_svg / originals_needed)
        // brings symbol masters referenced from inside a selected shape's mask.
        let mut d_copy = crate::geometry::svg::svg_to_document(
            data["paste_mask_ref_shape_svg"].as_str().unwrap(),
        );
        d_copy.selection = vec![crate::document::document::ElementSelection::all(vec![0, 0])];
        let clip_svg = crate::document::op_apply::selection_clipboard_svg(&d_copy)
            .expect("clipboard SVG for masked live copy");
        assert!(clip_svg.contains(r#"id="msym""#), "clipboard omitted mask symbol:\n{clip_svg}");
        let empty_clip_doc = Document {
            layers: vec![Element::Layer(LayerElem { prints: true,
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            ..Document::default()
        };
        let mut m_clip = crate::document::model::Model::new(empty_clip_doc, None);
        assert!(crate::document::op_apply::apply_paste(&mut m_clip, &clip_svg, 10.0, false));
        let clip_syms: Vec<Option<&str>> =
            m_clip.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
        assert_eq!(clip_syms, vec![Some("msym")]);

        // 10. Order 345(j): pasting a Layer whose id is named from inside a mask
        // with preserve_layers=false wraps the layer as a Group keeping that id.
        let empty_lyr_doc = Document {
            layers: vec![Element::Layer(LayerElem { prints: true,
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            ..Document::default()
        };
        let mut m_lyr = crate::document::model::Model::new(empty_lyr_doc, None);
        assert!(crate::document::op_apply::apply_paste(
            &mut m_lyr,
            data["paste_layer_named_from_mask_svg"].as_str().unwrap(),
            10.0,
            false,
        ));
        let has_lyr_group = m_lyr.document().layers[0].children().unwrap().iter().any(|c| {
            matches!(c.as_ref(), Element::Group(g) if g.common.id.as_deref() == Some("lyr_target"))
        });
        assert!(has_lyr_group, "expected Group id='lyr_target'");

        // 11. Order 350: pasting a symbol that holds a dangling live copy
        // (directly or inside its mask) into another page holding the same
        // symbol reuses it instead of doubling it to msym-2.
        for key in [
            "paste_symbol_with_dangling_ref_svg",
            "paste_symbol_whose_mask_has_dangling_ref_svg",
        ] {
            let payload = data[key].as_str().unwrap();
            let mut m_dang = crate::document::model::Model::new(
                crate::geometry::svg::svg_to_document(payload),
                None,
            );
            assert!(
                crate::document::op_apply::apply_paste(&mut m_dang, payload, 24.0, false),
                "{key} paste failed",
            );
            let sym_ids_d: Vec<Option<&str>> =
                m_dang.document().symbols.iter().map(|s| s.common().id.as_deref()).collect();
            assert_eq!(sym_ids_d, vec![Some("msym")], "{key} doubled symbol");
            let pasted_d =
                m_dang.document().layers[0].children().unwrap().last().unwrap().as_ref();
            assert_eq!(collect_ref_targets(pasted_d), vec!["msym".to_string()], "{key} target");
        }
    }
}
