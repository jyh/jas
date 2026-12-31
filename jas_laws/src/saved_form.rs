//! What a saved file does not keep on purpose.
//!
//! The tables *What does not come back* (specification/SVG_WRITING.md) and *What
//! a text loses* (specification/SVG_TEXT.md) are applied here to a drawing, line
//! by line, before it is compared with what comes back from its file. Nothing
//! else is forgiven. Whoever changes one of the tables changes this file.

use crate::compare::as_value;
use crate::drawing::{any, as_json, each_in, walk, without_selection};
use crate::make_drawing::{body, body_mut, without_arrows};
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Color, CommonProps, Element, PathCommand, Stroke};
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// The drawing as its file should bring it back. `None` when it holds something
/// that opening rewrites by a rule that is not told by the tables.
pub fn expected(doc: &Document) -> Option<Value> {
    let mut doc = doc.clone();
    // A master without an id is gone, the others are sorted by it.
    doc.symbols.retain(|s| s.common().id.as_ref().is_some_and(|id| !id.is_empty()));
    doc.symbols.sort_by(|a, b| a.common().id.cmp(&b.common().id));
    if doc.layers.is_empty() || doc.artboards.is_empty() || is_rewritten(&doc) {
        return None;
    }
    let mut value = as_value(&without_selection(&doc));
    let mut ids = HashSet::new();
    for part in ["layers", "symbols"] {
        for element in value[part].as_array_mut().unwrap() {
            element_expected(element, &mut ids);
        }
    }
    for element in value["layers"].as_array_mut().unwrap() {
        in_a_layer(element);
    }
    Some(value)
}

/// The commands `S`, `T` and `A` come back as others, and so does a path that
/// does not begin with `M`.
pub fn has_rewritten_commands(element: &Element) -> bool {
    let commands = match element {
        Element::Path(p) => &p.d,
        Element::TextPath(p) => &p.d,
        _ => return false,
    };
    let rewritten = |c: &PathCommand| {
        matches!(c, PathCommand::SmoothCurveTo { .. } | PathCommand::SmoothQuadTo { .. } | PathCommand::ArcTo { .. })
    };
    commands.iter().any(rewritten) || commands.first().is_some_and(|c| !matches!(c, PathCommand::MoveTo { .. }))
}

fn is_rewritten(doc: &Document) -> bool {
    let findable = findable(doc);
    let mut by_id: HashMap<String, Value> = HashMap::new();
    let mut in_masks: HashSet<String> = HashSet::new();
    each_in(doc, &mut |e| {
        if let Some(id) = &e.common().id {
            by_id.entry(id.clone()).or_insert_with(|| as_json(e));
        }
        if let Some(mask) = &e.common().mask {
            crate::drawing::each(&mask.subtree, &mut |x| in_masks.extend(x.common().id.clone()));
        }
    });
    let mut rewritten = false;
    each_in(doc, &mut |e| {
        rewritten |= has_rewritten_commands(e);
        rewritten |= e.common().id.as_deref() == Some("");
        rewritten |= e.common().name.as_deref().is_some_and(|n| n.contains(['\n', '\t']));
        if let Element::Live(LiveVariant::Reference(r)) = e {
            let id = &r.target.0;
            rewritten |= leads_back_to_itself(id, &by_id) || in_masks.contains(id) && !findable.contains_key(id);
        }
    });
    rewritten
}

/// What an id can find (DOCUMENT.md, *Ids*): what stands below a layer, the
/// child of a transformed element, a master and what is in it. The first counts.
pub fn findable(doc: &Document) -> HashMap<String, &Element> {
    let mut found = HashMap::new();
    for layer in &doc.layers {
        walk(layer, &mut vec![0], &mut |e, path| {
            if let (Some(id), true) = (&e.common().id, path.len() > 1) {
                found.entry(id.clone()).or_insert(e);
            }
        });
    }
    for master in &doc.symbols {
        walk(master, &mut vec![0], &mut |e, _| {
            if let Some(id) = &e.common().id {
                found.entry(id.clone()).or_insert(e);
            }
        });
    }
    found
}

fn leads_back_to_itself(id: &str, by_id: &HashMap<String, Value>) -> bool {
    fn targets(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                if fields.get("kind").and_then(|k| k.as_str()) == Some("reference") {
                    found.extend(fields["target"].as_str().map(String::from));
                }
                fields.values().for_each(|v| targets(v, found));
            }
            Value::Array(list) => list.iter().for_each(|v| targets(v, found)),
            _ => {}
        }
    }
    let mut seen = HashSet::new();
    let mut open = vec![];
    if let Some(value) = by_id.get(id) {
        targets(value, &mut open);
    }
    while let Some(next) = open.pop() {
        if next == id {
            return true;
        }
        if seen.insert(next.clone())
            && let Some(value) = by_id.get(&next)
        {
            targets(value, &mut open);
        }
    }
    false
}

/// What stands bare among the layers comes back in a layer of its own; a group
/// there comes back as a layer.
fn in_a_layer(element: &mut Value) {
    if element.get("Layer").is_some() {
        return;
    }
    *element = match element.get("Group") {
        Some(group) => {
            let mut layer = group.clone();
            layer["color"] = Value::Null;
            json!({"Layer": layer})
        }
        None => json!({"Layer": {
            "children": [element.clone()], "common": CommonProps::default(), "isolated_blending": false,
            "knockout_group": false, "color": null
        }}),
    };
}

