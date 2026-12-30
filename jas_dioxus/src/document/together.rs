//! An original and its live copies, moved together.
//!
//! A live copy draws its original through its own transform, so it goes along
//! when the original moves. One that is moved as well as its original would go
//! twice as far, and a pair would come apart (SYMBOLS.md §7, Move). Whatever
//! moves several things at once ([`Moves::of`] them, before any is moved) then
//! passes each through [`Moves::settle`], and everything goes exactly as far as
//! it was asked to.
//!
//! When the original goes by `d` and the copy is to go by `c`, the copy's
//! transform T becomes `c · T · d⁻¹`: its place takes `c`, and gives back T's
//! linear part of `d`. For a copy that is only elsewhere, and goes with its
//! original, that is T as it was.

use crate::document::document::{Document, ElementPath};
use crate::document::evaluated_bounds::accumulated_transform;
use crate::geometry::element::{for_each_part, for_each_part_mut, Element, Transform};
use crate::document::id_index::DocResolver;
use crate::geometry::live::{ElementRef, ElementResolver, LiveVariant, ReferenceElem};
use std::collections::HashMap;

/// How far each named thing goes, as its own parent sees it. Empty where no
/// moved thing is, or holds, a live copy: there is nothing to give back.
#[derive(Default)]
pub struct Moves(HashMap<String, (f64, f64)>);

/// A vector of the parent's, inside `frame`; as it is where there is no
/// inverse, as the movers take it.
fn inside(frame: Option<&Transform>, (dx, dy): (f64, f64)) -> (f64, f64) {
    match frame.and_then(Transform::inverse) {
        Some(inv) => (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy),
        None => (dx, dy),
    }
}

/// How far a copy goes when its original goes by (dx, dy): as its own
/// transform, and the instance's, turn that.
fn brings(r: &ReferenceElem, dx: f64, dy: f64) -> (f64, f64) {
    let own = r.common.transform.unwrap_or_default();
    let all = r.transform.map_or(own, |t| own.multiply(&t));
    (all.a * dx + all.c * dy, all.b * dx + all.d * dy)
}

