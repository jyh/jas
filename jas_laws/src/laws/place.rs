//! *place*: what only gets another place in the tree stays where it is on the page.

use crate::deed;
use crate::drawing::{Path, a_container_has_instances, has_tame_transforms, path_of_id, paths};
use crate::found::Found;
use crate::on_page::{first_change, leaves};
use crate::random::Random;
use jas_dioxus::document::dependency_index::{ids_shown_by, ids_within};
use jas_dioxus::document::evaluated_bounds::element_evaluated_bbox;
use jas_dioxus::document::document::{Document, ElementSelection};
use jas_dioxus::geometry::element::{Element, PathCommand, for_each_part};
use jas_dioxus::geometry::live::LiveVariant;
use jas_dioxus::interpreter::symbols_host::{detach_instances_ops, redefinable_symbols, redefine_symbol_ops};
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};

const LAW: &str = "place";
/// These take a container away.
const DISSOLVING: [&str; 5] = ["ungroup_selection", "unpack_group_at", "ungroup_all", "x_release_transform", "detach"];
/// These only move elements into another container.
const MOVING: [&str; 6] =
    ["group_selection", "wrap_in_group", "wrap_in_layer", "move_elements", "make_symbol", "create_reference"];

/// The law for an operation that was just done.
pub fn check(op: &Value, before: &Document, after: &Document, found: &mut Found) {
    let name = op["op"].as_str().unwrap_or("");
    let dissolves = DISSOLVING.contains(&name);
    if !dissolves && !MOVING.contains(&name) || before.layers == after.layers {
        return;
    }
    if a_container_has_instances(before) || a_container_has_instances(after) {
        return;
    }
    let mut after = after.clone();
    if name == "create_reference"
        && let Some(path) = path_of_id(&after, op["ref_id"].as_str().unwrap_or(""))
    {
        // The new instance lies on its original; all else must be as it was.
        let without = catch_unwind(AssertUnwindSafe(|| after.delete_element(&path)));
        after = without.unwrap_or(after);
    }
    let (Some(was), Some(is)) = (leaves(before, dissolves), leaves(&after, dissolves)) else { return };
    found.asked(LAW);
    if let Some((what, detail)) = first_change(&was, &is, dissolves) {
        found.add(LAW, format!("{name}: {what}"), detail);
    }
}

/// The law asked of a drawing by itself: some of its elements get another
/// parent. `choice` says which.
pub fn check_moves(doc: &Document, choice: u64, found: &mut Found) {
    if a_container_has_instances(doc) {
        return;
    }
    let (mut movable, mut containers): (Vec<Path>, Vec<Path>) = (vec![], vec![]);
    for p in paths(doc) {
        let element = doc.get_element(&p);
        if matches!(element, Some(Element::Layer(_) | Element::Group(_))) {
            containers.push(p.clone());
        }
        if !matches!(element, Some(Element::Layer(_))) {
            movable.push(p);
        }
    }
    if movable.len() < 2 || containers.is_empty() {
        return;
    }
    let mut random = Random::new(choice);
    for turn in 0..3 {
        let (p, q) = (random.of(&movable).clone(), random.of(&movable).clone());
        let op = match (choice + turn) % 4 {
            0 => json!({"op": "group_selection"}),
            1 => json!({"op": "move_elements", "paths": [p], "parent": random.of(&containers), "index": 0}),
            2 => json!({"op": "wrap_in_group", "paths": [p, q]}),
            _ => json!({"op": "wrap_in_layer", "paths": [p, q], "name": "w"}),
        };
        let mut before = doc.clone();
        before.selection = vec![ElementSelection::all(p.clone())];
        if !p.starts_with(&q) && !q.starts_with(&p) {
            before.selection.push(ElementSelection::all(q));
        }
        let after = deed::after(&before, std::slice::from_ref(&op));
        check(&op, &before, &after, found);
    }
}

/// Whether a part of `elem` has no place: a path or a text on one without any
/// command, a polygon without points. Its box is one point, the origin, which
/// cannot be moved with the rest.
fn has_a_part_nowhere(elem: &Element) -> bool {
    let mut found = false;
    for_each_part(elem, &mut |e| found |= match e {
        Element::TextPath(t) => t.d.is_empty(),
        // Without a first `M` the beginning is the origin, wherever the rest goes.
        Element::Path(p) => !matches!(p.d.first(), Some(PathCommand::MoveTo { .. })),
        Element::Polyline(p) => p.points.is_empty(),
        Element::Polygon(p) => p.points.is_empty(),
        _ => false,
    });
    found
}

