//! One drawing and what is done to it, step by step, with the laws asked after
//! each step.

use crate::compare::{Tolerance, documents, same};
use crate::deed;
use crate::drawing::{Path, as_json, has_a_row, ids, paths};
use crate::found::{ENDLESS_BOOLEANS, Found};
use crate::laws::history::{Before, Deed, History};
use crate::laws::{booleans, keys, locked, order, others, place};
use crate::make_drawing::body;
use crate::make_steps::Sight;
use jas_dioxus::app_driver::AppDriver;
use jas_dioxus::document::document::Document;
use jas_dioxus::document::model::Model;
use jas_dioxus::document::op_apply::selection_clipboard_svg;
use jas_dioxus::geometry::element::Element;
use jas_dioxus::tools::tool::CanvasTool;
use serde_json::{Value, json};
use std::collections::HashSet;

/// Where the drawing lives: in the core alone, or in the app without a window.
enum Host {
    Core(Box<Model>),
    App(Box<AppDriver>),
}

pub struct Run {
    host: Host,
    history: History,
    clipboard: Option<String>,
    /// Does also the steps that are known not to end.
    pub waits: bool,
}

impl Run {
    pub fn new(doc: Document, in_app: bool) -> Self {
        let model = Model::new(doc, None);
        let host = if in_app { Host::App(Box::new(AppDriver::new(model))) } else { Host::Core(Box::new(model)) };
        Run { host, history: History::default(), clipboard: None, waits: false }
    }

    fn model(&mut self) -> &mut Model {
        self.parts().0
    }

    fn parts(&mut self) -> (&mut Model, &mut History) {
        let model = match &mut self.host {
            Host::Core(model) => &mut **model,
            Host::App(app) => app.model(),
        };
        (model, &mut self.history)
    }

    pub fn document(&mut self) -> Document {
        self.model().document().clone()
    }

    /// Does one step and asks the laws that speak of it.
    pub fn step(&mut self, step: &Value, found: &mut Found) {
        let first = found.breaks.len();
        let before = Before::of(self.model());
        if !self.waits && does_not_end(step, &before.doc) {
            return;
        }
        match step["k"].as_str().unwrap_or("") {
            "sel" => self.select(&step["op"], &before, found),
            "undo" => {
                self.model().undo();
                let after = self.document();
                self.history.after_travel(true, &before.doc, &after, found);
            }
            "redo" => {
                self.model().redo();
                let after = self.document();
                self.history.after_travel(false, &before.doc, &after, found);
            }
            "copy" => {
                self.copy(&before.doc);
            }
            "cut" => {
                if self.copy(&before.doc) {
                    deed::step(self.model(), &json!({"op": "delete_selection"}));
                }
                self.one_deed("cut", &before, |_| {}, found);
            }
            "ops" => self.operations(step, &before, found),
            "act" => self.action(step, &before, found),
            "tool" => self.tool(step, &before, found),
            _ => {}
        }
        let after = self.document();
        found.note_circumstances(first, &before.doc, &after);
    }

    /// Whether there was something to copy.
    fn copy(&mut self, doc: &Document) -> bool {
        let copied = selection_clipboard_svg(doc);
        let is_some = copied.is_some();
        self.clipboard = copied.or(self.clipboard.take());
        is_some
    }

    fn select(&mut self, op: &Value, before: &Before, found: &mut Found) {
        let name = op["op"].as_str().unwrap_or("");
        let done = deed::apply(self.model(), op, None);
        count_deed(found, name, None);
        let after = self.document();
        let (model, history) = self.parts();
        history.after_selecting(name, before, model, found);
        if done.is_ok() {
            locked::check_selection(name, &before.doc, &after, found);
        }
    }

    /// The laws of the history; `allow` says what the pages allow this deed.
    fn one_deed(&mut self, name: &str, before: &Before, allow: impl Fn(&mut Deed), found: &mut Found) {
        let mut deed = Deed { name, selects_first: false, joins_moves: false, may_only_select: false };
        allow(&mut deed);
        let (model, history) = self.parts();
        history.after_deed(&deed, before, model, found);
    }

