//! The rows of a panel's list under a hand: what the Layers panel remembers of
//! its rows goes along when the drawing changes, and a row is dragged to another
//! place (layers.yaml, "Drag-and-Drop"). The shell says where the pointer is and
//! draws the mark that it is answered; the rules are `document::layers_drop`'s,
//! which the web uses too.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::document::layers_drop::{drop_mark, landing, Landing, Zone};
use crate::ffi::{JasBytes, JasEngine};

const LAYERS: &str = "layers_panel_content";
/// How long the middle of a closed container is hovered before it opens (layers.yaml).
const OPENS_AFTER_MS: u64 = 500;

type Path = Vec<usize>;

fn as_path(v: &Value) -> Option<Path> {
    v.get("__path__").unwrap_or(v).as_array()?.iter().map(|i| i.as_u64().map(|n| n as usize)).collect()
}
fn told(p: &[usize]) -> Value { json!({"__path__": p}) }

/// What the Layers panel remembers by path. Its behaviors write it in the
/// store; the model carries it through every edit, undo and redo, as it does for
/// the web ([`crate::document::model::Model::layers_collapsed`] and its neighbours).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Remembered { selected: Vec<Path>, collapsed: HashSet<Path>, renaming: Option<Path> }

impl JasEngine {
    /// Make the store and the model remember the same rows: what a behavior has
    /// written since the last time goes to the model, and what an edit has moved
    /// comes back to the store.
    pub(crate) fn follow_layers_rows(&self) {
        // Whoever holds them already made the two agree.
        if self.store.try_borrow_mut().is_err() || self.model.try_borrow_mut().is_err() { return; }
        let stored = self.with_store_mut(|store| {
            let paths = |key: &str| store.get_panel(LAYERS, key).as_array()
                .map(|a| a.iter().filter_map(as_path).collect::<Vec<_>>()).unwrap_or_default();
            Remembered {
                selected: paths("layers_panel_selection"),
                collapsed: paths("collapsed_paths").into_iter().collect(),
                renaming: as_path(store.get_panel(LAYERS, "renaming_element")),
            }
        });
        let carried = self.with_model(|m| Remembered {
            selected: m.layers_panel_selection.clone(), collapsed: m.layers_collapsed.clone(), renaming: m.layers_renaming.clone(),
        });
        if stored == carried {
            *self.rows_remembered.borrow_mut() = Some(stored);
            return;
        }
        // A document that has just come to the front brings its rows in the store.
        let last = self.rows_remembered.borrow().clone().unwrap_or_else(|| carried.clone());
        fn newer<T: PartialEq>(stored: T, carried: T, last: T) -> T { if stored != last { stored } else { carried } }
        let now = Remembered {
            selected: newer(stored.selected.clone(), carried.selected, last.selected),
            collapsed: newer(stored.collapsed.clone(), carried.collapsed, last.collapsed),
            renaming: newer(stored.renaming.clone(), carried.renaming, last.renaming),
        };
        self.with_store_mut(|store| {
            if now.selected != stored.selected {
                store.set_panel(LAYERS, "layers_panel_selection", now.selected.iter().map(|p| told(p)).collect());
            }
            if now.collapsed != stored.collapsed {
                let mut all: Vec<&Path> = now.collapsed.iter().collect();
                all.sort();
                store.set_panel(LAYERS, "collapsed_paths", all.into_iter().map(|p| told(p)).collect());
            }
            if now.renaming != stored.renaming {
                store.set_panel(LAYERS, "renaming_element", now.renaming.as_ref().map_or(Value::Null, |p| told(p)));
            }
        });
        self.with_model_mut(|m| {
            m.layers_panel_selection = now.selected.clone();
            m.layers_collapsed = now.collapsed.clone();
            m.layers_renaming = now.renaming.clone();
        });
        *self.rows_remembered.borrow_mut() = Some(now);
    }
}

/// A drag of rows, from the moment the pointer has left the pressed one until
/// the button is let go: where they would land now.
pub(crate) enum Held {
    /// Rows of the Layers panel: over this row, and there.
    Layers { to: Option<(Path, Landing)> },
    /// Rows of a plain list, whose own `drag_end` moves them (artboards.yaml):
    /// the panel, the plan path of the pressed row, and how many rows stand
    /// above the place. Twin of the web's `interpreter::row_drag`.
    List { panel: String, pressed: Path, place: Option<usize> },
}