/// Whether a part of `elem` reaches so far out that a small move takes it past a
/// million points, where a compound shape shows nothing (BOOLEAN.md).
fn reaches_far(elem: &Element) -> bool {
    let mut found = false;
    for_each_part(elem, &mut |e| {
        let (x, y, w, h) = e.geometric_bounds();
        let moved = e.common().transform.map_or([0.0; 2], |t| [t.e, t.f]);
        found |= [x, y, x + w, y + h].iter().chain(&moved).any(|v| v.abs() > 5e5);
    });
    found
}

/// Whether `elem` shows a part of itself. A recorded shape beside its input goes
/// with that and by itself, and a ring shows as much as the reader has patience for.
fn shows_itself(doc: &Document, elem: &Element) -> bool {
    !ids_within(elem).is_disjoint(&ids_shown_by(doc, elem))
}

/// Whether anything in the drawing shows itself.
pub fn has_a_ring(doc: &Document) -> bool {
    paths(doc).iter().filter_map(|p| doc.get_element(p)).chain(&doc.symbols).any(|e| shows_itself(doc, e))
}

/// The law asked of the Symbols panel (PANELS.md): what becomes a symbol again
/// looks the same in its place, and so does an instance that is detached.
/// `choice` says which element and which symbol.
pub fn check_symbols(doc: &Document, choice: u64, found: &mut Found) {
    if has_a_ring(doc) {
        return;
    }
    let (mut shapes, mut instances): (Vec<Path>, Vec<Path>) = (vec![], vec![]);
    for p in paths(doc) {
        match doc.get_element(&p) {
            Some(Element::Live(LiveVariant::Reference(_))) => instances.push(p),
            Some(Element::Layer(_)) | None => {}
            Some(e) if has_a_part_nowhere(e) || reaches_far(e) => {}
            // What a transform in it flattens does not move with the rest.
            Some(e) => shapes.extend(has_tame_transforms(e).then_some(p)),
        }
    }
    let mut random = Random::new(choice);
    let mut doc = doc.clone();
    if !shapes.is_empty() && !doc.symbols.is_empty() {
        let p = random.of(&shapes).clone();
        doc.selection = vec![ElementSelection::all(p.clone())];
        let symbols = redefinable_symbols(&doc);
        if !symbols.is_empty() {
            let ops = redefine_symbol_ops(&doc, random.of::<String>(&symbols));
            // What takes the place of a master far out is drawn there, and out there
            // a compound shape shows nothing (BOOLEAN.md, a million points).
            let far = ops.iter().any(|op| ["dx", "dy"].iter().any(|d| op[*d].as_f64().is_some_and(|v| v.abs() > 1e5)));
            let after = deed::after(&doc, &ops);
            // A moved shape has other numbers than a moved instance of it, and
            // the box of a turned one may be larger when it is measured through
            // an instance. The middle of the box is the same either way.
            // One without extent, as a polygon without points, lies nowhere.
            let boxes = (element_evaluated_bbox(&doc, &p), element_evaluated_bbox(&after, &p));
            if let (Some(was), Some(is)) = boxes
                && !far
                && (was.2 > 0.0 || was.3 > 0.0)
            {
                found.asked(LAW);
                let size = [was.0, was.1, was.2, was.3].iter().fold(1.0, |m: f64, v| m.max(v.abs()));
                let pairs = [(was.0 + was.2 / 2.0, is.0 + is.2 / 2.0), (was.1 + was.3 / 2.0, is.1 + is.3 / 2.0)];
                if pairs.iter().any(|(a, b)| (a - b).abs() > 1e-6 * size) {
                    found.add(LAW, "redefine_symbol: the element lies elsewhere", format!("{was:?} -> {is:?}"));
                }
            }
        }
    }
    doc.selection = instances.into_iter().map(ElementSelection::all).collect();
    let ops = detach_instances_ops(&doc);
    if !ops.is_empty() {
        let after = deed::after(&doc, &ops);
        let (Some(was), Some(is)) = (leaves(&doc, true), leaves(&after, true)) else { return };
        found.asked(LAW);
        if let Some((what, detail)) = first_change(&was, &is, true) {
            found.add(LAW, format!("detach_instances: {what}"), detail);
        }
    }
}
