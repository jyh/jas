//! *save*, *save twice* and *reload*.

use crate::compare::{Difference, Tolerance, as_value, documents, values};
use crate::drawing::{any_in, without_selection};
use crate::found::Found;
use crate::saved_form::{expected, has_rewritten_commands, may_be_told};
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::binary::{binary_to_document, document_to_binary};
use jas_dioxus::geometry::svg::{document_to_svg, open_svg_document, svg_unread_parts};

/// All three laws, asked of one drawing.
pub fn check(doc: &Document, found: &mut Found) {
    let first = found.breaks.len();
    reload(doc, found);
    let file = document_to_svg(doc);
    let opened = open_svg_document(&file);
    save(doc, &file, &opened, found);
    save_twice(&opened, found);
    found.note_circumstances(first, doc, doc);
}

fn named(name: impl Into<String>, detail: impl Into<String>) -> Vec<Difference> {
    vec![Difference { name: name.into(), detail: detail.into() }]
}

/// The form in which the app stores a drawing for the next visit, packed and plain.
fn reload(doc: &Document, found: &mut Found) {
    found.asked("reload");
    if any_in(doc, &has_rewritten_commands) {
        return;
    }
    let sorted = |doc: &Document| {
        let mut doc = doc.clone();
        doc.symbols.sort_by(|a, b| a.common().id.cmp(&b.common().id));
        doc
    };
    for packed in [true, false] {
        match binary_to_document(&document_to_binary(doc, packed)) {
            Ok(back) => {
                let differences = documents(&sorted(doc), &sorted(&back), Tolerance::Stored);
                found.add_all("reload", "after a reload", differences);
            }
            Err(e) => found.add("reload", "cannot be read again", e),
        }
    }
}

fn save(doc: &Document, file: &str, opened: &Document, found: &mut Found) {
    let Some(expected) = expected(doc) else { return };
    found.asked("save");
    let differences = values(&expected, &as_value(&without_selection(opened)), Tolerance::File);
    found.add_all("save", "saved and opened", differences);
    for told in svg_unread_parts(file) {
        if !may_be_told(told, doc) {
            found.add("save", format!("saved and opened: jas says that it left out {told}"), "");
        }
    }
}

fn save_twice(opened: &Document, found: &mut Found) {
    found.asked("save twice");
    let first = document_to_svg(opened);
    let second = document_to_svg(&open_svg_document(&first));
    if first == second {
        return;
    }
    let (a, b): (Vec<_>, Vec<_>) = (first.split_inclusive('>').collect(), second.split_inclusive('>').collect());
    let differences = match a.iter().zip(&b).find(|(a, b)| !differ_only_in_last_digits(a, b)) {
        None if a.len() == b.len() => return,
        None => named("the length", ""),
        Some((a, b)) => {
            let tag = a.trim_start().trim_start_matches('<').split([' ', '>']).next().unwrap_or("");
            let words = a.split(' ').zip(b.split(' ')).find(|(x, y)| x != y);
            let attribute = words.and_then(|(x, _)| x.split('=').next()).unwrap_or("");
            named(format!("<{tag}> {attribute}"), format!("{} | {}", a.trim(), b.trim()))
        }
    };
    found.add_all("save twice", "the second file", differences);
}

/// The two tags are the same but for numbers that are apart by at most two of
/// the last decimal that is written: SVG_WRITING.md does not promise the same letters.
fn differ_only_in_last_digits(a: &str, b: &str) -> bool {
    /// Cut where a number begins or ends.
    fn pieces(text: &str) -> Vec<String> {
        let mut pieces = vec![String::new()];
        let mut in_number = false;
        for c in text.chars() {
            let is_digit = c.is_ascii_digit() || c == '.' || c == '-';
            if is_digit != in_number {
                pieces.push(String::new());
                in_number = is_digit;
            }
            pieces.last_mut().unwrap().push(c);
        }
        pieces
    }
    // The box of a mask, which its filter and its ground have too, is worked out from numbers that are rounded
    // already, and so little of it cuts off nothing.
    let is_box = ["<mask ", "<filter id=\"jas-mf"].iter().any(|tag| a.trim_start().starts_with(tag))
        || a.ends_with(" data-jas-mask-helper=\"ground\"/>");
    let apart = if is_box { 1e-2 } else { 2.1e-4 };
    let near = |p: &str, q: &str| match (p.parse::<f64>(), q.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < apart,
        _ => false,
    };
    let (a, b) = (pieces(a), pieces(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| p == q || near(p, q))
}