/// The rows of the plain list in `panel` that the row at `at` stands in: how
/// many there are, when the hand may move them. None for a panel whose rows do
/// not say what the end of a drag does, and while a name is being edited.
fn list_rows(engine: &JasEngine, panel: &str, at: &[usize]) -> Option<usize> {
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let scope = crate::ffi::panel_ctx(engine, &ws, panel);
    let spec = crate::panel_plan::canonical_tabs(ws.panel(panel)?, &scope);
    let (node, scope) = crate::panel_behavior::resolve_path(spec.get("content")?, at.split_last()?.1, &scope).ok()?;
    let moves = node["do"]["behavior"].as_array()?.iter().any(|b| b["event"] == "drag_end" && b["action"].is_string());
    (moves && scope["panel"]["renaming_artboard"].is_null())
        .then(|| crate::interpreter::foreach::row_scopes(&node, &crate::interpreter::foreach::for_a_plan(&scope)).map(|r| r.len()))?
        .filter(|n| at.last().is_some_and(|i| i < n))
}

/// Run what the row at the plan path `at` says of `event`. True when the drawing changed.
fn run(engine: *mut JasEngine, panel: &str, at: &[usize], event: &str, value: Option<usize>) -> bool {
    let mut act = json!({"widget": "", "event": event, "path": at});
    if let Some(v) = value { act["value"] = v.into(); }
    let act = act.to_string();
    unsafe {
        let reply = crate::ffi::jas_panel_behavior(engine, panel.as_ptr(), panel.len(), act.as_ptr(), act.len());
        let changed = !reply.ptr.is_null()
            && serde_json::from_slice::<Value>(std::slice::from_raw_parts(reply.ptr, reply.len)).is_ok_and(|r| r["doc_changed"] == true);
        crate::ffi::jas_free(reply);
        changed
    }
}

/// The rows that the panel draws now: each one's path in the drawing, its depth,
/// and whether it is closed; the plan path of their list; and the place of the
/// row at the plan path `at` among them.
struct Drawn { rows: Vec<(Path, usize, bool)>, list: Path, place: usize }

/// The plan path of the list of rows (`lp_tree`).
fn list_in(node: &Value) -> Option<Path> {
    if node["id"] == "lp_tree" { return Some(vec![]); }
    node["children"].as_array()?.iter().enumerate().find_map(|(i, c)| {
        list_in(c).map(|rest| std::iter::once(i).chain(rest).collect())
    })
}

/// `at` is the plan path of a row, or none for the rows alone.
fn drawn(engine: &JasEngine, at: Option<&[usize]>) -> Option<Drawn> {
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let scope = crate::ffi::panel_ctx(engine, &ws, LAYERS);
    let spec = crate::panel_plan::canonical_tabs(ws.panel(LAYERS)?, &scope);
    let list = list_in(spec.get("content")?)?;
    let place = match at {
        Some(at) => *at.split_last().filter(|(_, l)| **l == list[..])?.0,
        None => 0,
    };
    let list = &list[..];
    let (node, scope) = crate::panel_behavior::resolve_path(spec.get("content")?, list, &scope).ok()?;
    let rows = crate::interpreter::foreach::row_scopes(&node, &crate::interpreter::foreach::for_a_plan(&scope))?;
    // All of them or none: a row left out would give its place to the next one.
    let rows = rows.iter().map(|r| {
        let n = &r["node"];
        Some((as_path(&n["path"])?, n["depth"].as_u64()? as usize, n["collapsed"] == true))
    }).collect::<Option<Vec<_>>>()?;
    (place < rows.len()).then(|| Drawn { rows, list: list.to_vec(), place })
}