    fn operations(&mut self, step: &Value, before: &Before, found: &mut Found) {
        let ops = step["ops"].as_array().cloned().unwrap_or_default();
        let clipboard = self.clipboard.clone();
        let (mut names, mut changing) = (vec![], vec![]);
        let model = self.model();
        model.begin_txn();
        for op in &ops {
            let name = op["op"].as_str().unwrap_or("").to_string();
            let was = model.document().clone();
            let done = deed::apply(model, op, clipboard.as_deref());
            let is = model.document().clone();
            let changed = !same(&was, &is);
            count_deed(found, &name, Some(changed));
            if changed {
                changing.push(name.clone());
            }
            match done {
                Err(refusal) => {
                    found.asked("nothing");
                    let deed = format!("{name}, refused as {refusal}");
                    found.add_all("nothing", &deed, documents(&was, &is, Tolerance::Exact));
                }
                Ok(()) => {
                    others::check_op(op, &was, &is, found);
                    place::check(op, &was, &is, found);
                    let operation = op["operation"].as_str().unwrap_or("");
                    match name.as_str() {
                        "x_boolean" => booleans::check(operation, &was, &is, found),
                        "x_make_compound" => booleans::check_make(operation, &was, &is, found),
                        "x_expand_compound" => booleans::check_expand(&was, &is, found),
                        _ => {}
                    }
                }
            }
            order::check(&name, &was, &is, found);
            names.push(name);
        }
        model.commit_txn();
        // The journal sees only the operations of the log, not those that begin with `x_`. A step
        // may join the one before when it holds a move, also one by 0, and nothing else that the
        // journal sees has changed something.
        let is_move = |n: &String| n == "move_selection" || n == "move_by_ids";
        let joins_moves = names.iter().any(is_move) && changing.iter().filter(|n| !n.starts_with("x_")).all(is_move);
        self.one_deed(&names.join("+"), before, |d| d.joins_moves = joins_moves, found);
    }

    fn action(&mut self, step: &Value, before: &Before, found: &mut Found) {
        let action = step["action"].as_str().unwrap_or("");
        let name = format!("action {action}");
        if let Host::App(app) = &mut self.host {
            if step["rows"].is_array() {
                let rows: Vec<Path> = serde_json::from_value(step["rows"].clone()).unwrap_or_default();
                let mut seen = HashSet::new();
                let is_row = |p: &Path| has_a_row(&before.doc, p);
                app.mark_rows(rows.into_iter().filter(|p| is_row(p) && seen.insert(p.clone())).collect());
            }
            let params = step["params"].as_object().cloned().unwrap_or_default();
            app.act(action, &params, step["panel"].as_str());
        }
        self.close_step(&name, found);
        let after = self.document();
        count_deed(found, &name, Some(!same(&before.doc, &after)));
        order::check(&name, &before.doc, &after, found);
        others::check_action(step, &before.doc, &after, found);
        if let Some(operation) = action.strip_prefix("boolean_") {
            booleans::check(operation, &before.doc, &after, found);
        }
        let allow = |d: &mut Deed| {
            d.may_only_select = true;
            d.joins_moves = action == "nudge_selection";
        };
        self.one_deed(&name, before, allow, found);
    }

    fn close_step(&mut self, name: &str, found: &mut Found) {
        if self.model().in_txn() {
            found.add("undo", format!("{name} leaves a step open"), "");
            self.model().commit_txn();
        }
    }

    fn tool(&mut self, step: &Value, before: &Before, found: &mut Found) {
        let kind = step["tool"].as_str().unwrap_or("selection");
        let name = format!("tool {kind}");
        let mut tool = jas_dioxus::recorder::replay::build_gesture_tool(kind);
        let model = self.model();
        // A point of the window is a point of the page.
        model.zoom_level = 1.0;
        model.view_offset_x = 0.0;
        model.view_offset_y = 0.0;
        tool.activate(model);
        for event in step["events"].as_array().into_iter().flatten() {
            let (x, y) = (event["x"].as_f64().unwrap_or(0.0), event["y"].as_f64().unwrap_or(0.0));
            let (shift, alt) = (event["shift"] == json!(true), event["alt"] == json!(true));
            match event["kind"].as_str().unwrap_or("") {
                "press" => tool.on_press(model, x, y, shift, alt),
                "move" => tool.on_move(model, x, y, shift, alt, true),
                _ => tool.on_release(model, x, y, shift, alt),
            }
        }
        tool.deactivate(model);
        self.close_step(&name, found);
        // Alt and a click with one of these opens a dialog, beside which nobody can work.
        if let Host::App(app) = &mut self.host
            && matches!(kind, "scale" | "rotate" | "shear")
            && step["events"][0]["alt"] == json!(true)
        {
            app.act("dismiss_dialog", &Default::default(), None);
            // The window does this when a dialog closes.
            app.model().restore_preview_snapshot();
            app.model().clear_preview_snapshot();
        }
        let after = self.document();
        count_deed(found, &name, Some(!same(&before.doc, &after)));
        order::check(&name, &before.doc, &after, found);
        locked::check_tool(kind, &before.doc, &after, found);
        keys::check(kind, &step["events"], &before.doc, &after, found);
        let allow = |d: &mut Deed| {
            d.may_only_select = true;
            d.selects_first = kind.ends_with("selection");
        };
        self.one_deed(&name, before, allow, found);
    }

