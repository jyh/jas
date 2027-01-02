//! *others*: an edit leaves alone what it does not speak of.
//!
//! What an operation speaks of is told here for each: the selection, or the
//! elements that it names. All else must be found again in the drawing after
//! it, unchanged and in the same order.

use crate::compare::{Tolerance, values};
use crate::drawing::{Path, any, any_in, as_json, each, has_followers, ids, is_reference, path_of_id, paths};
use crate::found::Found;
use crate::make_drawing::body_mut;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::Element;
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::Value;
use std::collections::HashSet;

const LAW: &str = "others";

fn path_field(op: &Value, field: &str) -> Vec<Path> {
    serde_json::from_value::<Path>(op[field].clone()).map(|p| vec![p]).unwrap_or_default()
}
fn paths_field(op: &Value, field: &str) -> Vec<Path> {
    serde_json::from_value(op[field].clone()).unwrap_or_default()
}
fn named_by_id(op: &Value, field: &str, doc: &Document) -> Vec<Path> {
    let wanted: Vec<String> = serde_json::from_value(op[field].clone()).unwrap_or_default();
    wanted.iter().filter_map(|id| path_of_id(doc, id)).collect()
}
pub fn selected(doc: &Document) -> Vec<Path> {
    doc.selection.iter().map(|s| s.path.clone()).collect()
}

/// The elements that an operation speaks of; `None` when that is all of them.
fn spoken_of(op: &Value, before: &Document) -> Option<Vec<Path>> {
    const SETTINGS: [&str; 8] =
        ["set_document", "set_print", "set_marks", "set_output", "set_graphics", "set_color_m", "set_adv", "select_"];
    Some(match op["op"].as_str().unwrap_or("") {
        "show_all" | "unlock_all" | "ungroup_all" | "x_select_point" => return None,
        "delete_at"
        | "set_element_name"
        | "set_element_visibility"
        | "cycle_element_visibility"
        | "toggle_element_lock"
        | "assign_id"
        | "unpack_group_at"
        | "make_symbol"
        | "redefine"
        | "detach"
        | "set_instance_transform"
        | "set_character_attribute" => path_field(op, "path"),
        "create_reference" => path_field(op, "target_path"),
        "wrap_in_group" | "wrap_in_layer" | "move_elements" => paths_field(op, "paths"),
        "move_by_ids" => named_by_id(op, "ids", before),
        "copy_by_ids" => named_by_id(op, "from", before),
        "insert_at"
        | "insert_after"
        | "paste"
        | "place_instance"
        | "place_concept_instance"
        | "delete_symbol"
        | "add_to_selection"
        | "set_target_layer" => vec![],
        name if name.contains("artboard") || SETTINGS.iter().any(|s| name.starts_with(s)) => vec![],
        _ => selected(before),
    })
}

/// Where new things go: the active layer, a number beyond the last one meaning the last.
fn active_layer(doc: &Document) -> Path {
    vec![doc.selected_layer.min(doc.layers.len().max(1) - 1)]
}

/// The containers that get something new.
fn holders(op: &Value, before: &Document) -> Vec<Path> {
    match op["op"].as_str().unwrap_or("") {
        "insert_at" => path_field(op, "parent_path"),
        "move_elements" => path_field(op, "parent"),
        "insert_after" => path_field(op, "path").into_iter().map(|p| p[..p.len().saturating_sub(1)].to_vec()).collect(),
        "paste" => (0..before.layers.len()).map(|i| vec![i]).collect(),
        "create_reference" | "place_instance" | "place_concept_instance" => {
            vec![active_layer(before)]
        }
        _ => vec![],
    }
}

/// The law for an operation of the log.
pub fn check_op(op: &Value, before: &Document, after: &Document, found: &mut Found) {
    if let Some(touched) = spoken_of(op, before) {
        check(op["op"].as_str().unwrap_or(""), &touched, &holders(op, before), before, after, found);
    }
}

/// The law for the action of a menu or a panel.
pub fn check_action(step: &Value, before: &Document, after: &Document, found: &mut Found) {
    let action = step["action"].as_str().unwrap_or("");
    let speaks_of_all =
        matches!(action, "ungroup_all" | "unlock_all" | "show_all" | "select_all" | "solo_element_visibility")
            || ["toggle_all_layers", "artboard", "duplicate_layer"].iter().any(|w| action.contains(w));
    if speaks_of_all {
        return;
    }
    let touched = if step["rows"].is_array() {
        paths_field(step, "rows")
    } else if step["params"]["path"].is_array() {
        path_field(&step["params"], "path")
    } else {
        selected(before)
    };
    // With no text selected this one sets how the next text begins.
    if action.starts_with("toggle_all_caps") && touched.is_empty() {
        return;
    }
    let holders = if action.contains("instance") { vec![active_layer(before)] } else { vec![] };
    check(&format!("action {action}"), &touched, &holders, before, after, found);
}

/// An element without what stands in it.
fn shell(element: &Element) -> Value {
    let mut value = as_json(element);
    let fields = body_mut(&mut value);
    fields["children"] = Value::Null;
    fields["child"] = Value::Null;
    value
}

#[derive(Default)]
struct Strangers {
    /// The greatest parts that have nothing to do with the deed.
    whole: Vec<(Path, Value)>,
    /// What holds something that was touched, itself without its contents.
    shells: Vec<(Path, Value)>,
}

