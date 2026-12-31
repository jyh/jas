//! How two drawings are compared.
//!
//! jas's own `==` is not enough: two entries of a selection are equal to it when
//! their paths are, whole or in part. So the selection is compared by its full
//! text, and where two drawings differ the difference gets a name, such as
//! `Rect.common.opacity`: the kind of element and the field, never the place, so
//! that the same fault in two drawings has the same name.
//!
//! `jas_laws fields` changes one field after the other and prints those that a
//! comparison does not see. Run it after a change here.

use jas_dioxus::document::document::Document;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// How far two numbers may lie apart.
#[derive(Clone, Copy, PartialEq)]
pub enum Tolerance {
    /// Not at all.
    Exact,
    /// By the rounding of a move there and back.
    Move,
    /// By the six decimals with which gradients and pages are stored (DATA.md).
    Stored,
    /// By the four decimals of an SVG file (SVG_WRITING.md).
    File,
    /// By those of the clipboard, through one more transform.
    Clipboard,
}

pub struct Difference {
    pub name: String,
    pub detail: String,
}

/// All but the selection and the active layer is the same.
pub fn same_drawing(a: &Document, b: &Document) -> bool {
    a.layers == b.layers
        && a.symbols == b.symbols
        && a.artboards == b.artboards
        && a.artboard_options == b.artboard_options
        && a.document_setup == b.document_setup
        && a.print_preferences == b.print_preferences
}
pub fn same(a: &Document, b: &Document) -> bool {
    a.selected_layer == b.selected_layer
        && format!("{:?}", a.selection) == format!("{:?}", b.selection)
        && same_drawing(a, b)
}

/// The whole document as JSON. What has no JSON of its own is told by its debug text.
pub fn as_value(doc: &Document) -> Value {
    json!({
        "layers": doc.layers,
        "symbols": doc.symbols,
        "selected_layer": doc.selected_layer,
        "selection": doc.selection.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>(),
        "artboards": doc.artboards.iter().map(|a| fields_of(&format!("{a:?}"))).collect::<Vec<_>>(),
        "options": fields_of(&format!("{:?}", doc.artboard_options)),
        "setup": fields_of(&format!("{:?}", doc.document_setup)),
        "print": fields_of(&format!("{:?}", doc.print_preferences))
    })
}

/// A debug text cut into fields, so that a difference has a name. Every part of
/// the text is in the result.
fn fields_of(text: &str) -> Value {
    let mut fields = Map::new();
    let mut unnamed = 0;
    // The first field of a struct shall have a name of its own.
    for part in text.replace("{ ", "{, ").split(", ") {
        let (name, value) = part.split_once(": ").unwrap_or(("", part));
        let name = if name.is_empty() || fields.contains_key(name) {
            unnamed += 1;
            format!("{name}#{unnamed}")
        } else {
            name.to_string()
        };
        let number = value.trim_end_matches([' ', '}', ']']);
        let value = match number.parse::<f64>() {
            Ok(x) if x.is_finite() => json!([x, &value[number.len()..]]),
            _ => json!(value),
        };
        fields.insert(name, value);
    }
    Value::Object(fields)
}

fn near(a: f64, b: f64, tolerance: Tolerance, place: &str) -> bool {
    if a == b {
        return true;
    }
    let apart = (a - b).abs();
    let size = a.abs().max(b.abs());
    let in_gradient = place.contains("radient");
    match tolerance {
        Tolerance::Exact => false,
        Tolerance::Move => apart <= 1e-7 * size.max(1.0),
        Tolerance::Stored => {
            let on_page = [".artboards", ".setup", ".print"].iter().any(|p| place.starts_with(p));
            // A number so large that it has no six decimals is off by its last digit.
            (in_gradient || on_page) && apart < 6e-7 + 4e-16 * size
        }
        Tolerance::File | Tolerance::Clipboard => {
            let linear = ["a", "b", "c", "d"]
                .iter()
                .any(|m| place.ends_with(&format!("transform.{m}")) || place.contains(&format!("matrix.{m}")));
            if tolerance == Tolerance::File && linear {
                return false;
            }
            if place.contains(".Rgb.") && !in_gradient {
                return apart < 6e-7;
            }
            let steps = if tolerance == Tolerance::Clipboard { 4.0 } else { 1.0 };
            apart <= 2e-4 * steps + 1e-12 * size
        }
    }
}

/// Every way in which two documents differ; none when they are the same.
pub fn documents(a: &Document, b: &Document, tolerance: Tolerance) -> Vec<Difference> {
    if tolerance == Tolerance::Exact && same(a, b) {
        return vec![];
    }
    values(&as_value(a), &as_value(b), tolerance)
}

pub fn values(a: &Value, b: &Value, tolerance: Tolerance) -> Vec<Difference> {
    let mut found = vec![];
    collect(a, b, "", "", tolerance, &mut found);
    found
}

/// The name of a live element is its own kind, not `Live`.
fn live_kind(fields: &Map<String, Value>, key: &str) -> Option<String> {
    if key != "Live" {
        return None;
    }
    Some(fields.get(key)?.get("kind")?.as_str()?.to_string())
}

fn collect(a: &Value, b: &Value, name: &str, place: &str, tolerance: Tolerance, found: &mut Vec<Difference>) {
    const ENOUGH: usize = 30;
    if found.len() > ENOUGH {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
                let (u, v) = (x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null));
                if u.is_null() && v.is_null() {
                    continue;
                }
                let is_kind = key.starts_with(|c: char| c.is_uppercase()) && !matches!(&**key, "Rgb" | "Hsb" | "Cmyk");
                let name = if is_kind {
                    live_kind(x, key).or(live_kind(y, key)).unwrap_or(key.clone())
                } else {
                    format!("{name}.{key}")
                };
                collect(u, v, &name, &format!("{place}.{key}"), tolerance, found);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() != y.len() => found.push(Difference {
            name: format!("{name}: {} of them", if x.len() > y.len() { "fewer" } else { "more" }),
            detail: format!("{place}: {} -> {}: {a} -> {b}", x.len(), y.len()),
        }),
        (Value::Array(x), Value::Array(y)) => {
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                collect(u, v, name, &format!("{place}.{i}"), tolerance, found);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            if !near(x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0), tolerance, place) {
                found.push(Difference { name: name.to_string(), detail: format!("{place}: {a} -> {b}") });
            }
        }
        _ if a != b => {
            let how = if b.is_null() {
                " is gone"
            } else if a.is_null() {
                " is new"
            } else {
                ""
            };
            found.push(Difference { name: format!("{name}{how}"), detail: format!("{place}: {a} -> {b}") });
        }
        _ => {}
    }
}
