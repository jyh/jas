//! `KNOWN.tsv`: the breaks that are known and not mended.
//!
//! Each line names one: the bug in specification/BUGS.md, the law, words that
//! the break must contain, a circumstance that must hold (`found.rs`) or `-`,
//! and a case in `cases/known/`. The case must still break in just this way. When
//! it no longer does, the bug is mended and the line has to go: so the list can
//! only get shorter without somebody saying so.

use crate::case::ask;
use crate::found::{Break, CIRCUMSTANCES, Found};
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

/// What is wrong with the list and the fixed cases, in words; nothing when all
/// is as it is written.
pub fn check(entries: &[Entry]) -> Vec<String> {
    let mut wrong = vec![];
    for entry in entries {
        let name = &entry.case;
        match read_case(&home().join("cases/known").join(name)) {
            Err(e) => wrong.push(e),
            Ok(case) => {
                let mut found = Found::default();
                ask(&case, &mut found);
                if !found.breaks.iter().any(|b| entry.covers(b)) {
                    wrong.push(format!(
                        "cases/known/{name} no longer breaks the law {:?} ({}). If {} is mended, take the line out \
                         of KNOWN.tsv, move the case to cases/mended/, and take the bug out of \
                         specification/BUGS.md.",
                        entry.law, entry.words, entry.bug
                    ));
                }
            }
        }
    }
    let listed = |p: &PathBuf| entries.iter().any(|e| p.file_name().is_some_and(|n| *n == *e.case));
    for path in cases("known").iter().filter(|p| !listed(p)) {
        wrong.push(format!("{} stands in no line of KNOWN.tsv", path.display()));
    }
    for path in cases("mended") {
        match read_case(&path) {
            Err(e) => wrong.push(e),
            Ok(case) => {
                let mut found = Found::default();
                ask(&case, &mut found);
                for b in found.breaks {
                    wrong.push(format!("{} is broken again: {}: {}: {}", path.display(), b.law, b.what, b.detail));
                }
            }
        }
    }
    wrong
}