impl Held {
    /// The pointer is over the row at the plan path `at`, `height` of the way
    /// down it, or over none, or `below` them all. The answer is the mark that
    /// shows the landing.
    fn over(&mut self, engine: &JasEngine, at: Option<Path>, height: f64, below: bool) -> Value {
        match self {
            Held::Layers { to } => over_layers(to, engine, at, height),
            Held::List { panel, pressed, place } => {
                let (Some(n), Some((_, list))) = (list_rows(engine, panel, pressed), pressed.split_last()) else { *place = None; return json!({}) };
                *place = match at.as_deref().and_then(<[usize]>::split_last) {
                    Some((&i, of)) if of == list && i < n => Some(i + usize::from(height >= 0.5)),
                    _ => below.then_some(n),
                };
                let Some(p) = *place else { return json!({}) };
                // On the edge between two rows, and inside the list at its end.
                let row: Path = list.iter().copied().chain([p.min(n - 1)]).collect();
                json!({"refused": false, "row": row, "edge": if p < n { "top" } else { "bottom" }, "x": 0})
            }
        }
    }
}

/// [`Held::over`] for the Layers panel.
fn over_layers(to: &mut Option<(Path, Landing)>, engine: &JasEngine, at: Option<Path>, height: f64) -> Value {
    let Some((at, d)) = at.and_then(|at| drawn(engine, Some(&at)).map(|d| (at, d))) else {
        *to = None;
        return json!({});
    };
    let (row, _, closed) = d.rows[d.place].clone();
    let filtering = engine.with_store_mut(|s| {
        s.get_panel(LAYERS, "search_query").as_str().is_some_and(|q| !q.is_empty())
            || s.get_panel(LAYERS, "type_filter").as_array().is_some_and(|f| !f.is_empty())
    });
    *to = engine.with_model(|m| landing(m.document(), &m.layers_panel_selection, &row, height, filtering))
        .map(|l| (row, l));
    let Some(mark) = drop_mark(to, d.rows.iter().map(|(p, depth, _)| (p.as_slice(), *depth))) else { return json!({}) };
    let on = match mark.zone { _ if mark.refused => None, Zone::Into => Some(mark.over), _ => mark.line_at };
    let plan_path = |p: Path| d.rows.iter().position(|r| r.0 == p).map(|i| { let mut at = d.list.clone(); at.push(i); at });
    let mut told = json!({
        "refused": mark.refused,
        "row": on.and_then(plan_path),
        "edge": match mark.zone { Zone::Before => "top", Zone::After => "bottom", Zone::Into => "all" },
        "x": if mark.zone == Zone::Into { 0 } else { crate::document::layers_drop::line_from(mark.depth) },
    });
    if closed && mark.zone == Zone::Into {
        (told["opens"], told["after_ms"]) = (at.into(), OPENS_AFTER_MS.into());
    }
    told
}

