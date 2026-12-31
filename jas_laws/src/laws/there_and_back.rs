//! *there and back*: a deed and its opposite give the drawing back.
//!
//! Each pair says for which drawings the pages promise it.

use crate::compare::{Tolerance, documents, values};
use crate::deed;
use crate::drawing::{
    Path, all_transforms_are_tame, any, has_followers, has_tame_transforms, is_locked, without_idle_transforms,
    without_selection,
};
use crate::found::Found;
use crate::saved_form::expected;
use jas_dioxus::document::document::{Document, ElementSelection, SelectionKind};
use jas_dioxus::document::model::Model;
use jas_dioxus::document::op_apply::{apply_paste_clipboard_text, selection_clipboard_svg};
use jas_dioxus::geometry::element::{Element, Visibility};
use serde_json::json;

const LAW: &str = "there and back";

/// The drawing, and what is true of its selection.
struct Chosen<'a> {
    doc: &'a Document,
    paths: Vec<Path>,
    elements: Vec<&'a Element>,
    in_live: bool,
    /// Neighbours in one container, none of them a layer.
    side_by_side: bool,
}

impl<'a> Chosen<'a> {
    fn of(doc: &'a Document) -> Option<Self> {
        let mut paths: Vec<Path> = doc.selection.iter().map(|s| s.path.clone()).collect();
        paths.sort();
        let elements: Vec<&Element> = paths.iter().filter_map(|p| doc.get_element(p)).collect();
        let whole = doc.selection.iter().all(|s| matches!(s.kind, SelectionKind::All));
        if paths.is_empty() || elements.len() != paths.len() || !whole {
            return None;
        }
        let is_live = |p: &[usize]| matches!(doc.get_element(&p.to_vec()), Some(Element::Live(_)));
        let in_live = paths.iter().any(|p| (1..p.len()).any(|n| is_live(&p[..n])));
        let parent = &paths[0][..paths[0].len() - 1];
        let neighbours = paths.windows(2).all(|w| w[1].last().copied() == w[0].last().map(|i| i + 1));
        let side_by_side = !parent.is_empty()
            && neighbours
            && paths.iter().all(|p| p.len() == parent.len() + 1 && p.starts_with(parent))
            && !elements.iter().any(|e| matches!(e, Element::Layer(_)));
        Some(Chosen { doc, paths, elements, in_live, side_by_side })
    }

    fn no_layer_holds(&self, f: &dyn Fn(&Element) -> bool) -> bool {
        !self.doc.layers.iter().any(|l| any(l, f))
    }
}

pub fn check(doc: &Document, found: &mut Found) {
    let Some(chosen) = Chosen::of(doc) else { return };
    let first = found.breaks.len();
    group_and_ungroup(&chosen, found);
    lock_and_unlock(&chosen, found);
    hide_and_show(&chosen, found);
    move_and_back(&chosen, found);
    swap_twice(&chosen, found);
    cut_and_paste(&chosen, found);
    mask_and_release(&chosen, found);
    gradient_and_solid(&chosen, found);
    found.note_circumstances(first, doc, doc);
}

/// Does the operations and compares all but the selection.
fn compare_drawing(c: &Chosen, name: &str, ops: &[&str], tolerance: Tolerance, found: &mut Found) {
    found.asked(format!("{LAW}: {name}"));
    let ops: Vec<_> = ops.iter().map(|op| json!({"op": op})).collect();
    let back = deed::after(c.doc, &ops);
    found.add_all(LAW, name, documents(&without_selection(c.doc), &without_selection(&back), tolerance));
}

fn group_and_ungroup(c: &Chosen, found: &mut Found) {
    if c.side_by_side && c.paths.len() >= 2 && !c.in_live {
        compare_drawing(c, "group and ungroup", &["group_selection", "ungroup_selection"], Tolerance::Move, found);
    }
}

fn lock_and_unlock(c: &Chosen, found: &mut Found) {
    if c.no_layer_holds(&|e| e.common().locked) && !c.in_live {
        compare_drawing(c, "lock and unlock all", &["lock_selection", "unlock_all"], Tolerance::Exact, found);
    }
}

fn hide_and_show(c: &Chosen, found: &mut Found) {
    if c.no_layer_holds(&|e| e.common().visibility != Visibility::Preview) && !c.in_live {
        compare_drawing(c, "hide and show all", &["hide_selection", "show_all"], Tolerance::Exact, found);
    }
}

fn move_and_back(c: &Chosen, found: &mut Found) {
    if !all_transforms_are_tame(c.doc) || !c.elements.iter().all(|e| has_tame_transforms(e)) {
        return;
    }
    found.asked(format!("{LAW}: move and back"));
    let back = deed::after(
        c.doc,
        &[
            json!({"op": "move_selection", "dx": 7.0, "dy": -3.0}),
            // Two moves that follow each other would be one step.
            json!({"op": "set_target_layer", "path": [0]}),
            json!({"op": "move_selection", "dx": -7.0, "dy": 3.0}),
        ],
    );
    let plain = |doc: &Document| without_idle_transforms(&without_selection(doc));
    found.add_all(LAW, "move and back", documents(&plain(c.doc), &plain(&back), Tolerance::Move));
}

