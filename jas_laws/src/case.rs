//! One case: a drawing and the steps done to it, with every law asked.
//!
//! A case is JSON, so that it can be written down, made smaller and asked again:
//! `drawing` and `steps` as the makers make them, `app` true when it runs in
//! the app without a window, `choice`, a number by which some laws choose what
//! they try, and `waits` true when known endless steps are to be done too.

use crate::compare::same;
use crate::deed::restart_ids;
use crate::drawing::build;
use crate::found::{Found, circumstances};
use crate::laws::{one_step, place, saving, there_and_back, ways};
use crate::make_drawing::Maker;
use crate::random::Random;
use crate::run::Run;
use jas_dioxus::document::document::Document;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Everything about the case of a seed. All of it follows from the seed alone,
/// so the number is enough to make the case again.
pub struct Plan {
    pub seed: u64,
    size: usize,
    wild: bool,
    in_app: bool,
    deeds: usize,
    /// In how many of a hundred deeds a menu, a panel or a tool is used.
    actions: usize,
    /// Shapes that lie over each other, for the boolean operations.
    overlapping: bool,
}

impl Plan {
    pub fn of(seed: u64) -> Self {
        let mut random = Random::new(seed ^ 0x6A61_735F_6C61_7773);
        let in_app = random.chance(55);
        let most = *random.of(&[2, 5, 10, 20]);
        let longest = *random.of(&[3, 6, 14]);
        Plan {
            seed,
            size: 1 + random.below(most),
            wild: random.chance(25),
            in_app,
            deeds: if random.chance(15) { 0 } else { 1 + random.below(longest) },
            actions: if in_app { *random.of(&[30, 60, 90]) } else { 0 },
            overlapping: random.chance(15),
        }
    }

    /// Makes the case and asks the laws while it is made, for each step is
    /// chosen by what the drawing holds by then. `on_change` gets the case
    /// before anything is asked, and again before each step.
    pub fn run(&self, found: &mut Found, on_change: &mut dyn FnMut(&Value)) -> Value {
        let mut maker = Maker::new(self.seed, self.size, self.wild);
        let drawing = if self.overlapping { maker.overlapping_drawing() } else { maker.drawing() };
        let mut case = json!({"drawing": drawing, "steps": [], "app": self.in_app, "choice": self.seed});
        // For the drawing alone can be deadly too.
        on_change(&case);
        let mut deeds = self.deeds;
        let mut first = self.overlapping;
        ask_with(&mut case, found, &mut |run, case, found| {
            if deeds == 0 {
                return false;
            }
            deeds -= 1;
            let sight = run.sight();
            let steps = if std::mem::take(&mut first) {
                maker.boolean_steps(&sight, self.in_app)
            } else {
                maker.steps(&sight, self.actions)
            };
            for step in steps {
                case["steps"].as_array_mut().unwrap().push(step.clone());
                on_change(case);
                run.step(&step, found);
            }
            true
        });
        case
    }
}

/// Asks the laws of a case that is written down.
pub fn ask(case: &Value, found: &mut Found) {
    let mut steps = case["steps"].as_array().cloned().unwrap_or_default().into_iter();
    ask_with(&mut case.clone(), found, &mut |run, _, found| match steps.next() {
        Some(step) => {
            run.step(&step, found);
            true
        }
        None => false,
    });
}

/// Tells `say` what is special in a case before its last step, the one that did
/// not come back; and what is special after it, should it come back here: then
/// it was a law's question that did not, about the drawing that the step made.
pub fn circumstances_at_the_end(case: &Value, say: &mut dyn FnMut(Vec<&'static str>)) {
    let Some(doc) = build(&case["drawing"]) else { return };
    restart_ids();
    let mut run = Run::new(doc, case["app"] == json!(true));
    let steps = case["steps"].as_array().map(|s| s.as_slice()).unwrap_or_default();
    let (others, last) = steps.split_at(steps.len().saturating_sub(1));
    for steps in [others, last] {
        for step in steps {
            run.step(step, &mut Found::default());
        }
        let doc = run.document();
        say(circumstances(&doc, &doc));
    }
}

thread_local!(static PANIC: RefCell<String> = const { RefCell::new(String::new()) });

/// Keeps the words of a panic for the report, in place of printing them.
pub fn keep_panics() {
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let file = place.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let message = info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .or(info.payload().downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        let words: String = message.chars().take(90).collect();
        PANIC.with(|p| *p.borrow_mut() = format!("{file} {}", words.replace('\n', " ")));
    }));
}

type NextSteps<'a> = dyn FnMut(&mut Run, &mut Value, &mut Found) -> bool + 'a;

fn ask_with(case: &mut Value, found: &mut Found, next: &mut NextSteps) {
    let Some(doc) = build(&case["drawing"]) else { return };
    restart_ids();
    let mut last_seen = doc.clone();
    let caught = catch_unwind(AssertUnwindSafe(|| {
        saving::check(&doc, found);
        let mut run = Run::new(doc.clone(), case["app"] == json!(true));
        run.waits = case["waits"] == json!(true);
        while next(&mut run, case, found) {
            last_seen = run.document();
        }
        run.end(&doc, found);
        let last = run.document();
        ask_at_the_end(&doc, &last, case, found);
    }));
    if caught.is_err() {
        found.add("no crash", PANIC.with(|p| p.borrow().clone()), "");
        found.note_circumstances(found.breaks.len() - 1, &last_seen, &last_seen);
    }
}

/// The laws that are asked of a drawing as such.
fn ask_at_the_end(first: &Document, last: &Document, case: &Value, found: &mut Found) {
    let in_app = case["app"] == json!(true);
    let choice = case["choice"].as_u64().unwrap_or(0);
    // Where an id stands twice, one is lost at the next opening. That is told
    // already, by the law of order.
    let is_whole = !found.breaks.iter().any(|b| b.law == "order");
    if is_whole && !same(first, last) {
        saving::check(last, found);
    }
    there_and_back::check(last, found);
    place::check_moves(last, choice, found);
    if in_app {
        ways::check(last, choice, found);
    } else {
        one_step::check(first, last, case["steps"].as_array().map_or(&[], |s| s.as_slice()), found);
    }
}