/// **A hand that drags rows of the panel `panel`** (layers.yaml,
/// "Drag-and-Drop"): `req` is `{"panel", "hand", "row", "at"}`, where `row` is the
/// plan path of the row under the pointer (absent over none) and `at` the
/// pointer's place in it, 0 at its top and 1 at its bottom; `"below": true`
/// says that it is under all rows of the panel. `hand` is
/// - `start`: the pointer has left the pressed row, which is `row` here. The
///   panel's `drag_start` runs. `{"held": false}` when nothing can be dragged:
///   a panel whose rows stay, or a name being edited;
/// - `over`: the answer is the mark: `row`, the plan path of the row that it is
///   drawn on (null for none), its `edge` (`top` and `bottom` a line, from `x`
///   on; `all` an outline), whether the place is `refused`, and `opens` and
///   `after_ms`, the closed row that opens if the pointer stays in it so long;
/// - `open`: it has stayed: the closed container under the pointer is opened;
/// - `drop`: the rows go where they would land, one undo step;
/// - `cancel`: the drag ends, and nothing has moved.
///
/// `held` says whether a drag is under way after it, `doc_changed` whether the
/// drawing changed. The empty span for a NULL engine and a request without a
/// known `hand`. **BL4**: the span is Rust-owned. Copy it, then release with
/// [`crate::ffi::jas_free`].
///
/// # Safety
/// `e` must be NULL or live; `req` NULL or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_row_drag(e: *mut JasEngine, req: *const u8, len: usize) -> JasBytes {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasBytes::empty() };
    let req: Value = unsafe { crate::ffi::utf8(req, len) }.ok().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Value::Null);
    let (row, height) = (as_path(&req["row"]), req["at"].as_f64().unwrap_or(0.5));
    let below = req["below"] == true;
    let mut changed = false;
    let mut told = json!({});
    let held = engine.row_hand.take();
    let mut next = None;
    match (req["hand"].as_str().unwrap_or(""), held) {
        ("start", _) => {
            engine.follow_layers_rows();
            let editing = engine.with_model(|m| m.layers_renaming.is_some());
            let panel = req["panel"].as_str().unwrap_or("");
            if let Some(row) = row {
                next = if panel == LAYERS {
                    (!editing && drawn(engine, Some(&row)).is_some()).then_some(Held::Layers { to: None })
                } else {
                    list_rows(engine, panel, &row).map(|_| Held::List { panel: panel.to_string(), pressed: row.clone(), place: None })
                };
                if next.is_some() { run(e, panel, &row, "drag_start", None); }
                engine.follow_layers_rows();
            }
        }
        ("over", Some(mut held)) => { told = held.over(engine, row, height, below); next = Some(held); }
        ("open", Some(held)) => {
            if let Held::Layers { to: Some((over, Landing { zone: Zone::Into, .. })) } = &held {
                engine.with_model_mut(|m| m.layers_collapsed.remove(over));
                engine.follow_layers_rows();
            }
            next = Some(held);
        }
        ("drop", Some(mut held)) => {
            held.over(engine, row, height, below);
            if let Held::List { panel, pressed, place: Some(place) } = &held {
                changed = run(e, panel, pressed, "drag_end", Some(*place));
            }
            if let Held::Layers { to: Some((_, to)) } = held && to.refused.is_none() {
                let op = json!({"op": "move_elements", "parent": to.parent, "index": to.index,
                                "paths": engine.with_model(|m| m.layers_panel_selection.clone())});
                changed = engine.with_model_mut(|m| {
                    let was = m.generation();
                    m.with_txn(|m| {
                        m.name_txn("move_elements");
                        let _ = crate::document::op_apply::op_apply(m, &op);
                    });
                    m.generation() != was
                });
                engine.reveal_layers_selection_if_changed();
            }
        }
        ("over" | "open" | "drop" | "cancel", _) => {}
        (_, held) => { *engine.row_hand.borrow_mut() = held; return JasBytes::empty(); }
    }
    told["held"] = next.is_some().into();
    told["doc_changed"] = changed.into();
    *engine.row_hand.borrow_mut() = next;
    JasBytes::from_string(told.to_string())
}

