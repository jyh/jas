//! *undo*, *redo* and *all the way*: the steps of a run.

use crate::compare::{Tolerance, documents, same, same_drawing};
use crate::drawing::without_selection;
use crate::found::Found;
use jas_dioxus::document::document::Document;
use jas_dioxus::document::model::Model;

/// What Undo and Redo should bring, beside the model that is asked.
#[derive(Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
}

/// How the model stood before a deed.
pub struct Before {
    pub doc: Document,
    steps: usize,
    can_undo: bool,
    can_redo: bool,
}

impl Before {
    pub fn of(model: &Model) -> Self {
        Before {
            doc: model.document().clone(),
            steps: model.journal_head(),
            can_undo: model.can_undo(),
            can_redo: model.can_redo(),
        }
    }
}

/// What the pages allow a deed besides one step for one change.
pub struct Deed<'a> {
    pub name: &'a str,
    /// The tool chooses at the press, which is no step; the drag after it is one.
    pub selects_first: bool,
    /// Moves that follow each other are one step.
    pub joins_moves: bool,
    /// A change of the selection alone is no step.
    pub may_only_select: bool,
}

impl History {
    /// A selecting command makes no step and changes nothing but the selection.
    pub fn after_selecting(&self, name: &str, before: &Before, model: &Model, found: &mut Found) {
        found.asked("undo");
        if model.journal_head() != before.steps || model.can_redo() != before.can_redo {
            found.add("undo", format!("{name}: a selecting command makes a step"), "");
        }
        if !same_drawing(&before.doc, model.document()) {
            found.add("others", format!("{name}: a selecting command changes the drawing"), "");
        }
    }

    pub fn after_deed(&mut self, deed: &Deed, before: &Before, model: &Model, found: &mut Found) {
        found.asked("undo");
        let name = deed.name;
        let (after, steps) = (model.document(), model.journal_head());
        let changed = !same(&before.doc, after);
        if steps == before.steps + 1 {
            if !changed {
                found.add("undo", format!("{name}: a step that changed nothing"), "");
            }
            self.after_new_step(deed, before, model, found);
        } else if steps == before.steps {
            let joined = deed.joins_moves && before.can_undo;
            if changed && joined {
                self.redo.clear();
            }
            let only_selected = deed.may_only_select && same_drawing(&before.doc, after);
            if changed && !joined && !only_selected {
                let first = documents(&before.doc, after, Tolerance::Exact).into_iter().next();
                let detail = first.map(|d| format!("{} {}", d.name, d.detail)).unwrap_or_default();
                found.add("undo", format!("{name}: a change that is no step"), detail);
            }
            if !changed && (model.can_undo() != before.can_undo || model.can_redo() != before.can_redo) {
                found.add("nothing", format!("{name}: nothing changed, but Undo or Redo did"), "");
            }
        } else if steps + 1 == before.steps && deed.joins_moves && !self.undo.is_empty() {
            // A row of joined moves that came back to where it began is no step any more.
            self.redo.clear();
            if let Some(first) = self.undo.pop()
                && !same_drawing(&first, after)
            {
                let differences = documents(&first, after, Tolerance::Exact);
                found.add_all("undo", &format!("{name}: moves that came back"), differences);
            }
        } else {
            found.add("undo", format!("{name}: {} steps for one deed", steps as i64 - before.steps as i64), "");
            self.undo.resize(steps, before.doc.clone());
        }
    }

    fn after_new_step(&mut self, deed: &Deed, before: &Before, model: &Model, found: &mut Found) {
        let name = deed.name;
        self.redo.clear();
        if model.can_redo() {
            found.add("undo", format!("{name}: a new step leaves something to redo"), "");
        }
        let mut copy = model.clone();
        copy.undo();
        let undone = copy.document().clone();
        let differences = if deed.selects_first {
            documents(&without_selection(&before.doc), &without_selection(&undone), Tolerance::Exact)
        } else {
            documents(&before.doc, &undone, Tolerance::Exact)
        };
        found.add_all("undo", name, differences);
        self.undo.push(if deed.selects_first { undone } else { before.doc.clone() });
        found.asked("redo");
        copy.redo();
        found.add_all("redo", name, documents(model.document(), copy.document(), Tolerance::Exact));
    }

    /// Undo or Redo was a step of the run itself.
    pub fn after_travel(&mut self, back: bool, before: &Document, after: &Document, found: &mut Found) {
        let law = if back { "undo" } else { "redo" };
        found.asked(law);
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        match from.pop() {
            Some(expected) => {
                to.push(before.clone());
                found.add_all(law, "in a run", documents(&expected, after, Tolerance::Exact));
            }
            None if !same(before, after) => found.add(law, "in a run: there was nothing to go to, and yet", ""),
            None => {}
        }
    }

    /// All the way back to `first`, and forward again.
    pub fn all_the_way(&self, first: &Document, model: &Model, found: &mut Found) {
        const LAW: &str = "all the way";
        let mut copy = model.clone();
        let steps = copy.journal_head();
        if steps != self.undo.len() {
            return;
        }
        found.asked(LAW);
        for i in (0..steps).rev() {
            if !copy.can_undo() {
                found.add(LAW, "a step cannot be undone", format!("step {} of {steps}", i + 1));
                return;
            }
            copy.undo();
        }
        if copy.can_undo() {
            found.add(LAW, "there is more to undo than was done", "");
        }
        let plain = without_selection;
        found.add_all(LAW, "all undone", documents(&plain(first), &plain(copy.document()), Tolerance::Exact));
        if let Some(start) = self.undo.first() {
            let differences = documents(start, copy.document(), Tolerance::Exact);
            found.add_all(LAW, "all undone, with the selection", differences);
        }
        for _ in 0..steps {
            copy.redo();
        }
        found.add_all(LAW, "all redone", documents(model.document(), copy.document(), Tolerance::Exact));
    }
}
