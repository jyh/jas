//! Making a case smaller while it still breaks the same law in the same words.

use crate::make_drawing::body;
use serde_json::{Value, json};

const KINDS: [&str; 11] =
    ["Rect", "Ellipse", "Line", "Polyline", "Polygon", "Path", "Text", "TextPath", "Group", "Layer", "Live"];

fn is_element(value: &Value) -> bool {
    value.as_object().is_some_and(|o| o.len() == 1 && KINDS.contains(&o.keys().next().unwrap().as_str()))
}

/// The smallest case found within `tries` questions. `breaks` says of a case
/// whether it still shows the fault.
pub fn shrink(case: &Value, mut tries: usize, mut breaks: impl FnMut(&Value) -> bool) -> Value {
    let mut best = case.clone();
    loop {
        let mut smaller = smaller_ones(&best);
        smaller.sort_by_cached_key(weight);
        let size = (weight(&best), best.to_string());
        let next = smaller.into_iter().find(|c| {
            // Lighter, or as light and earlier in the alphabet: so it ends.
            if tries == 0 || (weight(c), c.to_string()) >= size {
                return false;
            }
            tries -= 1;
            breaks(c)
        });
        match next {
            Some(case) => best = case,
            None => return best,
        }
    }
}

/// How large a case is to a reader: its length, and more for what is special.
pub fn weight(case: &Value) -> usize {
    const SPECIAL: usize = 40;
    fn special(value: &Value, key: &str) -> usize {
        match value {
            Value::Object(fields) => fields.iter().map(|(k, v)| special(v, k)).sum(),
            Value::Array(list) => list.iter().map(|v| special(v, key)).sum(),
            Value::Number(n) if key == "opacity" && ![1.0, 100.0].contains(&n.as_f64().unwrap()) => SPECIAL,
            Value::String(s) if ["visibility", "mode"].contains(&key) && s != "Preview" && s != "normal" => SPECIAL,
            _ => 0,
        }
    }
    case.to_string().len() + special(case, "")
}

/// All JSON pointers into a value.
pub fn places(value: &Value) -> Vec<String> {
    fn collect(value: &Value, at: &str, found: &mut Vec<String>) {
        found.push(at.to_string());
        match value {
            Value::Object(fields) => {
                for (key, v) in fields {
                    collect(v, &format!("{at}/{}", key.replace('~', "~0").replace('/', "~1")), found);
                }
            }
            Value::Array(list) => {
                for (i, v) in list.iter().enumerate() {
                    collect(v, &format!("{at}/{i}"), found);
                }
            }
            _ => {}
        }
    }
    let mut found = vec![];
    collect(value, "", &mut found);
    found
}

/// Every case that is one change away and simpler at that place. Many of them
/// are no drawing at all; those break nothing and fall out by themselves.
fn smaller_ones(case: &Value) -> Vec<Value> {
    let mut found = vec![];
    for at in places(case) {
        if ["", "/drawing", "/app", "/choice"].contains(&at.as_str()) {
            continue;
        }
        let value = case.pointer(&at).unwrap();
        let in_steps = at.starts_with("/steps");
        let mut simpler = simpler_values(value, &at);
        if is_element(value) {
            simpler.extend(simpler_elements(value));
        }
        for new in simpler {
            let mut copy = case.clone();
            *copy.pointer_mut(&at).unwrap() = new;
            found.push(copy);
        }
        match value {
            Value::Array(list) => found.extend((0..list.len()).rev().flat_map(|i| without_item(case, &at, i))),
            Value::Object(fields) if !is_element(value) && !in_steps => {
                let must_stay = |key: &str| is_name_of_artboard(&format!("{at}/{key}"));
                for key in fields.keys().filter(|key| !must_stay(key)) {
                    let mut copy = case.clone();
                    copy.pointer_mut(&at).unwrap().as_object_mut().unwrap().remove(key);
                    found.push(copy);
                }
            }
            _ => {}
        }
    }
    found
}

/// A part of the element in its place, or a small rect.
fn simpler_elements(element: &Value) -> Vec<Value> {
    let (kind, fields) = body(element);
    let mut found = vec![];
    for part in ["children", "operands"] {
        found.extend(fields[part].as_array().into_iter().flatten().cloned());
    }
    if fields["child"].is_object() {
        found.push(fields["child"].clone());
    }
    let is_bare = fields["fill"].is_null() && fields["stroke"].is_null();
    if kind != "Layer" && !(kind == "Rect" && is_bare) {
        let rect = |common: Value| {
            json!({"Rect": {
                "x": 0.0, "y": 0.0, "width": 10.0, "height": 10.0, "rx": 0.0, "ry": 0.0, "fill": null,
                "stroke": null, "common": common
            }})
        };
        let mut plain = json!({"opacity": 1.0, "transform": null, "locked": false, "visibility": "Preview"});
        if !fields["common"]["id"].is_null() {
            plain["id"] = fields["common"]["id"].clone();
        }
        found.push(rect(fields["common"].clone()));
        found.push(rect(plain));
    }
    found
}