/// **The row to scroll to** (layers.yaml: "When an element is selected on the
/// canvas, the panel auto-scrolls"): `{"panel": <content id>, "row": <plan path>}`
/// once after the canvas selection has changed, for the first selected shape in
/// document order; the empty span when there is nothing new, and when the panel
/// shows no row for it. **BL4**: copy the span, then release with
/// [`crate::ffi::jas_free`].
///
/// # Safety
/// `e` must be NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_row_to_show(e: *mut JasEngine) -> JasBytes {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasBytes::empty() };
    let Some(row) = engine.row_to_show.take() else { return JasBytes::empty() };
    drawn(engine, None).and_then(|d| {
        let i = d.rows.iter().position(|r| r.0 == row)?;
        let at: Path = d.list.iter().copied().chain([i]).collect();
        Some(JasBytes::from_string(json!({"panel": LAYERS, "row": at}).to_string()))
    }).unwrap_or_else(JasBytes::empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;

    const DRAWING: &str = include_str!("../../test_fixtures/svg/layers_drop.svg");

    struct E(*mut JasEngine);
    impl Drop for E { fn drop(&mut self) { unsafe { jas_engine_free(self.0) } } }
    fn take(b: JasBytes) -> String {
        if b.ptr.is_null() { return String::new(); }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        String::from_utf8(s).unwrap()
    }
    impl E {
        /// The drawing open, and the Layers panel on the screen.
        fn new() -> E {
            let e = E(jas_engine_new());
            assert_eq!(unsafe { jas_document_open(e.0, DRAWING.as_ptr(), DRAWING.len(), b"/d/a.svg".as_ptr(), 8) }, 1);
            e.plan();
            e
        }
        fn engine(&self) -> &JasEngine { unsafe { self.0.as_ref() }.unwrap() }
        fn plan(&self) -> Value {
            serde_json::from_str(&take(unsafe { jas_panel_plan(self.0, LAYERS.as_ptr(), LAYERS.len(), 240, 0) })).unwrap()
        }
        /// The plan path and the words of each row, top first.
        fn rows(&self) -> Vec<(Path, String)> {
            let plan = self.plan();
            ["chrome", "containers"].iter().flat_map(|k| plan[*k].as_array().unwrap())
                .filter(|c| c["events"].as_array().is_some_and(|ev| ev.contains(&json!("drag_end"))))
                .map(|c| (as_path(&c["path"]).unwrap(), c["static"]["summary"].as_str()
                    .or(c["display"]["summary"].as_str()).unwrap_or("").to_string()))
                .collect()
        }
        fn hand(&self, req: Value) -> Value {
            let s = req.to_string();
            serde_json::from_str(&take(unsafe { jas_row_drag(self.0, s.as_ptr(), s.len()) })).unwrap_or(Value::Null)
        }
        fn start(&self, row: usize) -> bool { self.hand(json!({"panel": LAYERS, "hand": "start", "row": self.rows()[row].0}))["held"] == true }
        fn at(&self, hand: &str, row: usize, at: f64) -> Value { self.hand(json!({"hand": hand, "row": self.rows()[row].0, "at": at})) }
        fn op(&self, op: Value) {
            let s = op.to_string();
            assert!(matches!(unsafe { jas_dispatch_event(self.0, s.as_ptr(), s.len()) }, JasStatus::Ok), "{op}");
        }
        fn step(&self, op: Value) { self.op(json!({"op": "snapshot"})); self.op(op); }
        fn act(&self, req: Value) { let s = req.to_string(); take(unsafe { jas_dispatch_action(self.0, s.as_ptr(), s.len()) }); }
        fn behave(&self, ev: Value) -> String {
            let s = ev.to_string();
            take(unsafe { jas_panel_behavior(self.0, LAYERS.as_ptr(), LAYERS.len(), s.as_ptr(), s.len()) })
        }
        /// What the panel's own scope says of the rows it remembers.
        fn remembered(&self) -> Value {
            let ws = crate::interpreter::workspace::Workspace::load().unwrap();
            let p = panel_ctx(self.engine(), &ws, LAYERS)["panel"].clone();
            let paths = |k: &str, sort: bool| {
                let mut all: Vec<Path> = p[k].as_array().into_iter().flatten().filter_map(as_path).collect();
                if sort { all.sort(); }
                all
            };
            json!({"collapsed": paths("collapsed_paths", true), "panel_selection": paths("layers_panel_selection", false),
                   "isolation_stack": paths("isolation_stack", false), "renaming": as_path(&p["renaming_element"])})
        }
        /// Write them as the panel's behaviors do.
        fn remember(&self, v: &Value) {
            self.engine().with_store_mut(|s| {
                let all = |k: &str| v[k].as_array().unwrap().iter().map(|p| told(&as_path(p).unwrap())).collect::<Value>();
                s.set_panel(LAYERS, "collapsed_paths", all("collapsed"));
                s.set_panel(LAYERS, "layers_panel_selection", all("panel_selection"));
                s.set_panel(LAYERS, "renaming_element", as_path(&v["renaming"]).map_or(Value::Null, |p| told(&p)));
            });
            self.engine().with_model_mut(|m| m.isolation_stack = v["isolation_stack"].as_array().unwrap().iter().filter_map(as_path).collect());
            self.plan();
        }
        fn ids(&self) -> Vec<String> {
            self.engine().with_model(|m| m.document().layers.iter().map(|l| l.children().into_iter().flatten()
                .map(|c| c.common().id.clone().unwrap_or_default()).collect::<Vec<_>>().join(" ")).collect())
        }
    }

    /// Row 891's corpus, through the doors a native shell has.
    #[test]
    fn the_panel_remembers_its_rows_through_every_edit() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let corpus: Value = serde_json::from_str(include_str!("../../test_fixtures/algorithms/layers_drop_panel_state.json")).unwrap();
        let mut wrong = vec![];
        let (mut n, all) = (0, |k: &str| corpus[k].as_array().unwrap().clone());
        for case in all("cases").into_iter().chain(all("op_cases")) {
            let e = E::new();
            for op in case["setup_ops"].as_array().into_iter().flatten() { e.step(op.clone()); }
            e.remember(&case["before"]);
            if case["op"].is_null() {
                let paths: Vec<Path> = case["dragged"].as_array().unwrap().iter().filter_map(as_path).collect();
                let to = e.engine().with_model(|m| landing(m.document(), &paths, &as_path(&case["row"]).unwrap(),
                                                           case["at"].as_f64().unwrap(), false)).unwrap();
                e.step(json!({"op": "move_elements", "paths": paths, "parent": to.parent, "index": to.index}));
            } else { e.step(case["op"].clone()); }
            let mut ask = |when: &str| if !case[when].is_null() {
                n += 1;
                let got = e.remembered();
                let mut want = case[when].clone();
                if let Some(c) = want["collapsed"].as_array_mut() { c.sort_by_key(as_path); }
                if got != want { wrong.push(format!("{} {when}: {got}, not {want}", case["name"])); }
            };
            ask("after");
            e.act(json!({"action": "undo"}));
            ask("after_undo");
            e.act(json!({"action": "redo"}));
            ask("after_redo");
        }
        assert!(n >= 14, "{n} asked");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Two documents, each with its own rows.
    #[test]
    fn a_tab_keeps_the_rows_of_its_own_document() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let mine = json!({"collapsed": [[0, 1]], "panel_selection": [[0, 0]], "isolation_stack": [], "renaming": null});
        e.remember(&mine);
        assert_eq!(unsafe { jas_document_open(e.0, DRAWING.as_ptr(), DRAWING.len(), b"/d/b.svg".as_ptr(), 8) }, 1);
        assert_eq!(e.remembered(), json!({"collapsed": [], "panel_selection": [], "isolation_stack": [], "renaming": null}));
        e.step(json!({"op": "delete_at", "path": [0, 0]}));
        e.engine().show_tab(e.engine().open_documents().front as usize - 1);
        // Nothing reads the panel between the switch and the edit.
        e.op(json!({"op": "delete_at", "path": [0, 0]}));
        assert_eq!((e.remembered()["collapsed"].clone(), e.remembered()["panel_selection"].clone()), (json!([[0, 0]]), json!([])));
    }

    /// Front, door, Back, Inner, deep, pair, right, left, wall, as drawn.
    #[test]
    fn a_row_is_dragged_to_where_the_line_stands() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let rows = e.rows();
        assert_eq!(rows.len(), 9, "{rows:?}");
        let was = e.ids();
        e.behave(json!({"widget": "", "event": "click", "path": rows[8].0}));
        assert_eq!(e.remembered()["panel_selection"], json!([[0, 0]]));
        assert!(e.start(1));
        assert_eq!(e.remembered()["panel_selection"], json!([[1, 0]]), "the pressed row becomes the selected one");
        let mark = |row: usize, at: f64| {
            let m = e.at("over", row, at);
            assert_eq!(m["held"], true);
            (m["row"].clone(), m["edge"].as_str().unwrap_or("").to_string(), m["x"].clone(), m["refused"].clone())
        };
        assert_eq!(mark(5, 0.1), (json!(rows[5].0), "top".into(), json!(56), json!(false)));
        assert_eq!(mark(5, 0.5), (json!(rows[5].0), "all".into(), json!(0), json!(false)));
        assert_eq!(mark(5, 0.9), (json!(rows[7].0), "bottom".into(), json!(56), json!(false)), "under everything the pair holds");
        assert_eq!(mark(0, 0.1).3, json!(true), "a shape may not stand at the top level");
        assert_eq!(mark(0, 0.1).0, Value::Null);
        assert_eq!(e.hand(json!({"hand": "over"}))["row"], Value::Null, "over no row, no mark");
        assert_eq!(e.ids(), was, "nothing has moved yet");
        let done = e.at("drop", 5, 0.9);
        assert_eq!((done["held"].clone(), done["doc_changed"].clone()), (json!(false), json!(true)));
        assert_eq!(e.ids(), ["wall door pair inner", ""]);
        assert_eq!(e.remembered()["panel_selection"], json!([[0, 1]]));
        e.act(json!({"action": "undo"}));
        assert_eq!(e.ids(), was, "one undo step");
    }

    #[test]
    fn what_is_no_drop_moves_nothing() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let was = e.ids();
        // Nothing held, Escape, let go over no row, and a refused place.
        assert_eq!(e.at("drop", 5, 0.9)["doc_changed"], false);
        assert!(e.start(1));
        e.at("over", 5, 0.9);
        assert_eq!(e.hand(json!({"hand": "cancel"}))["held"], false);
        assert_eq!(e.at("drop", 5, 0.9)["doc_changed"], false);
        assert!(e.start(1));
        e.at("over", 5, 0.9);
        assert_eq!(e.hand(json!({"hand": "drop"}))["doc_changed"], false);
        assert!(e.start(1));
        assert_eq!(e.at("drop", 0, 0.1)["doc_changed"], false);
        // While a search hides rows, and while a name is edited.
        e.engine().with_store_mut(|s| s.set_panel(LAYERS, "search_query", "l".into()));
        assert!(e.start(0));
        assert_eq!(e.at("over", 0, 0.9)["refused"], true);
        e.engine().with_store_mut(|s| s.set_panel(LAYERS, "search_query", "".into()));
        e.engine().with_store_mut(|s| s.set_panel(LAYERS, "renaming_element", told(&[1, 0])));
        assert!(!e.start(1));
        // A panel whose rows stay, and no request at all.
        assert_eq!(e.hand(json!({"panel": "swatches_panel_content", "hand": "start", "row": [0]}))["held"], false);
        assert!(e.hand(json!({"panel": LAYERS, "hand": "start", "row": e.rows()[1].0}))["held"] == false, "a name is being edited");
        e.engine().with_store_mut(|s| s.set_panel(LAYERS, "renaming_element", Value::Null));
        // What cannot be read leaves a drag as it is; another document ends it.
        assert!(e.start(1));
        assert_eq!(e.hand(json!({"hand": "juggle"})), Value::Null);
        assert_eq!(e.at("over", 5, 0.9)["held"], true);
        assert_eq!(unsafe { jas_document_open(e.0, DRAWING.as_ptr(), DRAWING.len(), b"/d/b.svg".as_ptr(), 8) }, 1);
        assert_eq!(e.at("over", 5, 0.9)["held"], false);
        assert_eq!(e.ids(), was);
    }

    #[test]
    fn a_closed_container_opens_under_a_hand_that_waits() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.remember(&json!({"collapsed": [[0, 1], [0, 2]], "panel_selection": [], "isolation_stack": [], "renaming": null}));
        // Front, door, Back, Inner, pair, wall.
        assert_eq!(e.rows().len(), 6);
        assert!(e.start(1));
        assert_eq!(e.at("over", 4, 0.1)["opens"], Value::Null, "only the middle does");
        e.hand(json!({"hand": "open"}));
        assert_eq!(e.rows().len(), 6);
        let m = e.at("over", 4, 0.5);
        assert_eq!((&m["opens"], &m["after_ms"]), (&json!(e.rows()[4].0), &json!(500)));
        assert_eq!(e.hand(json!({"hand": "open"}))["held"], true);
        assert_eq!(e.remembered()["collapsed"], json!([[0, 2]]));
        assert_eq!(e.rows().len(), 8);
        assert_eq!(e.at("over", 4, 0.5)["opens"], Value::Null, "it is open");
    }

    #[test]
    fn a_shape_selected_on_the_canvas_has_its_row_shown_once() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let ask = || take(unsafe { jas_row_to_show(e.0) });
        e.remember(&json!({"collapsed": [[0, 1], [0, 2]], "panel_selection": [], "isolation_stack": [], "renaming": null}));
        ask();
        // `left`, in the closed pair.
        e.step(json!({"op": "select_path", "path": [0, 1, 0]}));
        let told: Value = serde_json::from_str(&ask()).unwrap();
        // Front, door, Back, Inner, pair, right, left, wall: the pair has been opened.
        assert_eq!(told, json!({"panel": LAYERS, "row": e.rows()[6].0}));
        assert_eq!(ask(), "", "once");
        e.op(json!({"op": "delete_at", "path": [0, 0]}));
        assert_eq!(ask(), "", "the same shape at another path");
        assert_eq!(e.remembered()["collapsed"], json!([[0, 1]]), "Inner stays closed, the pair stays open");
        // An edit right after the reveal, with nothing read between: pair and Inner are at [0, 0] and [0, 1].
        e.remember(&json!({"collapsed": [[0, 0], [0, 1]], "panel_selection": [], "isolation_stack": [], "renaming": null}));
        e.op(json!({"op": "select_path", "path": [0, 1, 0]}));
        e.op(json!({"op": "delete_at", "path": [0, 0]}));
        assert_eq!(e.remembered()["collapsed"], json!([]), "Inner was opened, and the pair is gone");
        // Another document comes to the front before the panel has asked.
        assert_eq!(unsafe { jas_document_open(e.0, DRAWING.as_ptr(), DRAWING.len(), b"/d/b.svg".as_ptr(), 8) }, 1);
        ask();
        let front = e.engine().open_documents().front as usize;
        e.engine().show_tab(front - 1);
        ask();
        e.step(json!({"op": "select_path", "path": [1, 0]}));
        e.engine().show_tab(front);
        assert_eq!(ask(), "", "the row is of the document that was");
    }

    /// The Artboards panel's rows, whose own `drag_end` moves them. The same
    /// cases as the web's `row_drag`.
    #[test]
    fn an_artboards_row_is_dragged_to_where_the_line_stands() {
        const PANEL: &str = "artboards_panel_content";
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        for _ in 0..4 { e.act(json!({"action": "new_artboard"})); }
        let plan = || -> Value { serde_json::from_str(&take(unsafe { jas_panel_plan(e.0, PANEL.as_ptr(), PANEL.len(), 228, 0) })).unwrap() };
        let rows: Vec<Value> = plan()["chrome"].as_array().unwrap().iter()
            .filter(|c| c["events"].as_array().unwrap().contains(&json!("drag_end"))).map(|c| c["path"].clone()).collect();
        let ids = || e.engine().with_model(|m| m.document().artboards.iter().map(|a| a.id.clone()).collect::<Vec<_>>());
        let selected = || e.engine().with_store_mut(|s| s.get_panel(PANEL, "artboards_panel_selection").clone());
        let was = ids();
        assert_eq!((was.len(), rows.len()), (5, 5));
        let order = |o: [usize; 5]| o.map(|i| was[i].clone()).to_vec();
        let start = |row: usize| e.hand(json!({"panel": PANEL, "hand": "start", "row": rows[row]}))["held"] == true;
        let at = |hand: &str, row: usize, at: f64| e.hand(json!({"hand": hand, "row": rows[row], "at": at}));
        assert!(start(4));
        assert_eq!(selected(), json!([was[4]]), "it becomes the selected one");
        let mark = |m: Value| (m["row"].clone(), m["edge"].clone(), m["refused"].clone());
        assert_eq!(mark(at("over", 1, 0.25)), (rows[1].clone(), json!("top"), json!(false)));
        assert_eq!(mark(at("over", 1, 0.75)), (rows[2].clone(), json!("top"), json!(false)));
        assert_eq!(mark(e.hand(json!({"hand": "over", "below": true}))), (rows[4].clone(), json!("bottom"), json!(false)));
        assert_eq!(mark(e.hand(json!({"hand": "over"}))).0, Value::Null);
        assert_eq!(at("drop", 1, 0.25)["doc_changed"], true);
        assert_eq!(ids(), order([0, 4, 1, 2, 3]));
        assert!(start(1));
        e.hand(json!({"hand": "drop", "below": true}));
        assert_eq!(ids(), was);
        e.act(json!({"action": "undo"}));
        assert_eq!(ids(), order([0, 4, 1, 2, 3]), "one undo step each");
        e.act(json!({"action": "undo"}));
        // Its own place, over no row, and Escape move nothing.
        for (row, to) in [(2, Some((2, 0.9))), (2, None)] {
            assert!(start(row));
            at("over", 0, 0.1);
            let done = match to { Some((r, h)) => at("drop", r, h), None => e.hand(json!({"hand": "drop"})) };
            assert_eq!((done["doc_changed"].clone(), ids()), (json!(false), was.clone()));
        }
        assert!(start(0));
        e.hand(json!({"hand": "cancel"}));
        assert_eq!(at("drop", 3, 0.5)["doc_changed"], false);
        assert!(start(0));
        at("over", 2, 0.9);
        e.act(json!({"action": "rename_artboard", "params": {"artboard_id": was[1]}}));
        assert_eq!(e.hand(json!({"hand": "drop"}))["doc_changed"], false, "a name is edited since");
        assert!(!start(0), "while a name is edited");
        assert_eq!(ids(), was);
    }
}