/// RGB at whole steps of 1/255; the alpha goes into the opacity.
fn paint_expected(paint: &mut Value) {
    let Ok(color) = serde_json::from_value::<Color>(paint["color"].clone()) else { return };
    let (r, g, b, a) = color.to_rgba();
    let step = |x: f64| (x * 255.0 + 0.5).floor() / 255.0;
    paint["color"] = json!({"Rgb": {"r": step(r), "g": step(g), "b": step(b), "a": 1.0}});
    paint["opacity"] = json!(paint["opacity"].as_f64().unwrap_or(1.0) * a);
}

/// `ids` are those met so far, in the order of the file.
fn element_expected(element: &mut Value, ids: &mut HashSet<String>) {
    let kind = body(element).0.clone();
    let e = body_mut(element);
    let live = e["kind"].as_str().unwrap_or("").to_string();
    // A second element with the same id has none.
    if let Some(id) = e["common"]["id"].as_str().map(String::from)
        && !ids.insert(id)
    {
        e["common"]["id"] = Value::Null;
    }
    if e["common"]["name"] == json!("") {
        e["common"]["name"] = Value::Null;
    }
    if kind != "Path" {
        e["common"]["tool_origin"] = Value::Null;
    }
    // The own paint of an instance is written as JSON, with any colour.
    if live != "reference" {
        for paint in ["fill", "stroke"] {
            if e[paint].is_object() {
                paint_expected(&mut e[paint]);
            }
        }
    }
    // A gradient can only stand on a stroke: one is made for it (SVG_WRITING.md).
    let gradient = &e["stroke_gradient"];
    let is_painted = gradient["stops"].as_array().is_some_and(|s| s.len() >= 2) && gradient["type"] != "freeform";
    if e["stroke"].is_null() && is_painted {
        e["stroke"] = json!(Stroke::new(Color::BLACK, 0.75));
    }
    if kind == "Text" && !(e["width"].as_f64() > Some(0.0) && e["height"].as_f64() > Some(0.0)) {
        e["width"] = json!(0.0);
        e["height"] = json!(0.0);
    }
    if kind == "Text" || kind == "TextPath" {
        text_expected(e);
    }
    // The order of the ids: the element, what it holds, its mask.
    for part in ["children", "operands"] {
        for x in e.get_mut(part).and_then(|c| c.as_array_mut()).into_iter().flatten() {
            element_expected(x, ids);
        }
    }
    if live == "transformed" {
        element_expected(&mut e["child"], ids);
    }
    if e["common"]["mask"].is_object() {
        element_expected(&mut e["common"]["mask"]["subtree"], ids);
    }
    if live == "transformed" {
        id_from_child(element);
    }
}

fn text_expected(e: &mut Value) {
    let sorted = |words: &str| {
        let mut words: Vec<&str> = words.split_whitespace().filter(|w| *w != "none").collect();
        words.sort();
        if words.is_empty() { "none".to_string() } else { words.join(" ") }
    };
    if let Some(words) = e["text_decoration"].as_str() {
        e["text_decoration"] = json!(sorted(words));
    }
    let mut own_stroke = e["stroke"].clone();
    if own_stroke.is_object() {
        without_arrows(&mut own_stroke);
    }
    for (i, piece) in e["tspans"].as_array_mut().unwrap().iter_mut().enumerate() {
        piece["id"] = json!(i);
        if piece["fill"].is_object() {
            paint_expected(&mut piece["fill"]);
        }
        if piece["stroke"].is_object() {
            paint_expected(&mut piece["stroke"]);
            without_arrows(&mut piece["stroke"]);
            if piece["stroke"] == own_stroke {
                piece["stroke"] = Value::Null;
            }
        }
        if let Some(words) = piece["text_decoration"].as_array_mut() {
            words.sort_by_key(|w| w.to_string());
        }
        if piece["text_transform"] == json!("") {
            piece["text_transform"] = json!("none");
        }
    }
}

/// A transformed element without an id takes its child's when it is read; of
/// several, one in the other, the outermost ends with the first there is.
fn id_from_child(element: &mut Value) {
    fn take(e: &mut Value) {
        if e["common"]["id"].is_null() {
            e["common"]["id"] = body_mut(&mut e["child"])["common"]["id"].take();
        }
    }
    let e = body_mut(element);
    if e["kind"] != json!("transformed") {
        return;
    }
    id_from_child(&mut e["child"]);
    take(e);
    id_from_child(&mut e["child"]);
}

/// jas says of its own file that it left something out. That is right of an
/// instance whose original is missing, and of nothing else here.
pub fn may_be_told(told: &str, doc: &Document) -> bool {
    let findable = findable(doc);
    let has_text = |e: &Element| matches!(e, Element::Text(_) | Element::TextPath(_));
    let missing = |e: &Element| match e {
        Element::Live(LiveVariant::Reference(r)) => !findable.contains_key(&r.target.0),
        _ => false,
    };
    match told {
        "missing_original" => doc.layers.iter().chain(&doc.symbols).any(|e| any(e, &missing)),
        _ => doc.layers.iter().chain(&doc.symbols).any(|e| any(e, &has_text)),
    }
}