fn strangers(doc: &Document, touched: &[Path], holders: &[Path]) -> Strangers {
    let at = |p: &[usize]| doc.get_element(&p.to_vec());
    // Whoever touches a part of a live element touches the live element.
    let outermost = |p: &Path| {
        let live = (1..p.len()).map(|n| p[..n].to_vec()).find(|q| matches!(at(q), Some(Element::Live(_))));
        live.unwrap_or(p.clone())
    };
    let touched: Vec<Path> = touched.iter().map(outermost).filter(|p| at(p).is_some()).collect();
    // An instance goes along with its original, also with one that is lost or comes back.
    let mut followed: HashSet<String> = HashSet::new();
    for p in &touched {
        for n in 1..=p.len() {
            followed.extend(at(&p[..n]).and_then(|e| e.common().id.clone()));
        }
        each(at(p).unwrap(), &mut |e| followed.extend(e.common().id.clone()));
    }
    let there: HashSet<String> = ids(doc).into_iter().collect();
    let goes_along = |e: &Element| match e {
        Element::Live(LiveVariant::Reference(r)) => followed.contains(&r.target.0) || !there.contains(&r.target.0),
        _ => false,
    };
    let holds_live = |e: &Element| any(e, &|x| matches!(x, Element::Live(_)));
    let mut result = Strangers::default();
    for p in paths(doc) {
        let inside = |q: &Path| p.starts_with(q);
        if result.whole.iter().any(|(q, _)| inside(q)) || touched.iter().any(inside) {
            continue;
        }
        let element = at(&p).unwrap();
        if touched.iter().chain(holders).any(|q| q.starts_with(&p)) {
            let mask_follows = element.common().mask.as_ref().is_some_and(|m| holds_live(&m.subtree));
            if !matches!(element, Element::Live(_)) && !mask_follows {
                result.shells.push((p, shell(element)));
            }
        } else if !any(element, &goes_along) {
            result.whole.push((p, as_json(element)));
        }
    }
    result
}

fn kind(value: &Value) -> String {
    value.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_default()
}

/// What became of the element at `path`, in a few words.
fn now_there(was: &Value, path: &[usize], after: &Document) -> String {
    match after.get_element(&path.to_vec()) {
        None => format!("{was} is gone"),
        Some(e) => {
            let some = values(was, &as_json(e), Tolerance::Exact).into_iter().take(3).map(|d| d.detail);
            some.collect::<Vec<_>>().join("; ")
        }
    }
}

fn check(deed: &str, touched: &[Path], holders: &[Path], before: &Document, after: &Document, found: &mut Found) {
    found.asked(LAW);
    let strangers = strangers(before, touched, holders);
    let now: Vec<(Value, Value)> =
        paths(after).iter().map(|p| after.get_element(p).unwrap()).map(|e| (as_json(e), shell(e))).collect();
    let mut next = 0;
    for (path, was) in &strangers.whole {
        if let Some(i) = now[next..].iter().position(|(e, _)| e == was) {
            next += i + 1;
            continue;
        }
        let elsewhere = now.iter().any(|(e, _)| e == was);
        let how = if elsewhere { "changed its place in the order" } else { "is changed" };
        let detail = format!("{path:?} {}", now_there(was, path, after));
        found.add(LAW, format!("{deed}: {} not spoken of {how}", kind(was)), detail);
        if !elsewhere {
            return;
        }
    }
    for (path, was) in &strangers.shells {
        if !now.iter().any(|(_, shell)| shell == was) {
            found.add(LAW, format!("{deed}: what holds the touched ones is changed"), format!("{path:?} {was}"));
            return;
        }
    }
    let masters = |doc: &Document| {
        let mut all: Vec<String> = doc.symbols.iter().map(|m| as_json(m).to_string()).collect();
        all.sort();
        all
    };
    let about_masters = matches!(deed, "redefine" | "paste") || deed.contains("symbol");
    if !about_masters && !any_in(before, &is_reference) && !has_followers(before) && masters(before) != masters(after) {
        found.add(LAW, format!("{deed}: a master is changed"), "");
    }
    let pages = |d: &Document| {
        format!("{:?}{:?}{:?}{:?}", d.artboards, d.artboard_options, d.document_setup, d.print_preferences)
    };
    let about_pages = deed.contains("artboard") || deed.starts_with("set_") || deed.contains("page_");
    if !about_pages && pages(before) != pages(after) {
        found.add(LAW, format!("{deed}: artboards or settings are changed"), "");
    }
    if deed.contains("artboard") && deed != "duplicate_artboard" && before.layers != after.layers {
        found.add(LAW, format!("{deed}: the drawing is changed"), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::build;
    use serde_json::json;

    /// Three layers; the first holds `first` empty layers, the last `last` of them.
    fn drawing(first: usize, last: usize) -> Document {
        let common = json!({"locked": false, "opacity": 1.0, "visibility": "Preview"});
        let layer = |children: Vec<Value>| json!({"Layer": {"children": children, "common": common}});
        let layers = |n: usize| vec![layer(vec![]); n];
        let case = json!({"artboards": [null], "layers": [layer(layers(first)), layer(vec![]), layer(layers(last))],
            "selected_layer": 0, "selection": [], "settings": [], "symbols": []});
        build(&case).unwrap()
    }

    /// What Make Instance breaks when layer 1 is selected and the active layer is number 5 of 3.
    fn breaks(after: &Document) -> usize {
        let mut before = drawing(2, 4);
        before.selected_layer = 5;
        before.selection = vec![jas_dioxus::document::document::ElementSelection::all(vec![1])];
        let mut found = Found::default();
        check_action(&json!({"action": "make_instance", "params": {}}), &before, after, &mut found);
        found.breaks.len()
    }

    /// After layers are grouped the number of the active one can lie beyond the
    /// last; OP_LOG.md says that it then means the last.
    #[test]
    fn an_active_layer_beyond_the_last_is_the_last() {
        assert_eq!(breaks(&drawing(2, 5)), 0, "the last one gets the instance");
        assert_eq!(breaks(&drawing(3, 4)), 1, "another one is not spoken of");
    }
}