    /// After the last step.
    pub fn end(&mut self, first: &Document, found: &mut Found) {
        // A step that could not be undone by itself is told already.
        if found.breaks.iter().any(|b| b.law == "undo") {
            return;
        }
        let (model, history) = self.parts();
        history.all_the_way(first, model, found);
    }

    /// What the maker may know for its next step.
    pub fn sight(&mut self) -> Sight {
        let clipboard = self.clipboard.is_some();
        let doc = self.model().document();
        let paths = paths(doc);
        let kinds = paths.iter().map(|p| words(doc.get_element(p).unwrap())).collect();
        let spots = paths.iter().flat_map(|p| spots(doc, p).into_iter().map(|(x, y)| (p.clone(), x, y))).collect();
        Sight {
            kinds,
            spots,
            paths,
            ids: ids(doc),
            masters: doc.symbols.iter().filter_map(|s| s.common().id.clone()).collect(),
            artboards: doc.artboards.iter().map(|a| a.id.clone()).collect(),
            clipboard,
        }
    }
}

/// The step holds a boolean operation that is known not to end on this drawing.
pub fn does_not_end(step: &Value, doc: &Document) -> bool {
    let is_boolean = |name: &Value| name.as_str().is_some_and(|n| n.contains("boolean") || n.contains("compound"));
    let is_one =
        is_boolean(&step["action"]) || step["ops"].as_array().into_iter().flatten().any(|op| is_boolean(&op["op"]));
    is_one && ENDLESS_BOOLEANS.iter().any(|(_, holds)| holds(doc, doc))
}

/// How often a deed was tried, and how often it changed something. What is
/// tried often and never does anything tests nothing.
fn count_deed(found: &mut Found, name: &str, changed: Option<bool>) {
    found.asked(format!("deed {name}: tried"));
    if changed == Some(true) {
        found.asked(format!("deed {name}: changed something"));
    }
}

/// The words of [`Sight::kinds`].
fn words(element: &Element) -> String {
    let value = as_json(element);
    let (kind, fields) = body(&value);
    let mut words = format!(" {} ", fields["kind"].as_str().unwrap_or(kind));
    if element.common().mask.is_some() {
        words += " mask ";
    }
    if !fields["stroke"].is_null() {
        words += " stroke ";
    }
    if !fields["fill_gradient"].is_null() || !fields["stroke_gradient"].is_null() {
        words += " gradient ";
    }
    words
}

/// Some points of the element at `path`, on the page.
fn spots(doc: &Document, path: &Path) -> Vec<(f64, f64)> {
    let value = as_json(doc.get_element(path).unwrap());
    let (kind, fields) = body(&value);
    let f = |name: &str| fields[name].as_f64().unwrap_or(0.0);
    let point = |v: &Value, x: usize, y: usize| (v[x].as_f64().unwrap_or(0.0), v[y].as_f64().unwrap_or(0.0));
    let middle = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (x, y, w, h) = (f("x"), f("y"), f("width"), f("height"));
    let mut points = match kind.as_str() {
        "Rect" | "Text" => vec![(x, y), (x + w / 2.0, y + h / 2.0), (x + w, y + 3.0)],
        "Ellipse" => vec![(f("cx"), f("cy")), (f("cx") + f("rx"), f("cy"))],
        "Line" => {
            let (a, b) = ((f("x1"), f("y1")), (f("x2"), f("y2")));
            vec![a, middle(a, b)]
        }
        "Polyline" | "Polygon" => fields["points"].as_array().unwrap().iter().map(|p| point(p, 0, 1)).collect(),
        "Path" | "TextPath" => {
            let mut ends = vec![];
            for command in fields["d"].as_array().unwrap() {
                if let Some(c) = command.as_object().and_then(|o| o.values().next()) {
                    ends.push((c["x"].as_f64().unwrap_or(0.0), c["y"].as_f64().unwrap_or(0.0)));
                }
            }
            let mut points: Vec<(f64, f64)> = ends.windows(2).map(|e| middle(e[0], e[1])).collect();
            points.extend(ends);
            points
        }
        _ => vec![],
    };
    for n in (1..=path.len()).rev() {
        if let Some(t) = doc.get_element(&path[..n].to_vec()).unwrap().common().transform {
            for p in &mut points {
                *p = t.apply_point(p.0, p.1);
            }
        }
    }
    points.retain(|p| p.0.is_finite() && p.1.is_finite());
    points
}
