//! *locked*: what is locked is not selected on the canvas, and no tool changes it.
//!
//! What a command does to a locked element that is selected all the same is the
//! ruling of 2026-07-28, which jas does not follow yet (EDITING.md, *Locked
//! elements*); `KNOWN.tsv` names the tools of which it is known.

use crate::drawing::{Path, any, as_json, is_hidden, is_locked, is_reference, paths};
use crate::found::Found;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::Element;
use serde_json::Value;

const LAW: &str = "locked";

/// After a selecting command: nothing locked or hidden has come into the selection.
pub fn check_selection(command: &str, before: &Document, after: &Document, found: &mut Found) {
    if !matches!(command, "select_all" | "select_rect" | "select_by_ids" | "select_element") {
        return;
    }
    found.asked(LAW);
    for entry in &after.selection {
        if before.selection.iter().any(|s| s.path == entry.path) {
            continue;
        }
        if is_locked(after, &entry.path) {
            found.add(LAW, format!("{command} takes a locked element"), format!("{:?}", entry.path));
        }
        // An id can name what is hidden (SELECTION.md).
        if command != "select_by_ids" && is_hidden(after, &entry.path) {
            found.add(LAW, format!("{command} takes a hidden element"), format!("{:?}", entry.path));
        }
    }
}

/// The outermost locked elements. One that holds an instance is left out, for
/// it follows its original.
fn locked_ones(doc: &Document) -> Vec<(Path, Value)> {
    let own_lock = |p: &[usize]| doc.get_element(&p.to_vec()).is_some_and(|e| e.common().locked);
    // The lock of a member of a free group is left open by the ruling.
    let in_group = |p: &[usize]| {
        (2..p.len()).any(|n| matches!(doc.get_element(&p[..n].to_vec()), Some(Element::Group(_) | Element::Live(_))))
    };
    let outermost = |p: &Path| own_lock(p) && !(1..p.len()).any(|n| own_lock(&p[..n]));
    paths(doc)
        .into_iter()
        .filter(|p| outermost(p) && !in_group(p))
        .map(|p| (doc.get_element(&p).unwrap(), p))
        .filter(|(e, _)| !any(e, &is_reference))
        .map(|(e, p)| (p, as_json(e)))
        .collect()
}

/// After a tool: every locked element is still there as it was.
pub fn check_tool(tool: &str, before: &Document, after: &Document, found: &mut Found) {
    // An artboard takes what lies on it along, locked things too (TOOLS.md).
    if tool == "artboard" {
        return;
    }
    found.asked(LAW);
    let now: Vec<Value> = paths(after).iter().map(|p| as_json(after.get_element(p).unwrap())).collect();
    for (path, was) in locked_ones(before) {
        if !now.contains(&was) {
            found.add(LAW, format!("tool {tool} changes a locked element"), format!("{path:?} {was}"));
        }
    }
}
