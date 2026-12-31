//! *order*: after every deed the drawing is whole.

use crate::drawing::ids;
use crate::found::Found;
use jas_dioxus::document::document::Document;
use std::collections::{BTreeSet, HashSet};

const LAW: &str = "order";

/// An entry of the selection leads nowhere.
fn selects_nothing(doc: &Document) -> bool {
    doc.selection.iter().any(|s| doc.get_element(&s.path).is_none())
}

/// Something is selected together with what it stands in.
fn selects_covered(doc: &Document) -> bool {
    let selected = |path: &[usize]| doc.selection.iter().any(|s| s.path == path);
    doc.selection.iter().any(|s| (1..s.path.len()).any(|n| selected(&s.path[..n])))
}

fn has_active_layer(doc: &Document) -> bool {
    doc.selected_layer < doc.layers.len() || doc.layers.is_empty() && doc.selected_layer == 0
}

fn ids_that_stand_twice(doc: &Document) -> BTreeSet<String> {
    let mut seen = HashSet::new();
    ids(doc).into_iter().filter(|id| !seen.insert(id.clone())).collect()
}

/// Holds `after` against the rules of a whole drawing. What was wrong before
/// the deed is not its fault.
pub fn check(deed: &str, before: &Document, after: &Document, found: &mut Found) {
    found.asked(LAW);
    let old = ids_that_stand_twice(before);
    for id in ids_that_stand_twice(after).difference(&old) {
        found.add(LAW, format!("{deed}: an id twice"), id);
    }
    if !has_active_layer(after) && has_active_layer(before) {
        found.add(LAW, format!("{deed}: the active layer is not there"), after.selected_layer);
    }
    // An operation may delete the last artboard, a person may not.
    let by_hand = deed.starts_with("action") || deed.starts_with("tool");
    if by_hand && after.artboards.is_empty() && !before.artboards.is_empty() {
        found.add(LAW, format!("{deed}: no artboard is left"), "");
    }
    // These leave the selection as it is, by the page (LIVE.md, *Symbols and masters*).
    let leaves_selection = ["make_symbol", "redefine", "new_symbol", "detach"].iter().any(|n| deed.contains(n));
    if !leaves_selection && selects_nothing(after) && !selects_nothing(before) {
        found.add(LAW, format!("{deed}: the selection names what is not there"), format!("{:?}", after.selection));
    }
    if selects_covered(after) && !selects_covered(before) {
        found.add(LAW, format!("{deed}: selected together with what it stands in"), format!("{:?}", after.selection));
    }
}
