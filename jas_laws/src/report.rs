//! What a hunt says: a summary on the screen, and for each new break a case and
//! a text that can be pasted into an issue.

use crate::drawing::build;
use crate::hunt::{Kind, Result};
use crate::laws::{LAWS, sentence};
use crate::make_drawing::body;
use jas_dioxus::geometry::svg::document_to_svg;
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;

/// The counts, the known breaks that were met, and the new ones.
pub fn print(result: &Result) {
    let (seed, seconds) = result.slowest;
    println!("{} drawings in {:.0} s, the slowest, seed {seed}, in {seconds:.1} s", result.drawings, result.seconds);
    println!("\nlaw: how often asked");
    for (law, _) in LAWS {
        let of_law = |q: &str| q == *law || q.strip_prefix(law).is_some_and(|r| r.starts_with(": "));
        let parts = result.asked.iter().filter(|(q, _)| of_law(q));
        // Some laws count each of their parts, some count themselves as well.
        let n = result.asked.get(*law).copied().unwrap_or_else(|| parts.map(|(_, n)| n).sum());
        println!("  {law}: {}", if *law == "no crash" { "always".into() } else { n.to_string() });
    }
    let (known, new): (Vec<&Kind>, Vec<&Kind>) = result.kinds.iter().partition(|k| k.bug.is_some());
    if !known.is_empty() {
        println!("\nknown, by KNOWN.tsv:");
        for k in known {
            println!("  {}: {}: {} ({} times)", k.bug.as_deref().unwrap_or(""), k.law, k.what, k.times);
        }
    }
    if !new.is_empty() {
        println!("\nNEW:");
        for k in new {
            println!("  {}: {} ({} times, seed {})", k.law, k.what, k.times, k.seed);
        }
    }
}

/// One line for each deed: tried, and changed something. For whoever changes the maker.
pub fn print_deeds(result: &Result) {
    println!("\ndeed: tried, changed something");
    for (question, tried) in &result.asked {
        if let Some(deed) = question.strip_prefix("deed ").and_then(|q| q.strip_suffix(": tried")) {
            let changed = result.asked.get(&format!("deed {deed}: changed something")).copied().unwrap_or(0);
            println!("  {deed}: {tried}, {changed}");
        }
    }
}

fn file_name(kind: &Kind, n: usize) -> String {
    let words = format!("{} {}", kind.law, kind.what);
    let plain: String = words.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let parts: Vec<&str> = plain.split('-').filter(|p| !p.is_empty()).collect();
    let name: String = parts.join("-").chars().take(60).collect();
    format!("{n:02}-{}", name.trim_end_matches('-').to_lowercase())
}

/// A drawing in a few words: its layers and what is in them.
fn outline_of(elements: &Value, depth: usize, text: &mut String) {
    for element in elements.as_array().into_iter().flatten() {
        let (kind, fields) = body(element);
        let common = &fields["common"];
        let _ = write!(text, "{}- {}", "  ".repeat(depth), fields["kind"].as_str().unwrap_or(kind));
        for field in ["id", "name"] {
            if let Some(value) = common[field].as_str() {
                let _ = write!(text, ", {field} {value:?}");
            }
        }
        if common["locked"] == true {
            text.push_str(", locked");
        }
        if let Some(target) = fields["target"].as_str() {
            let _ = write!(text, ", of {target:?}");
        }
        text.push('\n');
        for part in ["children", "operands"] {
            outline_of(&fields[part], depth + 1, text);
        }
        if fields["child"].is_object() {
            outline_of(&Value::Array(vec![fields["child"].clone()]), depth + 1, text);
        }
    }
}

fn step_in_words(step: &Value) -> String {
    let short = |v: &Value| v.to_string().chars().take(300).collect::<String>();
    match step["k"].as_str().unwrap_or("") {
        "sel" => format!("select: `{}`", short(&step["op"])),
        "ops" => {
            let ops: Vec<String> = step["ops"].as_array().into_iter().flatten().map(short).collect();
            format!("in one step: `{}`", ops.join("`, `"))
        }
        "act" => {
            let mut words = format!("the action `{}` with `{}`", step["action"].as_str().unwrap_or(""), step["params"]);
            if step["rows"].is_array() {
                let _ = write!(words, ", rows `{}` marked in the Layers panel", step["rows"]);
            }
            words
        }
        "tool" => {
            let events = step["events"].as_array().cloned().unwrap_or_default();
            let points: Vec<String> =
                events.iter().map(|e| format!("{} {}, {}", e["kind"].as_str().unwrap_or(""), e["x"], e["y"])).collect();
            format!("the tool `{}`: {}", step["tool"].as_str().unwrap_or(""), points.join("; "))
        }
        other => other.to_string(),
    }
}

