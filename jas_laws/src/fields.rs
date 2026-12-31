//! Which fields a comparison does not see: one value of a drawing is changed,
//! and the two drawings are compared in three ways. What nobody sees changed
//! can break without a sound, so the list must hold only what the pages let go.

use crate::compare::{Tolerance, documents, values};
use crate::drawing::build;
use crate::make_drawing::Maker;
use crate::saved_form::expected;
use crate::shrink::places;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Another value of the same kind, that jas can read.
fn another(value: &Value, at: &str) -> Option<Value> {
    let is_part = at.ends_with("opacity") || ["/Rgb/", "/Hsb/", "/Cmyk/"].iter().any(|c| at.contains(c));
    Some(match value {
        Value::Bool(b) => json!(!b),
        Value::Number(n) if n.is_u64() => json!(n.as_u64()? + 1),
        Value::Number(_) if is_part => json!(0.37),
        Value::Number(n) => json!(n.as_f64()? + 3.0),
        Value::String(s) => json!(match s.as_str() {
            "Preview" => "Outline",
            "normal" => "multiply",
            "Butt" => "Round",
            "Miter" => "Bevel",
            "Center" => "Inside",
            "TipAtEnd" => "CenterAtEnd",
            "None" => "Slash",
            _ => "zz",
        }),
        _ => return None,
    })
}

/// The last words of a place, without numbers and containers.
fn field_name(at: &str) -> String {
    const PLAIN: [&str; 6] = ["children", "layers", "symbols", "operands", "child", "common"];
    let words: Vec<&str> =
        at.split('/').filter(|w| !w.is_empty() && w.parse::<usize>().is_err() && !PLAIN.contains(w)).collect();
    words[words.len().saturating_sub(3)..].join(".")
}

pub fn print_unseen(drawings: u64) {
    // For each field: changed how often, and not seen by which comparison.
    let mut fields: BTreeMap<String, [u32; 4]> = BTreeMap::new();
    for seed in 1..=drawings {
        let mut maker = Maker::new(seed, 4, true);
        let drawing = maker.drawing();
        let Some(doc) = build(&drawing) else { continue };
        let places = places(&drawing);
        for _ in 0..60 {
            let at = maker.random.of(&places).clone();
            if at.starts_with("/settings") || at.starts_with("/selection") {
                continue;
            }
            let Some(new) = another(drawing.pointer(&at).unwrap(), &at) else { continue };
            let mut changed = drawing.clone();
            *changed.pointer_mut(&at).unwrap() = new;
            let Some(other) = build(&changed) else { continue };
            let counts = fields.entry(field_name(&at)).or_default();
            counts[0] += 1;
            counts[1] += u32::from(documents(&doc, &other, Tolerance::Exact).is_empty());
            counts[2] += u32::from(documents(&doc, &other, Tolerance::Stored).is_empty());
            if let (Some(a), Some(b)) = (expected(&doc), expected(&other)) {
                counts[3] += u32::from(values(&a, &b, Tolerance::File).is_empty());
            }
        }
    }
    println!("field: times changed; not seen by the exact comparison, by that of a reload, by that of a file");
    let unseen = |n: &[u32; 4]| n[1] + n[2] + n[3] > 0;
    for (name, n) in fields.iter().filter(|(_, n)| unseen(n)) {
        println!("{name}: {}; {}, {}, {}", n[0], n[1], n[2], n[3]);
    }
    println!("{} fields, {} always seen", fields.len(), fields.values().filter(|n| !unseen(n)).count());
}
