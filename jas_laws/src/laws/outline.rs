//! *outline*: Outline Stroke leaves no stroke that it would outline (STROKES.md).

use crate::compare::{Tolerance, values};
use crate::deed;
use crate::drawing::paths;
use crate::found::Found;
use crate::laws::place::has_a_ring;
use jas_dioxus::document::dependency_index::ids_shown_by;
use jas_dioxus::document::document::{Document, ElementSelection};
use jas_dioxus::geometry::element::Element;
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::{Value, json};
use std::sync::LazyLock;

const LAW: &str = "outline";

/// The operation with the brushes of the app's own libraries.
pub static OP: LazyLock<Value> = LazyLock::new(|| {
    let workspace = jas_dioxus::interpreter::workspace::Workspace::load().unwrap();
    json!({"op": "outline_stroke", "brushes": workspace.data()["brush_libraries"]})
});

/// Everything in the layers is outlined, and then once more. The second time
/// there is nothing to do: what had no stroke that covers anything was left
/// the first time, and what was made has none.
pub fn check(doc: &Document, found: &mut Found) {
    // A drawing that shows itself is unfolded by one turn each time. A live shape made
    // of another element shows something else when that one is outlined: a line has no
    // area, and its outline has. So does an instance with a stroke of its own.
    let of_others = |e: &Element| match e {
        Element::Live(LiveVariant::Reference(r)) => r.stroke.is_some(),
        Element::Live(_) => !ids_shown_by(doc, e).is_empty(),
        _ => false,
    };
    if has_a_ring(doc) || paths(doc).iter().filter_map(|p| doc.get_element(p)).any(of_others) {
        return;
    }
    let mut doc = doc.clone();
    let all = |doc: &Document| {
        let children = |i: usize| doc.layers[i].children().map_or(0, |c| c.len());
        (0..doc.layers.len()).flat_map(|i| (0..children(i)).map(move |k| ElementSelection::all(vec![i, k]))).collect()
    };
    doc.selection = all(&doc);
    let op = std::slice::from_ref(&*OP);
    let once = deed::after(&doc, op);
    if once.layers == doc.layers {
        return;
    }
    found.asked(LAW);
    let twice = deed::after(&once, op);
    let layers = |doc: &Document| serde_json::to_value(&doc.layers).unwrap_or(Value::Null);
    found.add_all(LAW, "a second time", values(&layers(&once), &layers(&twice), Tolerance::Exact));
}