fn issue(kind: &Kind, name: &str) -> String {
    let mut drawing = String::new();
    outline_of(&kind.case["drawing"]["layers"], 0, &mut drawing);
    if kind.case["drawing"]["symbols"].as_array().is_some_and(|s| !s.is_empty()) {
        drawing.push_str("\nMasters:\n\n");
        outline_of(&kind.case["drawing"]["symbols"], 0, &mut drawing);
    }
    let steps = kind.case["steps"].as_array().cloned().unwrap_or_default();
    let mut list = String::new();
    for (i, step) in steps.iter().enumerate() {
        let _ = writeln!(list, "{}. {}", i + 1, step_in_words(step));
    }
    if steps.is_empty() {
        list.push_str("None: the drawing itself, saved and opened.\n");
    }
    let place = if kind.case["app"] == true { "in the app without a window" } else { "in the core" };
    let mut text = format!(
        "## {}: {}\n\nThe law: {}\n\nThe drawing (`{name}.svg`, `{name}.json`):\n\n{drawing}\nThe steps, {place}:\n\n{list}",
        kind.law,
        kind.what,
        sentence(&kind.law),
    );
    if !kind.detail.is_empty() {
        let _ = write!(text, "\nWhat differs:\n\n```\n{}\n```\n", kind.detail);
    }
    if !kind.circumstances.is_empty() {
        let _ = writeln!(text, "\nIn the drawing: {}.", kind.circumstances.join("; "));
    }
    let _ = write!(
        text,
        "\nMet {} times. To see it again: `cargo run -- case {name}.json` in `jas_laws/`, or \
         `cargo run -- seed {}` for the drawing in which it was found.\n",
        kind.times, kind.seed
    );
    text
}

/// Takes away the report of the run before, and the cases that it names.
/// Nothing else in the folder is touched.
pub fn clear(folder: &Path) {
    let report = folder.join("REPORT.md");
    let text = std::fs::read_to_string(&report).unwrap_or_default();
    for line in text.lines().filter(|l| l.starts_with("The drawing (`")) {
        for name in line.split('`').filter(|n| n.ends_with(".json") || n.ends_with(".svg")) {
            if !name.contains(['/', '\\']) {
                let _ = std::fs::remove_file(folder.join(name));
            }
        }
    }
    let _ = std::fs::remove_file(report);
}

/// Writes every new break into `folder`: its case, its drawing, and all texts in `REPORT.md`.
pub fn write(result: &Result, folder: &Path, commit: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut report = format!(
        "# What the laws of jas found\n\n{} drawings on commit {commit}. Each section below can be an issue. \
         Look at the thing in the app before you call it a bug: a law can be wrong too (jas_laws/README.md).\n",
        result.drawings
    );
    for (n, kind) in result.kinds.iter().filter(|k| k.bug.is_none()).enumerate() {
        let name = file_name(kind, n + 1);
        std::fs::write(folder.join(format!("{name}.json")), serde_json::to_string_pretty(&kind.case)? + "\n")?;
        if let Some(doc) = build(&kind.case["drawing"]) {
            std::fs::write(folder.join(format!("{name}.svg")), document_to_svg(&doc))?;
        }
        report.push('\n');
        report.push_str(&issue(kind, &name));
    }
    std::fs::write(folder.join("REPORT.md"), report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_takes_only_what_the_report_names() {
        let folder = std::env::temp_dir().join(format!("laws-clear-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["01-undo.json", "01-undo.svg", "02-mine.json"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        std::fs::write(folder.join("REPORT.md"), "The drawing (`01-undo.svg`, `01-undo.json`):\n").unwrap();
        clear(&folder);
        let left: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|f| f.file_name()).collect();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(left, ["02-mine.json"]);
    }
}