fn simpler_values(value: &Value, at: &str) -> Vec<Value> {
    let field = at.rsplit('/').next().unwrap_or("");
    let in_steps = at.starts_with("/steps");
    match value {
        Value::Bool(true) => vec![json!(false)],
        Value::Number(_) if field == "a" && ["/Rgb/", "/Hsb/", "/Cmyk/"].iter().any(|c| at.contains(c)) => vec![],
        Value::Number(n) if field == "opacity" || field == "aspect_ratio" || field.ends_with("_scale") => {
            let full = if field == "opacity" && !at.contains("/stops/") { 1.0 } else { 100.0 };
            if n.as_f64() == Some(full) { vec![] } else { vec![json!(full)] }
        }
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            let rank = |y: f64| {
                let round = [0.0, 1.0, 10.0, 100.0].iter().position(|r| *r == y);
                round.unwrap_or(if y.fract() == 0.0 { 4 } else { 5 })
            };
            let tries = [0.0, 1.0, 10.0, 100.0, x.round()];
            tries.into_iter().filter(|y| rank(*y) < rank(x)).map(|y| json!(y)).collect()
        }
        Value::Number(n) if n.as_f64() > Some(0.0) => vec![json!(0)],
        Value::String(s) if field == "visibility" => plain_unless(s, "Preview"),
        Value::String(s) if field == "mode" => plain_unless(s, "normal"),
        Value::String(_) if ["tool", "operation", "kind", "k"].contains(&field) || is_name_of_artboard(at) => vec![],
        Value::String(s) => {
            let mut found = vec![];
            // Any other word stands for one of a few.
            if s.len() > 1 && ["name", "content", "id", "font_family", "color"].contains(&field) {
                found.push(json!("a"));
            }
            if !s.is_empty() && field != "op" {
                found.push(Value::Null);
            }
            found
        }
        Value::Object(_) if !is_element(value) && !in_steps => vec![Value::Null],
        _ => vec![],
    }
}
/// An artboard always has a name (ARTBOARDS_PRINT.md).
fn is_name_of_artboard(at: &str) -> bool {
    at.starts_with("/drawing/artboards/") && at.ends_with("/name")
}
fn plain_unless(value: &str, plain: &str) -> Vec<Value> {
    if value == plain { vec![] } else { vec![json!(plain)] }
}

/// The case without item `i` of the list at `at`; when that was an element of
/// the drawing, also with the paths in the steps led past the gap.
fn without_item(case: &Value, at: &str, i: usize) -> Vec<Value> {
    let mut plain = case.clone();
    plain.pointer_mut(at).unwrap().as_array_mut().unwrap().remove(i);
    let mut found = vec![];
    if let Some(gone) = tree_path(&format!("{at}/{i}")) {
        let mut led = plain.clone();
        lead_past(&mut led["steps"], &gone);
        lead_past(&mut led["drawing"]["selection"], &gone);
        if led != plain {
            found.push(led);
        }
    }
    found.push(plain);
    found
}

/// The tree path of the element at a JSON pointer.
fn tree_path(pointer: &str) -> Option<Vec<u64>> {
    let mut words = pointer.strip_prefix("/drawing/layers/")?.split('/');
    let mut path = vec![words.next()?.parse().ok()?];
    while let Some(kind) = words.next() {
        if !KINDS.contains(&kind) || words.next() != Some("children") {
            return None;
        }
        path.push(words.next()?.parse().ok()?);
    }
    Some(path)
}

fn lead_past(value: &mut Value, gone: &[u64]) {
    let last = gone.len() - 1;
    match value {
        Value::Array(path) if !path.is_empty() && path.iter().all(|x| x.is_u64()) => {
            let siblings = path.len() > last && path[..last].iter().zip(gone).all(|(x, y)| x.as_u64() == Some(*y));
            if siblings && path[last].as_u64() > Some(gone[last]) {
                path[last] = json!(path[last].as_u64().unwrap() - 1);
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|v| lead_past(v, gone)),
        Value::Object(fields) => {
            for (key, v) in fields {
                if key != "element" && (key != "params" || v.get("path").is_some()) {
                    lead_past(v, gone);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_break_does_not_need_goes() {
        let rect = |id: &str| json!({"Rect": {"x": 3.7, "fill": null, "stroke": null, "common": {"id": id}}});
        let case = json!({
            "drawing": {"layers": [{"Layer": {"children": [rect("one"), rect("two")], "common": {}}}], "selection": []},
            "steps": [{"kind": "undo"}, {"kind": "redo"}]
        });
        let small = shrink(&case, 10_000, |c| c.to_string().contains("two") && c.to_string().contains("redo"));
        assert!(small.to_string().contains("two") && small.to_string().contains("redo"));
        assert!(!small.to_string().contains("one") && !small.to_string().contains("undo"));
        assert!(weight(&small) < weight(&case));
    }
}