impl Moves {
    /// The moves of whole elements, each with how far it goes as its parent
    /// sees it.
    pub fn of<'a>(moved: impl Iterator<Item = (&'a Element, (f64, f64))>) -> Moves {
        let moved: Vec<_> = moved.collect();
        let mut copies = false;
        for (e, _) in &moved { for_each_part(e, &mut |p| copies |= matches!(p, Element::Live(LiveVariant::Reference(_)))); }
        let mut out = Moves::default();
        if copies { for (e, by) in moved { out.note(e, by); } }
        out
    }

    /// The moves of the elements at `paths`, each with how far it goes on the
    /// PAGE.
    pub fn on_page<'a>(doc: &Document, moved: impl Iterator<Item = (&'a ElementPath, (f64, f64))>) -> Moves {
        let moved: Vec<_> = moved.filter_map(|(path, by)| {
            Some((doc.get_element(path)?, inside(accumulated_transform(doc, path, false).as_ref(), by)))
        }).collect();
        let mut out = Moves::of(moved.iter().copied());
        if !out.0.is_empty() {
            let here = DocResolver::new(doc);
            for (e, _) in moved { for_each_part(e, &mut |p| if let Element::Live(LiveVariant::Reference(r)) = p { out.follow(&r.target, &here, &mut Vec::new()); }); }
        }
        out
    }

    /// How far `name` goes. A copy that is not moved itself goes along with its
    /// original, so a copy of that one has that to give back.
    fn follow(&mut self, name: &ElementRef, here: &DocResolver, seen: &mut Vec<ElementRef>) -> Option<(f64, f64)> {
        if let Some(by) = self.0.get(&name.0) { return Some(*by); }
        if seen.contains(name) { return None; }
        seen.push(name.clone());
        let resolved = here.resolve(name)?;
        let mut cur: &Element = &*resolved;
        let mut wrappers: Vec<&crate::geometry::live::TransformedElem> = Vec::new();
        while let Element::Live(LiveVariant::Transformed(t)) = cur {
            wrappers.push(t);
            cur = &*t.child;
        }
        let Element::Live(LiveVariant::Reference(r)) = cur else { return None };
        let (dx, dy) = self.follow(&r.target, here, seen)?;
        let mut by = brings(r, dx, dy);
        for w in wrappers.into_iter().rev() {
            let m = w.matrix;
            by = (m.a * by.0 + m.c * by.1, m.b * by.0 + m.d * by.1);
            if let Some(own) = w.common.transform {
                by = (own.a * by.0 + own.c * by.1, own.b * by.0 + own.d * by.1);
            }
        }
        self.0.insert(name.0.clone(), by);
        Some(by)
    }

    /// What a live copy can name and what is moved: the element and, in a
    /// container or a compound shape, what is in it. The child of a transformed
    /// element stays where it is: its matrix is moved.
    fn note(&mut self, e: &Element, by: (f64, f64)) {
        if let Some(id) = &e.common().id { self.0.entry(id.clone()).or_insert(by); }
        let parts = match e {
            Element::Live(LiveVariant::CompoundShape(cs)) => &cs.operands,
            _ => match e.children() { Some(children) => children, None => return },
        };
        let by = inside(e.transform(), by);
        for p in parts { self.note(p, by); }
    }

    /// Give back, in every live copy that `e`, already moved, is or holds, what
    /// its original brings it.
    pub fn settle(&self, e: &mut Element) {
        if self.0.is_empty() { return; }
        for_each_part_mut(e, &mut |part| {
            let Element::Live(LiveVariant::Reference(r)) = part else { return };
            let Some((dx, dy)) = self.0.get(&r.target.0) else { return };
            let (bx, by) = brings(r, *dx, *dy);
            let back = r.common.transform.unwrap_or_default().translated(-bx, -by);
            r.common.transform = (back != Transform::IDENTITY).then_some(back);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::controller::Controller;
    use crate::document::document::ElementSelection;
    use crate::document::evaluated_bounds::element_box_on_page;
    use crate::document::model::Model;
    use crate::geometry::svg::svg_to_document;

    fn eight_things() -> Document { svg_to_document(include_str!("../../../test_fixtures/svg/originals_and_copies.svg")) }

    /// Where each member of the first layer is drawn on the page.
    fn boxes(d: &Document) -> Vec<(f64, f64, f64, f64)> {
        let r = DocResolver::new(d);
        (0..d.layers[0].children().unwrap().len())
            .map(|i| element_box_on_page(d, &[0, i], &r, Element::geometric_bounds).expect("each draws something")).collect()
    }

    /// Align puts an original and its copies on one edge, and a second press
    /// finds them there.
    #[test]
    fn align_puts_copies_where_it_puts_originals() {
        use crate::interpreter::align_host::{apply_align_operation, AlignInput, AlignOutcome, AlignTo};
        let input = AlignInput { align_to: AlignTo::Selection, key_object_path: None, distribute_spacing: 0.0, use_preview_bounds: false, artboard_selection: vec![] };
        let mut doc = eight_things();
        doc.selection = [0, 1, 2, 6, 7].map(|i| ElementSelection::all(vec![0, i])).into();
        let mut model = Model::new(doc, None);
        for (op, edge) in [("align_bottom", (|b| b.1 + b.3) as fn(&(f64, f64, f64, f64)) -> f64), ("align_right", |b| b.0 + b.2)] {
            assert!(matches!(apply_align_operation(&mut model, op, &input), AlignOutcome::Moved(_)), "{op}");
            let at = boxes(model.document());
            for i in [1, 2, 6, 7] { assert!((edge(&at[i]) - edge(&at[0])).abs() < 1e-9, "{op}: {i} at {at:?}"); }
            assert!(matches!(apply_align_operation(&mut model, op, &input), AlignOutcome::Unchanged), "{op} again");
        }
    }

    /// A corner of the original moved is no move of the original: its copy,
    /// dragged whole, goes as far as it is dragged.
    #[test]
    fn a_corner_of_an_original_brings_its_copy_nothing() {
        let mut doc = eight_things();
        doc.selection = vec![ElementSelection::partial(vec![0, 0], [0]), ElementSelection::all(vec![0, 1])];
        let mut model = Model::new(doc, None);
        Controller::move_selection(&mut model, 12.0, -7.0);
        let copy = model.document().get_element(&vec![0, 1]).unwrap().transform().copied();
        assert_eq!(copy, Some(Transform { e: 42.0, f: -7.0, ..Transform::IDENTITY }));
    }

    /// An artboard carries a pair as it carries two shapes.
    #[test]
    fn an_artboard_carries_copies_with_their_originals() {
        use crate::interpreter::{effects::run_effects, state_store::StateStore};
        let mut doc = eight_things();
        let mut page = crate::document::artboard::Artboard::default_with_id("aaa00001".into());
        (page.x, page.y, page.width, page.height) = (-50.0, -50.0, 900.0, 900.0);
        doc.artboards = vec![page];
        let before = boxes(&doc);
        let mut model = Model::new(doc, None);
        model.capture_preview_snapshot();
        let mut store = StateStore::new();
        store.set_tool("artboard", "hit_artboard_id", serde_json::json!("aaa00001"));
        let drag = serde_json::json!({"press_x": "0", "press_y": "0", "cursor_x": "80", "cursor_y": "30", "shift_held": "false"});
        run_effects(&[serde_json::json!({"doc.artboard.move_apply": drag})], &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        for (i, (a, b)) in before.iter().zip(boxes(model.document())).enumerate() {
            assert!((b.0 - a.0 - 80.0).abs() < 1e-9 && (b.1 - a.1 - 30.0).abs() < 1e-9, "{i} went from {a:?} to {b:?}");
        }
    }

    /// Whatever is selected, everything selected goes as far as it is dragged:
    /// every choice of the eight things in `originals_and_copies.svg`.
    #[test]
    fn everything_selected_goes_as_far_as_it_is_dragged() {
        let doc = eight_things();
        let n = doc.layers[0].children().unwrap().len();
        let before = boxes(&doc);
        for which in 1..1usize << n {
            let mut d = doc.clone();
            d.selection = (0..n).filter(|i| which >> i & 1 == 1).map(|i| ElementSelection::all(vec![0, i])).collect();
            let mut model = Model::new(d, None);
            Controller::move_selection(&mut model, 12.0, -7.0);
            for (i, (a, b)) in before.iter().zip(boxes(model.document())).enumerate() {
                let went = (b.0 - a.0, b.1 - a.1);
                if which >> i & 1 == 1 {
                    assert!((went.0 - 12.0).abs() < 1e-9 && (went.1 + 7.0).abs() < 1e-9, "selected {which:b}: {i} went {went:?}");
                }
            }
        }
    }

    #[test]
    fn copy_selection_transform_and_together_corpus() {
        use crate::document::op_apply::op_apply;
        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/copy_selection_transform_and_together.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid item 300 corpus");
        let parse_path = |v: &serde_json::Value| -> Vec<usize> {
            v.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect()
        };

        for case in data["copy_cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let sel_path = parse_path(&case["select_path"]);
            let dx = case["dx"].as_f64().unwrap();
            let dy = case["dy"].as_f64().unwrap();
            let mut doc = svg_to_document(case["svg"].as_str().unwrap());
            let r0 = DocResolver::new(&doc);
            let before = element_box_on_page(&doc, &sel_path, &r0, Element::geometric_bounds)
                .unwrap_or_else(|| panic!("{name}: missing before box"));
            doc.selection = vec![ElementSelection::all(sel_path.clone())];
            let mut model = Model::new(doc, None);
            model.begin_txn();
            op_apply(&mut model, &serde_json::json!({"op": "copy_selection", "dx": dx, "dy": dy}))
                .unwrap_or_else(|e| panic!("{name}: copy_selection failed: {e:?}"));
            model.commit_txn();
            let mut copy_path = sel_path.clone();
            *copy_path.last_mut().unwrap() += 1;
            let r1 = DocResolver::new(model.document());
            let after = element_box_on_page(model.document(), &copy_path, &r1, Element::geometric_bounds)
                .unwrap_or_else(|| panic!("{name}: missing after box"));
            let (gdx, gdy) = (after.0 - before.0, after.1 - before.1);
            assert!(
                (gdx - dx).abs() < 1e-3 && (gdy - dy).abs() < 1e-3,
                "{name}: copy shifted by ({gdx:.3}, {gdy:.3}), expected ({dx}, {dy})"
            );
        }

        for case in data["together_cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let doc = svg_to_document(case["svg"].as_str().unwrap());
            let mut model = Model::new(doc, None);
            for op in case["setup_ops"].as_array().unwrap() {
                model.begin_txn();
                op_apply(&mut model, op).unwrap_or_else(|e| panic!("{name}: setup op failed: {e:?}"));
                model.commit_txn();
            }
            let measure = parse_path(&case["measure_path"]);
            let r0 = DocResolver::new(model.document());
            let before = element_box_on_page(model.document(), &measure, &r0, Element::geometric_bounds)
                .unwrap_or_else(|| panic!("{name}: missing before box"));
            let mut d = model.document().clone();
            d.selection = case["move_paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| ElementSelection::all(parse_path(p)))
                .collect();
            model.set_document_for_test(d);
            let dx = case["dx"].as_f64().unwrap();
            let dy = case["dy"].as_f64().unwrap();
            model.begin_txn();
            op_apply(&mut model, &serde_json::json!({"op": "move_selection", "dx": dx, "dy": dy}))
                .unwrap_or_else(|e| panic!("{name}: move_selection failed: {e:?}"));
            model.commit_txn();
            let r1 = DocResolver::new(model.document());
            let after = element_box_on_page(model.document(), &measure, &r1, Element::geometric_bounds)
                .unwrap_or_else(|| panic!("{name}: missing after box"));
            let (gdx, gdy) = (after.0 - before.0, after.1 - before.1);
            assert!(
                (gdx - dx).abs() < 1e-3 && (gdy - dy).abs() < 1e-3,
                "{name}: moved by ({gdx:.3}, {gdy:.3}), expected ({dx}, {dy})"
            );
        }

        // An original that becomes an operand keeps its copies: made, undone,
        // made again, saved and opened, released.
        for case in data["make_compound_cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let is_at = |doc: &Document, when: &str, path: &str, want: &str| {
                let r = DocResolver::new(doc);
                let at = element_box_on_page(doc, &parse_path(&case[path]), &r, Element::geometric_bounds)
                    .unwrap_or_else(|| panic!("{name}, {when}: shows nothing"));
                for (got, want) in [at.0, at.1, at.2, at.3].iter().zip(case[want].as_array().unwrap()) {
                    assert!((got - want.as_f64().unwrap()).abs() < 1e-3, "{name}, {when}: {at:?}");
                }
            };
            let mut doc = svg_to_document(case["svg"].as_str().unwrap());
            is_at(&doc, "before", "path_before", "box_before");
            doc.selection = case["select_paths"].as_array().unwrap().iter()
                .map(|p| ElementSelection::all(parse_path(p))).collect();
            let mut model = Model::new(doc, None);
            let make = |model: &mut Model| {
                model.begin_txn();
                Controller::make_compound_shape(model);
                model.commit_txn();
            };
            make(&mut model);
            is_at(model.document(), "made", "path_after", "box_after");
            assert!(crate::document::dependency_index::dependency_index(model.document()).dangling.is_empty(), "{name}");
            model.undo();
            is_at(model.document(), "undone", "path_before", "box_before");
            model.redo();
            is_at(model.document(), "made again", "path_after", "box_after");
            let saved = crate::geometry::svg::document_to_svg(model.document());
            is_at(&svg_to_document(&saved), "saved and opened", "path_after", "box_after");
            let copy = parse_path(&case["path_after"]);
            if copy != [0, 0] {
                // Expanded, the original is gone, and its copy shows nothing.
                model.begin_txn();
                Controller::expand_compound_shape(&mut model);
                model.commit_txn();
                let r = crate::document::id_index::IndexResolver(model.id_index());
                let gone = element_box_on_page(model.document(), &copy, &r, Element::geometric_bounds);
                assert!(gone.is_none_or(|b| (b.2, b.3) == (0.0, 0.0)), "{name}, expanded: {gone:?}");
                model.undo();
                is_at(model.document(), "not expanded", "path_after", "box_after");
            }
            model.begin_txn();
            Controller::release_compound_shape(&mut model);
            model.commit_txn();
            is_at(model.document(), "released", "path_before", "box_before");
        }
    }
}
