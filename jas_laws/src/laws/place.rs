//! *place*: what only gets another place in the tree stays where it is on the page.

use crate::deed;
use crate::drawing::{Path, a_container_has_instances, path_of_id, paths};
use crate::found::Found;
use crate::on_page::{first_change, leaves};
use crate::random::Random;
use jas_dioxus::document::document::{Document, ElementSelection};
use jas_dioxus::geometry::element::Element;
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
