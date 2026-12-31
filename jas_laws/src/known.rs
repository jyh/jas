//! `KNOWN.tsv`: the breaks that are known and not mended.
//!
//! Each line names one: the bug in specification/BUGS.md, the law, words that
//! the break must contain, a circumstance that must hold (`found.rs`) or `-`,
//! and a case in `cases/known/`. The case must still break in just this way. When
//! it no longer does, the bug is mended and the line has to go: so the list can
//! only get shorter without somebody saying so.

use crate::case::{ask, circumstances_before_the_end};
use crate::found::{Break, CIRCUMSTANCES, Found};
use crate::hunt::{ENDLESS, end_of_child};
use crate::laws::LAWS;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct Entry {
    pub bug: String,
    pub law: String,
    pub words: String,
    pub circumstance: Option<String>,
    pub case: String,
}

impl Entry {
    pub fn covers(&self, b: &Break) -> bool {
        let holds = |c: &String| b.circumstances.contains(&c.as_str());
        b.law == self.law && b.what.contains(&self.words) && self.circumstance.as_ref().is_none_or(holds)
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The list. A line that is not well formed is an error, for it would cover nothing.
pub fn read(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries = vec![];
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [bug, law, words, circumstance, case] = fields[..] else {
            return Err(format!("line {}: five fields, parted by tabs, are wanted", n + 1));
        };
        if !LAWS.iter().any(|(name, _)| *name == law) {
            return Err(format!("line {}: there is no law {law:?}", n + 1));
        }
        if circumstance != "-" && !CIRCUMSTANCES.iter().any(|(name, _)| *name == circumstance) {
            return Err(format!("line {}: there is no circumstance {circumstance:?}", n + 1));
        }
        if words.is_empty() {
            return Err(format!("line {}: the words of the break are missing", n + 1));
        }
        entries.push(Entry {
            bug: bug.into(),
            law: law.into(),
            words: words.into(),
            circumstance: (circumstance != "-").then(|| circumstance.into()),
            case: case.into(),
        });
    }
    Ok(entries)
}

pub fn list() -> Result<Vec<Entry>, String> {
    let text = std::fs::read_to_string(home().join("KNOWN.tsv")).map_err(|e| format!("KNOWN.tsv: {e}"))?;
    read(&text).map_err(|e| format!("KNOWN.tsv, {e}"))
}

pub fn read_case(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The case files of a folder in `cases/`, by name.
pub fn cases(folder: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(home().join("cases").join(folder)).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> =
        files.map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    paths.sort();
    paths
}

/// What a fixed case breaks. A child asks first, so that a case which kills the
/// program is told like any other.
fn breaks_of(path: &Path) -> Result<Vec<Break>, String> {
    let case = read_case(path)?;
    // A case that is known not to end need not be waited for so long.
    let seconds = if case["waits"] == true { 3 } else { ENDLESS };
    if let Some(end) = end_of_child(&["case", &path.to_string_lossy(), "--endless", &seconds.to_string()]) {
        let circumstances = circumstances_before_the_end(&case);
        return Ok(vec![Break { law: "no crash", what: end.into(), detail: String::new(), circumstances }]);
    }
    let mut found = Found::default();
    ask(&case, &mut found);
    Ok(found.breaks)
}

/// What is wrong with the list and the fixed cases, in words; nothing when all
/// is as it is written.
pub fn check(entries: &[Entry]) -> Vec<String> {
    let mut wrong = vec![];
    for entry in entries {
        let name = &entry.case;
        match breaks_of(&home().join("cases/known").join(name)) {
            Err(e) => wrong.push(e),
            Ok(breaks) if breaks.iter().any(|b| entry.covers(b)) => {}
            Ok(_) => wrong.push(format!(
                "cases/known/{name} no longer breaks the law {:?} ({}). If {} is mended, take the line out of \
                 KNOWN.tsv, move the case to cases/mended/, and take the bug out of specification/BUGS.md.",
                entry.law, entry.words, entry.bug
            )),
        }
    }
    let listed = |p: &PathBuf| entries.iter().any(|e| p.file_name().is_some_and(|n| *n == *e.case));
    for path in cases("known").iter().filter(|p| !listed(p)) {
        wrong.push(format!("{} stands in no line of KNOWN.tsv", path.display()));
    }
    for path in cases("mended") {
        let name = path.strip_prefix(home()).unwrap_or(&path).display().to_string();
        match breaks_of(&path) {
            Err(e) => wrong.push(e),
            Ok(breaks) => wrong
                .extend(breaks.iter().map(|b| format!("{name} is broken again: {}: {}: {}", b.law, b.what, b.detail))),
        }
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Entry {
        read(line).unwrap().remove(0)
    }

    fn a_break(law: &'static str, what: &str, circumstances: Vec<&'static str>) -> Break {
        Break { law, what: what.into(), detail: String::new(), circumstances }
    }

    #[test]
    fn a_line_covers_only_its_law_its_words_and_its_circumstance() {
        let circumstance = CIRCUMSTANCES[0].0;
        let entry = one(&format!("1\tundo\tmove: x\t{circumstance}\ta.json"));
        assert!(entry.covers(&a_break("undo", "move: x is changed", vec![circumstance])));
        assert!(!entry.covers(&a_break("redo", "move: x is changed", vec![circumstance])));
        assert!(!entry.covers(&a_break("undo", "move: y is changed", vec![circumstance])));
        assert!(!entry.covers(&a_break("undo", "move: x is changed", vec![])));
        assert!(one("1\tundo\tmove\t-\ta.json").covers(&a_break("undo", "move: y", vec![])));
    }

    #[test]
    fn a_line_that_would_cover_nothing_or_all_is_an_error() {
        assert!(read("1\tundo\tmove\ta.json").is_err());
        assert!(read("1\tundoo\tmove\t-\ta.json").is_err());
        assert!(read("1\tundo\tmove\tnever heard of\ta.json").is_err());
        assert!(read("1\tundo\t\t-\ta.json").is_err());
        assert!(read("# a remark\n\n").unwrap().is_empty());
    }

    #[test]
    fn every_bug_in_the_list_is_in_the_page_of_bugs() {
        let page = std::fs::read_to_string(home().join("../specification/BUGS.md")).unwrap();
        for entry in list().unwrap() {
            let is_number = entry.bug.parse::<u32>().is_ok();
            assert!(!is_number || page.contains(&format!("\n| {} |", entry.bug)), "{} is not in BUGS.md", entry.bug);
        }
    }
}
