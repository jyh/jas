//! Document-aware evaluator primitives.
//!
//! Tools written in YAML call functions like `hit_test(x, y)` or
//! `selection_contains(path)` that need access to the current
//! document. The pure expression evaluator (`expr_eval.rs`) can't
//! carry a Document through its signature without rippling lifetimes
//! throughout, so we stash the document in a thread-local for the
//! duration of a tool dispatch.
//!
//! Mirrors `registerDocumentPrimitives` in
//! `jas_flask/static/js/engine/tools.mjs`. The JS engine mutates a
//! `PRIMITIVES` dict before each dispatch and restores the prior
//! entries after; we do the moral equivalent with a `RefCell<Option<Document>>`
//! guarded by [`DocGuard`] so nested registrations nest safely and
//! never leak past a dispatch's end.
//!
//! Primitives return `Value::Null` (or a sensible zero — e.g.
//! `Value::Bool(false)`) when no document has been registered, so
//! evaluating a tool expression outside a dispatch context degrades
//! gracefully rather than panicking.

use std::cell::RefCell;

use super::expr_types::Value;
use crate::document::document::Document;
use crate::document::id_index::DocResolver;

thread_local! {
    static CURRENT_DOC: RefCell<Option<Document>> = const { RefCell::new(None) };
    static CURRENT_ZOOM: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// Guard returned by [`register_document`]. Dropping it restores the
/// previously registered document (usually `None`). Because restoration
/// happens in `Drop`, early returns and panics in the dispatch body
/// still run the cleanup.
pub struct DocGuard {
    prior: Option<Document>,
    prior_zoom: f64,
}

impl Drop for DocGuard {
    fn drop(&mut self) {
        let prior = self.prior.take();
        CURRENT_DOC.with(|c| *c.borrow_mut() = prior);
        CURRENT_ZOOM.with(|c| c.set(self.prior_zoom));
    }
}

/// Install `doc` as the current dispatch's document. Returns a guard
/// whose `Drop` restores the previous document. Safe to nest: each
/// call saves the outer document in its guard and restores on drop.
pub fn register_document(doc: Document) -> DocGuard {
    register_document_at(doc, 1.0)
}

/// [`register_document`] for a document seen at `zoom`: how near a click must
/// be is a distance on the screen (`hit_law::tolerance`).
pub fn register_document_at(doc: Document, zoom: f64) -> DocGuard {
    let prior = CURRENT_DOC.with(|c| c.replace(Some(doc)));
    let prior_zoom = CURRENT_ZOOM.with(|c| c.replace(if zoom > 0.0 { zoom } else { 1.0 }));
    DocGuard { prior, prior_zoom }
}

/// The zoom of the registered document's view, 1 when none was named.
pub(crate) fn current_zoom() -> f64 {
    CURRENT_ZOOM.with(|c| c.get())
}

/// Peek at the registered document without cloning. Returns `None`
/// when no dispatch is active. Primarily intended for the primitive
/// implementations in this module.
fn with_doc<F, R>(default: R, f: F) -> R
where
    F: FnOnce(&Document) -> R,
{
    CURRENT_DOC.with(|c| match &*c.borrow() {
        Some(doc) => f(doc),
        None => default,
    })
}

/// `hit_test(x, y)` → `Path | null`. Returns `[li, ci]` of the topmost
/// unlocked, visible layer child whose PAINTED geometry is under the
/// point. The law is [`super::hit_law`] (SELECTION_TOOL.md § Hit test:
/// painted geometry); a group is hit when any child is.
///
/// This is the "flat" variant — stops at direct layer children without
/// recursing into groups. Selection tool uses it because it wants to
/// select whole groups on click. For the per-element-through-groups
/// behavior (used by InteriorSelection), see [`hit_test_deep`].
pub fn hit_test(x: f64, y: f64) -> Value {
    use super::hit_law;
    use crate::geometry::element::Visibility;
    with_doc(Value::Null, |doc| {
        let resolver = DocResolver::new(doc);
        // Top-down over LAYERS too, not just over each layer's children: the
        // last layer in document order paints last, so it is the one under
        // the cursor. Mirrors JasSwift `docHitTest` and the live reference
        // `workspace_interpreter/doc_primitives.hit_test`.
        for (li, layer) in doc.layers.iter().enumerate().rev() {
            // A locked layer makes its whole subtree non-interactable by
            // inheritance (the lock is NOT materialized onto children).
            let Some(vis) = hit_law::blocks_hit(layer, Visibility::Preview) else {
                continue;
            };
            let Some((lx, ly)) = hit_law::to_local(layer, x, y) else {
                continue;
            };
            let to_doc = layer.transform();
            if let Some(children) = layer.children() {
                // Top-down: last-drawn element is hit first.
                for (ci, child) in children.iter().enumerate().rev() {
                    if hit_law::painted_hit_in(child, lx, ly, vis, &resolver, to_doc) {
                        return Value::Path(vec![li, ci]);
                    }
                }
            }
        }
        Value::Null
    })
}

/// `hit_test(x, y, root)`: the same scan over the children of the container
/// AT `root` (the innermost isolation entry, G11, STATUS-jas row 73),
/// returning `root + [i]`. The descent composes each ancestor's visibility cap
/// and transform as the layer step does. `Null` outside the root, on a
/// non-container, or when `root` does not resolve. Twin of the reference's
/// `doc_primitives.hit_test(x, y, root)` and Swift's `docHitTest(_:_:root:)`;
/// pinned by `test_fixtures/layers/hit_test_root.json`.
pub fn hit_test_root(x: f64, y: f64, root: &[usize]) -> Value {
    use super::hit_law;
    use crate::geometry::element::Visibility;
    with_doc(Value::Null, |doc| {
        let Some(&first) = root.first() else { return Value::Null };
        let Some(mut cur) = doc.layers.get(first) else { return Value::Null };
        let Some(mut vis) = hit_law::blocks_hit(cur, Visibility::Preview) else { return Value::Null };
        let Some(mut local) = hit_law::to_local(cur, x, y) else { return Value::Null };
        let mut to_doc = cur.transform().cloned();
        for &idx in &root[1..] {
            let Some(next) = cur.children().and_then(|k| k.get(idx)) else { return Value::Null };
            cur = next.as_ref();
            let Some(v) = hit_law::blocks_hit(cur, vis) else { return Value::Null };
            let Some(l) = hit_law::to_local(cur, local.0, local.1) else { return Value::Null };
            vis = v;
            local = l;
            to_doc = hit_law::compose_to_doc(to_doc.as_ref(), cur.transform());
        }
        let Some(children) = cur.children() else { return Value::Null };
        let resolver = DocResolver::new(doc);
        for (ci, child) in children.iter().enumerate().rev() {
            if hit_law::painted_hit_in(child, local.0, local.1, vis, &resolver, to_doc.as_ref()) {
                let mut p = root.to_vec();
                p.push(ci);
                return Value::Path(p);
            }
        }
        Value::Null
    })
}

/// `hit_test_deep(x, y)` → `Path | null`. Recurses into groups so the
/// returned path points at the deepest PAINTED leaf under the cursor.
pub fn hit_test_deep(x: f64, y: f64) -> Value {
    use super::hit_law;
    use crate::geometry::element::Visibility;
    with_doc(Value::Null, |doc| {
        let resolver = DocResolver::new(doc);
        // Top-down over LAYERS too — see the note in `hit_test`.
        for (li, layer) in doc.layers.iter().enumerate().rev() {
            if let Some(path) = hit_law::deep_hit(layer, vec![li], x, y, Visibility::Preview, &resolver) {
                return Value::Path(path);
            }
        }
        Value::Null
    })
}

/// `hit_test_deep(x, y, true)` → `Path | null`. Same as [`hit_test_deep`],
/// except locked elements and containers remain hittable while hidden ones
/// stay excluded (Eyedropper source sampling, row 896).
pub fn hit_test_deep_including_locked(x: f64, y: f64) -> Value {
    use super::hit_law;
    use crate::geometry::element::Visibility;
    with_doc(Value::Null, |doc| {
        let resolver = DocResolver::new(doc);
        for (li, layer) in doc.layers.iter().enumerate().rev() {
            if let Some(path) = hit_law::deep_hit_including_locked(
                layer, vec![li], x, y, Visibility::Preview, &resolver,
            ) {
                return Value::Path(path);
            }
        }
        Value::Null
    })
}

/// `selection_contains(path)` → `bool`. True iff the given path is
/// currently selected.
/// `is_group(path)`: whether the registered document resolves `path` to a
/// Group (G11; a Layer is not one). Pinned by `hit_test_root.json`'s
/// `is_group_cases`.
pub fn is_group(arg: &Value) -> Value {
    let Value::Path(path) = arg else { return Value::Bool(false) };
    with_doc(Value::Bool(false), |doc| {
        let Some(&first) = path.first() else { return Value::Bool(false) };
        let Some(mut cur) = doc.layers.get(first) else { return Value::Bool(false) };
        for &idx in &path[1..] {
            let Some(next) = cur.children().and_then(|k| k.get(idx)) else { return Value::Bool(false) };
            cur = next.as_ref();
        }
        Value::Bool(matches!(cur, crate::geometry::element::Element::Group(_)))
    })
}

pub fn selection_contains(arg: &Value) -> Value {
    let target: Vec<usize> = match arg {
        Value::Path(p) => p.clone(),
        _ => return Value::Bool(false),
    };
    with_doc(Value::Bool(false), |doc| {
        let found = doc.selection.iter().any(|es| es.path == target);
        Value::Bool(found)
    })
}

/// `selection_empty()` → `bool`. True iff the current selection is
/// empty (or no document is registered).
pub fn selection_empty() -> Value {
    with_doc(Value::Bool(true), |doc| Value::Bool(doc.selection.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem,
    };

    /// G11 (STATUS-jas row 73): `hit_test(x, y, root)` against the shared
    /// fixture the reference and Swift read
    /// (`test_fixtures/layers/hit_test_root.json`), through the expression.
    #[test]
    fn hit_test_with_a_root_matches_the_shared_fixture() {
        use crate::interpreter::expr_types::Value as EV;
        let raw = include_str!(concat!("../../../test_fixtures/", "layers/hit_test_root.json"));
        let fx: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 10, "the fixture is not vacuous");
        let doc = crate::geometry::test_json::test_json_to_document(&fx["document"].to_string());
        let _g = register_document(doc);
        let empty = serde_json::json!({});
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let root = match c["root"].as_array() {
                Some(r) => format!("path({})", r.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ")),
                None => "null".to_string(),
            };
            let got = crate::interpreter::expr::eval(&format!("hit_test({}, {}, {root})", c["x"], c["y"]), &empty);
            let want = match c["expected"].as_array() {
                Some(p) => EV::Path(p.iter().map(|i| i.as_u64().unwrap() as usize).collect()),
                None => EV::Null,
            };
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn is_group_matches_the_shared_fixture() {
        use crate::interpreter::expr_types::Value as EV;
        let raw = include_str!(concat!("../../../test_fixtures/", "layers/hit_test_root.json"));
        let fx: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = fx["is_group_cases"].as_array().unwrap();
        assert!(cases.len() >= 5, "the fixture is not vacuous");
        let doc = crate::geometry::test_json::test_json_to_document(&fx["document"].to_string());
        let _g = register_document(doc);
        for c in cases {
            let p = c["path"].as_array().unwrap().iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
            let got = crate::interpreter::expr::eval(&format!("is_group(path({p}))"), &serde_json::json!({}));
            assert_eq!(got, EV::Bool(c["expected"].as_bool().unwrap()), "{}", c["name"]);
        }
    }

    fn doc_with_rect() -> Document {
        let rect = Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        }
    }

    #[test]
    fn hit_test_without_registered_doc_is_null() {
        // Outside any dispatch, primitives return null/false.
        assert_eq!(hit_test(15.0, 15.0), Value::Null);
    }

    #[test]
    fn hit_test_hits_element_inside_bounds() {
        let _g = register_document(doc_with_rect());
        let result = hit_test(15.0, 15.0);
        assert_eq!(result, Value::Path(vec![0, 0]));
    }

    #[test]
    fn hit_test_returns_group_path_when_clicking_child_rect() {
        // Layer 0 contains Group 0 which contains a Rect at (10,10,20,20).
        // Selection-tool hit_test stops at direct layer children — so
        // clicking inside the rect's bounds must return the GROUP path
        // (not the deeper rect path; that's hit_test_deep's job).
        use crate::geometry::element::GroupElem;
        let rect = Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0, selection: Vec::new(),
            ..Document::default()
        };
        let _g = register_document(doc);
        // Click inside the rect's bounds.
        let hit = hit_test(15.0, 15.0);
        assert_eq!(
            hit, Value::Path(vec![0, 0]),
            "click inside group's child rect should return the group path \
             (layer 0 → group 0); got {:?}", hit,
        );
    }

    #[test]
    fn hit_test_misses_element_outside_bounds() {
        let _g = register_document(doc_with_rect());
        assert_eq!(hit_test(100.0, 100.0), Value::Null);
    }

    #[test]
    fn hit_test_returns_null_for_non_number_args() {
        // This is a property of the caller in expr_eval, not this module,
        // but document the behavior: the primitive itself only receives
        // f64s; arg-type validation happens at the evaluator match arm.
        let _g = register_document(doc_with_rect());
        let _ = hit_test(15.0, 15.0); // just confirm no panic on valid
    }

    #[test]
    fn guard_drop_restores_prior_state() {
        // Outer registration.
        let _outer = register_document(doc_with_rect());
        assert_eq!(hit_test(15.0, 15.0), Value::Path(vec![0, 0]));
        {
            // Inner scope: register a fresh (empty) doc.
            let _inner = register_document(Document::default());
            // Empty doc has no elements to hit.
            assert_eq!(hit_test(15.0, 15.0), Value::Null);
        }
        // After inner scope drops, outer doc is restored.
        assert_eq!(hit_test(15.0, 15.0), Value::Path(vec![0, 0]));
    }

    #[test]
    fn guard_drop_clears_when_no_prior() {
        {
            let _g = register_document(doc_with_rect());
            assert_eq!(hit_test(15.0, 15.0), Value::Path(vec![0, 0]));
        }
        // Back to None after the guard drops.
        assert_eq!(hit_test(15.0, 15.0), Value::Null);
    }

    #[test]
    fn selection_contains_returns_false_without_doc() {
        assert_eq!(
            selection_contains(&Value::Path(vec![0, 0])),
            Value::Bool(false),
        );
    }

    #[test]
    fn selection_contains_returns_false_for_non_path_arg() {
        let _g = register_document(doc_with_rect());
        assert_eq!(
            selection_contains(&Value::Number(0.0)),
            Value::Bool(false),
        );
    }

    #[test]
    fn selection_contains_finds_selected_path() {
        let mut doc = doc_with_rect();
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        let _g = register_document(doc);
        assert_eq!(
            selection_contains(&Value::Path(vec![0, 0])),
            Value::Bool(true),
        );
        assert_eq!(
            selection_contains(&Value::Path(vec![0, 1])),
            Value::Bool(false),
        );
    }

    #[test]
    fn selection_empty_without_doc_is_true() {
        assert_eq!(selection_empty(), Value::Bool(true));
    }

    #[test]
    fn selection_empty_reflects_document_selection() {
        let mut doc = doc_with_rect();
        let _g = register_document(doc.clone());
        assert_eq!(selection_empty(), Value::Bool(true));
        drop(_g);

        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        let _g2 = register_document(doc);
        assert_eq!(selection_empty(), Value::Bool(false));
    }

    // ── Integration: primitives dispatch through the evaluator ──────

    use super::super::expr::eval;

    #[test]
    fn evaluator_dispatches_hit_test_during_registered_dispatch() {
        let _g = register_document(doc_with_rect());
        // hit_test(15, 15) — point inside the rect at (10,10,20,20).
        // Path values round-trip through serde_json as {"__path__":[...]}.
        let v = eval("hit_test(15, 15)", &serde_json::json!({}));
        assert_eq!(v, Value::Path(vec![0, 0]));
    }

    #[test]
    fn evaluator_dispatches_hit_test_miss_returns_null() {
        let _g = register_document(doc_with_rect());
        let v = eval("hit_test(100, 100)", &serde_json::json!({}));
        assert_eq!(v, Value::Null);
    }

    #[test]
    fn evaluator_returns_null_for_hit_test_outside_dispatch() {
        // No registered document → null.
        let v = eval("hit_test(15, 15)", &serde_json::json!({}));
        assert_eq!(v, Value::Null);
    }

    #[test]
    fn evaluator_dispatches_selection_contains() {
        let mut doc = doc_with_rect();
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        let _g = register_document(doc);
        // path(0, 0) constructs a Path value via the evaluator, which
        // selection_contains consumes. path() is an existing primitive
        // in expr_eval.rs.
        let yes = eval("selection_contains(path(0, 0))", &serde_json::json!({}));
        assert_eq!(yes, Value::Bool(true));
        let no = eval("selection_contains(path(0, 1))", &serde_json::json!({}));
        assert_eq!(no, Value::Bool(false));
    }

    #[test]
    fn evaluator_dispatches_selection_empty() {
        let _g = register_document(doc_with_rect());
        let v = eval("selection_empty()", &serde_json::json!({}));
        assert_eq!(v, Value::Bool(true));
    }

    #[test]
    fn evaluator_hit_test_with_non_number_args_returns_null() {
        let _g = register_document(doc_with_rect());
        // "abc" is a string literal; hit_test returns null when args
        // aren't numbers.
        let v = eval("hit_test(\"abc\", 15)", &serde_json::json!({}));
        assert_eq!(v, Value::Null);
    }

    #[test]
    fn evaluator_let_binding_captures_hit_test_result() {
        // Mirrors the selection.yaml pattern:
        //   let: { hit: "hit_test(event.x, event.y)" }
        //   in:  [ ... use hit ... ]
        // Here we exercise the let-form directly via the evaluator's
        // scope by evaluating `hit_test` with event-scope values.
        let _g = register_document(doc_with_rect());
        let ctx = serde_json::json!({
            "event": { "x": 15, "y": 15 }
        });
        let v = eval("hit_test(event.x, event.y)", &ctx);
        assert_eq!(v, Value::Path(vec![0, 0]));
    }

    #[test]
    fn evaluator_hit_test_deep_include_locked_arg() {
        use crate::geometry::element::{GroupElem, Visibility};
        let unlocked = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let locked_self = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps { locked: true, ..Default::default() },
            fill_gradient: None,
            stroke_gradient: None,
        });
        let locked_group = Element::Group(GroupElem {
            children: vec![std::rc::Rc::new(Element::Rect(RectElem {
                x: 30.0, y: 0.0, width: 20.0, height: 20.0,
                rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)),
                stroke: None,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { locked: true, ..Default::default() },
        });
        let hidden = Element::Rect(RectElem {
            x: 60.0, y: 0.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps { visibility: Visibility::Invisible, ..Default::default() },
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer1 = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(unlocked),
                std::rc::Rc::new(locked_self),
                std::rc::Rc::new(locked_group),
                std::rc::Rc::new(hidden),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L1".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let layer2 = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Rect(RectElem {
                x: 90.0, y: 0.0, width: 20.0, height: 20.0,
                rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)),
                stroke: None,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L2".to_string()), locked: true, ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer1, layer2],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        let _g = register_document(doc);
        let empty = serde_json::json!({});
        assert_eq!(eval("hit_test_deep(10, 10)", &empty), Value::Path(vec![0, 0]));
        assert_eq!(eval("hit_test_deep(10, 10, false)", &empty), Value::Path(vec![0, 0]));
        assert_eq!(eval("hit_test_deep(10, 10, null)", &empty), Value::Path(vec![0, 0]));
        assert_eq!(eval("hit_test_deep(10, 10, true)", &empty), Value::Path(vec![0, 1]));
        assert_eq!(eval("hit_test_deep(40, 10, true)", &empty), Value::Path(vec![0, 2, 0]));
        assert_eq!(eval("hit_test_deep(100, 10, true)", &empty), Value::Path(vec![1, 0]));
        assert_eq!(eval("hit_test_deep(70, 10, true)", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(10, 10, 1)", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(10, 10, \"true\")", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(10, 10, true, false)", &empty), Value::Null);
    }

    #[test]
    fn evaluator_hit_test_deep_include_locked_transformed_kept_stroke_child() {
        use crate::geometry::element::{Transform, Visibility};
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let locked_child = Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps { locked: true, ..Default::default() },
            fill_gradient: None,
            stroke_gradient: None,
        });
        let locked_wrapped = Element::Live(LiveVariant::Transformed(TransformedElem::new(
            std::rc::Rc::new(locked_child),
            Transform::scale(2.0, 2.0),
            false,
        )));
        let hidden_child = Element::Rect(RectElem {
            x: 50.0, y: 10.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps {
                locked: true,
                visibility: Visibility::Invisible,
                ..Default::default()
            },
            fill_gradient: None,
            stroke_gradient: None,
        });
        let hidden_wrapped = Element::Live(LiveVariant::Transformed(TransformedElem::new(
            std::rc::Rc::new(hidden_child),
            Transform::scale(2.0, 2.0),
            false,
        )));
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![
                    std::rc::Rc::new(locked_wrapped),
                    std::rc::Rc::new(hidden_wrapped),
                ],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps { name: Some("L1".to_string()), ..Default::default() },
                color: None, prints: true,
            })],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        let _g = register_document(doc);
        let empty = serde_json::json!({});
        assert_eq!(eval("hit_test_deep(40, 40)", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(40, 40, false)", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(40, 40, null)", &empty), Value::Null);
        assert_eq!(eval("hit_test_deep(40, 40, true)", &empty), Value::Path(vec![0, 0]));
        assert_eq!(eval("hit_test_deep(120, 40, true)", &empty), Value::Null);
    }
}