fn swap_twice(c: &Chosen, found: &mut Found) {
    let swap = json!({"op": "swap_selection_arrowheads"});
    found.asked(format!("{LAW}: arrowheads swapped twice"));
    let back = deed::after(c.doc, &[swap.clone(), swap]);
    found.add_all(LAW, "arrowheads swapped twice", documents(c.doc, &back, Tolerance::Exact));

    // A text of several pieces has a paint for each of them.
    let several_pieces = |e: &Element| match e {
        Element::Text(t) => t.tspans.len() > 1,
        Element::TextPath(t) => t.tspans.len() > 1,
        _ => false,
    };
    if c.elements.iter().all(|e| has_both_paints(e) && !any(e, &several_pieces)) {
        let swap = json!({"op": "edit_selection_color", "edit": "swap"});
        found.asked(format!("{LAW}: paint swapped twice"));
        let back = deed::after(c.doc, &[swap.clone(), swap]);
        found.add_all(LAW, "paint swapped twice", documents(c.doc, &back, Tolerance::Move));
    }
}

/// What stands topmost in the active layer comes back to its place.
fn cut_and_paste(c: &Chosen, found: &mut Found) {
    let doc = c.doc;
    let layer = c.paths[0][0];
    let last = c.paths.last().and_then(|p| p.last()).copied().unwrap_or(0);
    let topmost = doc.layers[layer].children().is_some_and(|children| children.len() == last + 1);
    if !c.side_by_side
        || c.paths[0].len() != 2
        || layer != doc.selected_layer
        || !topmost
        || is_locked(doc, &[layer])
        || !all_transforms_are_tame(doc)
        || has_followers(doc)
    {
        return;
    }
    let mut chosen = doc.clone();
    chosen.selection = c.paths.iter().cloned().map(ElementSelection::all).collect();
    let Some(clipboard) = selection_clipboard_svg(&chosen) else { return };
    found.asked(format!("{LAW}: cut and paste in place"));
    let mut model = Model::new(chosen.clone(), None);
    deed::step(&mut model, &json!({"op": "delete_selection"}));
    apply_paste_clipboard_text(&mut model, Some(&clipboard), 0.0, false);
    // The clipboard holds a file, so what a file does not keep is lost here too.
    let as_saved = |doc: &Document| expected(&without_idle_transforms(doc));
    if let (Some(want), Some(have)) = (as_saved(&chosen), as_saved(model.document())) {
        found.add_all(LAW, "cut and paste in place", values(&want, &have, Tolerance::Clipboard));
    }
}

fn mask_and_release(c: &Chosen, found: &mut Found) {
    if c.elements.iter().any(|e| e.common().mask.is_some()) {
        return;
    }
    found.asked(format!("{LAW}: mask and release"));
    let ops = [json!({"op": "make_mask", "clip": true, "invert": false}), json!({"op": "release_mask"})];
    found.add_all(LAW, "mask and release", documents(c.doc, &deed::after(c.doc, &ops), Tolerance::Exact));
}

fn gradient_and_solid(c: &Chosen, found: &mut Found) {
    if !c.elements.iter().all(|e| has_solid_fill(e)) {
        return;
    }
    found.asked(format!("{LAW}: gradient and solid"));
    let ops = [
        json!({"op": "promote_to_gradient", "fill_on_top": true}),
        json!({"op": "demote_to_solid", "fill_on_top": true}),
    ];
    found.add_all(LAW, "gradient and solid", documents(c.doc, &deed::after(c.doc, &ops), Tolerance::Exact));
}

/// Swapping fill and stroke loses nothing.
fn has_both_paints(element: &Element) -> bool {
    match element {
        Element::Rect(e) => e.fill.is_some() && e.stroke.is_some(),
        Element::Ellipse(e) => e.fill.is_some() && e.stroke.is_some(),
        Element::Polygon(e) => e.fill.is_some() && e.stroke.is_some(),
        Element::Polyline(e) => e.fill.is_some() && e.stroke.is_some(),
        Element::Path(e) => e.fill.is_some() && e.stroke.is_some(),
        Element::Text(e) => {
            let own = e.tspans.iter().all(|t| t.stroke.is_none() && t.fill.is_none());
            e.fill.is_some() && e.stroke.is_some() && own
        }
        Element::Line(_) => true,
        Element::Group(g) => g.children.iter().all(|c| has_both_paints(c)),
        _ => false,
    }
}

fn has_solid_fill(element: &Element) -> bool {
    match element {
        Element::Rect(e) => e.fill.is_some() && e.fill_gradient.is_none(),
        Element::Ellipse(e) => e.fill.is_some() && e.fill_gradient.is_none(),
        Element::Polygon(e) => e.fill.is_some() && e.fill_gradient.is_none(),
        Element::Path(e) => e.fill.is_some() && e.fill_gradient.is_none(),
        Element::Group(g) => g.children.iter().all(|c| has_solid_fill(c)),
        _ => false,
    }
}
