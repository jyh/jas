//! The panes as a native shell draws them (WORKSPACE.md, "The window on the
//! screen" and "Dragging"): the shell says how large the room under its menu bar
//! is and what the hand does there, and draws the rectangles that it is answered.
//! The rules are `workspace::pane`'s, which the web uses too.

use serde_json::{json, Value};

use crate::ffi::{JasBytes, JasEngine};
use crate::workspace::pane::{EdgeSide, Pane, PaneId, PaneKind, PaneLayout, SnapConstraint};
use crate::workspace::workspace::{DockEdge, WorkspaceLayout};

/// A collapsed dock pane is drawn this wide, at the right side of its pane.
const COLLAPSED: f64 = 36.0;

/// The room that the panes were last laid out in, and what a hand holds there.
#[derive(Default)]
pub(crate) struct Hand { room: Option<(f64, f64)>, held: Option<Held> }

/// What a hand holds, from its press to its release.
enum Held {
    /// A title bar, taken this far from the pane's corner, and the edges found.
    Title { pane: PaneId, dx: f64, dy: f64, found: Vec<SnapConstraint> },
    /// The handle of a snap, last at this place.
    Divider { snap: usize, x: f64, y: f64 },
    /// An edge of a pane that was so, taken here.
    Edge { was: Pane, edge: EdgeSide, x: f64, y: f64 },
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Value { json!({"x": x, "y": y, "w": w, "h": h}) }

/// Where each pane is drawn, hindmost first in `z`, with the handles between them.
fn drawn(layout: &WorkspaceLayout, found: &[SnapConstraint]) -> Option<Value> {
    let panes = layout.pane_layout.as_ref()?;
    let edges = layout.edge_dock_rects()?;
    let collapsed = layout.anchored_dock(DockEdge::Right).is_none_or(|d| d.collapsed);
    let whole = panes.canvas_maximized;
    let list: Vec<Value> = panes.panes.iter().map(|p| {
        let (x, w) = if p.kind == PaneKind::Dock && collapsed { (p.x + p.width - COLLAPSED, COLLAPSED) } else { (p.x, p.width) };
        // What the docks at the left and the bottom leave of the canvas; a maximised one is the hindmost.
        let (r, z) = if p.kind == PaneKind::Canvas {
            (rect(edges.canvas.x, edges.canvas.y, edges.canvas.w, edges.canvas.h), if whole { 0 } else { panes.pane_z_index(p.id) + 1 })
        } else {
            (rect(x, p.y, w, p.height), panes.pane_z_index(p.id) + 1)
        };
        let mut v = r;
        v["pane"] = json!(crate::workspace::layout_apply::pane_kind_str(p.kind));
        v["z"] = json!(z);
        v["shown"] = json!(p.kind == PaneKind::Canvas || panes.is_pane_visible(p.kind));
        v["collapsed"] = json!(p.kind == PaneKind::Dock && collapsed);
        v
    }).collect();
    let side = |r: Option<crate::workspace::edge_dock::EdgeRect>| r.map(|r| rect(r.x, r.y, r.w, r.h));
    Some(json!({
        "panes": list,
        "maximized": whole,
        "edge_rects": {"left": side(edges.left), "bottom": side(edges.bottom), "canvas": side(Some(edges.canvas))},
        "dividers": if whole { vec![] } else { panes.dividers().iter().map(|d| {
            let mut v = rect(d.x, d.y, d.width, d.height);
            v["at"] = json!(d.snap);
            v["across"] = json!(d.across);
            v
        }).collect::<Vec<_>>() },
        "marks": found.iter().filter_map(|s| panes.snap_line(s)).map(|(x, y, w, h)| rect(x, y, w, h)).collect::<Vec<_>>(),
    }))
}

impl Hand {
    /// Lay the panes out in `room`. True when that changed them.
    fn fit(&mut self, layout: &mut WorkspaceLayout, room: (f64, f64)) -> bool {
        let another = self.room.replace(room) != Some(room);
        // Panes made before anybody knew the room are made now.
        let nominal = crate::ffi::ENGINE_PANE_VIEWPORT;
        if layout.pane_layout.as_ref().is_none_or(|p| (p.viewport_width, p.viewport_height) == nominal) {
            let was = layout.pane_layout.replace(PaneLayout::default_three_pane(room.0, room.1));
            if let (Some(was), Some(panes)) = (was, layout.pane_layout.as_mut()) {
                (panes.hidden_panes, panes.canvas_maximized) = (was.hidden_panes, was.canvas_maximized);
            }
            layout.bump();
            return true;
        }
        // Those of a saved workspace come with their own size, until the window changes its own.
        another && layout.refit_pane_layout(room.0, room.1)
    }
}

/// One thing that a hand does, at (`x`, `y`) in the room of the panes.
fn hand(panes: &mut PaneLayout, held: &mut Option<Held>, req: &Value) {
    let (x, y) = (req["x"].as_f64().unwrap_or(0.0), req["y"].as_f64().unwrap_or(0.0));
    let kind = req["pane"].as_str().map(crate::workspace::layout_apply::parse_pane_kind);
    let pane = kind.and_then(|k| panes.pane_by_kind(k)).cloned();
    match (req["hand"].as_str().unwrap_or(""), pane) {
        // A press in a pane brings it to the front, except one on its title bar.
        ("pane", Some(p)) => panes.bring_pane_to_front(p.id),
        ("title", Some(p)) => *held = Some(Held::Title { pane: p.id, dx: x - p.x, dy: y - p.y, found: vec![] }),
        ("left", Some(was)) => *held = Some(Held::Edge { was, edge: EdgeSide::Left, x, y }),
        ("right", Some(was)) => *held = Some(Held::Edge { was, edge: EdgeSide::Right, x, y }),
        ("divider", _) => *held = req["at"].as_u64().map(|snap| Held::Divider { snap: snap as usize, x, y }),
        ("move", _) => match held {
            Some(Held::Title { pane, dx, dy, found }) => *found = panes.drag_pane(*pane, x - *dx, y - *dy),
            Some(Held::Divider { snap, x: was_x, y: was_y }) => {
                let across = panes.snaps.get(*snap).is_some_and(|s| s.edge == EdgeSide::Right);
                panes.drag_shared_border(*snap, if across { x - *was_x } else { y - *was_y });
                (*was_x, *was_y) = (x, y);
            }
            Some(Held::Edge { was, edge, x: from_x, y: from_y }) => panes.drag_pane_edge(was, *edge, x - *from_x, y - *from_y),
            None => {}
        },
        ("release", _) => {
            if let Some(Held::Title { pane, found, .. }) = held.take()
                && !found.is_empty() {
                let (w, h) = (panes.viewport_width, panes.viewport_height);
                panes.apply_snaps(pane, found, w, h);
            }
        }
        _ => {}
    }
}

/// **The panes**, for a shell that draws them: `req` is `{"w", "h"}`, the room
/// under the menu bar in DIPs (another than before, and the panes are fitted to
/// it), and what a hand does there, if anything, at `x`, `y`: `hand` is `pane`
/// (a press inside the `pane` `toolbar`, `canvas` or `dock`), `title`, `left` or
/// `right` (a press on its title bar or on that edge), `divider` (a press on the
/// handle numbered `at`), `move` or `release`. The answer: `panes`, each with its
/// place (`x`, `y`, `w`, `h`), its `z` from the hindmost up, whether it is `shown`
/// and `collapsed`; `maximized`; `edge_rects` as [`crate::ffi::jas_layout_edge_rects`]
/// gives them, in the same room; `dividers`, the handles between joined panes,
/// each with its number `at` and whether it goes `across`; `marks`, the lines at
/// the edges that a dragged pane has found. The empty span for a NULL engine, for
/// no arrangement, and for a room that is not above 0.
/// **BL4**: the span is Rust-owned. Copy it, then release with [`crate::ffi::jas_free`].
///
/// # Safety
/// `e` must be NULL or live; `req` NULL or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_panes(e: *mut JasEngine, req: *const u8, len: usize) -> JasBytes {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasBytes::empty() };
    let req: Value = unsafe { crate::ffi::utf8(req, len) }.ok().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Value::Null);
    let size = |k: &str| req[k].as_f64().filter(|v| *v > 0.0);
    let (Some(w), Some(h)) = (size("w"), size("h")) else { return JasBytes::empty() };
    let mut held = engine.pane_hand.borrow_mut();
    let (answer, refitted) = {
        let mut layout = engine.layout.borrow_mut();
        let Some(layout) = layout.as_mut() else { return JasBytes::empty() };
        let refitted = held.fit(layout, (w, h));
        if let Some(panes) = layout.pane_layout.as_mut() { hand(panes, &mut held.held, &req); }
        let found = match &held.held { Some(Held::Title { found, .. }) => found.as_slice(), _ => &[] };
        (drawn(layout, found), refitted)
    };
    // Stored at every change of the window's size; a change of the panes alone with the next act.
    if refitted { engine.keep_arrangement(); }
    answer.map_or_else(JasBytes::empty, |v| JasBytes::from_string(v.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;

    struct E(*mut JasEngine);
    impl Drop for E { fn drop(&mut self) { unsafe { jas_engine_free(self.0) } } }
    fn take(b: JasBytes) -> Value {
        if b.ptr.is_null() { return Value::Null; }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        serde_json::from_slice(&s).unwrap()
    }
    impl E {
        fn new() -> E {
            let e = E(jas_engine_new());
            take(unsafe { jas_layout_load(e.0, "Default".as_ptr(), 7) });
            e
        }
        fn ask(&self, mut req: Value) -> Value {
            for (k, v) in [("w", 1400.0), ("h", 874.0)] { if req[k].is_null() { req[k] = json!(v); } }
            let s = req.to_string();
            take(unsafe { jas_panes(self.0, s.as_ptr(), s.len()) })
        }
        fn op(&self, op: Value) { let s = op.to_string(); take(unsafe { jas_layout_apply(self.0, s.as_ptr(), s.len()) }); }
        /// Press, move, let go; the answers of the move and of the release.
        fn drag(&self, mut press: Value, from: (f64, f64), to: (f64, f64)) -> (Value, Value) {
            (press["x"], press["y"]) = (json!(from.0), json!(from.1));
            self.ask(press);
            let moved = self.ask(json!({"hand": "move", "x": to.0, "y": to.1}));
            (moved, self.ask(json!({"hand": "release", "x": to.0, "y": to.1})))
        }
    }
    fn at(v: &Value, pane: &str) -> (f64, f64, f64, f64) {
        let p = v["panes"].as_array().unwrap().iter().find(|p| p["pane"] == pane).unwrap();
        let n = |k: &str| p[k].as_f64().unwrap();
        (n("x"), n("y"), n("w"), n("h"))
    }
    fn z(v: &Value, pane: &str) -> u64 { v["panes"].as_array().unwrap().iter().find(|p| p["pane"] == pane).unwrap()["z"].as_u64().unwrap() }

    /// The start, and the page's own example of a window that grows.
    #[test]
    fn the_panes_fill_the_room_and_go_with_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let v = e.ask(json!({}));
        assert_eq!((at(&v, "toolbar"), at(&v, "canvas"), at(&v, "dock")),
            ((0.0, 0.0, 72.0, 874.0), (72.0, 0.0, 1088.0, 874.0), (1160.0, 0.0, 240.0, 874.0)));
        assert_eq!(v["dividers"].as_array().unwrap().len(), 2);
        let wide = e.ask(json!({"w": 1600.0}));
        let (x, _, w, _) = at(&wide, "canvas");
        assert!((x - 82.285714).abs() < 1e-5 && (w - 1243.428571).abs() < 1e-5, "{x} {w}");
        assert_eq!(e.ask(json!({"w": 0.0})), Value::Null);
        // New ones are made for the window as it is.
        take(unsafe { jas_dispatch_action(e.0, r#"{"menu_item":"menu_ws_reset"}"#.as_ptr(), 29) });
        assert_eq!(at(&e.ask(json!({"w": 1600.0})), "canvas"), (72.0, 0.0, 1288.0, 874.0));
    }

    #[test]
    fn a_pane_is_dragged_by_its_title_and_finds_the_edges() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        // Away from everything: it lies where it was let go, and is joined to nothing.
        let (moved, v) = e.drag(json!({"hand": "title", "pane": "toolbar"}), (30.0, 10.0), (330.0, 110.0));
        assert_eq!((at(&v, "toolbar"), moved["marks"].as_array().unwrap().len()), ((300.0, 100.0, 72.0, 874.0), 0));
        assert_eq!(v["dividers"].as_array().unwrap().len(), 1);
        // Within 20 px of the corner it goes there, a line at each edge while it is held.
        let (moved, v) = e.drag(json!({"hand": "title", "pane": "toolbar"}), (330.0, 110.0), (45.0, 22.0));
        assert_eq!(at(&v, "toolbar"), (0.0, 0.0, 72.0, 874.0));
        assert!(moved["marks"].as_array().unwrap().contains(&rect(-2.0, 0.0, 4.0, 874.0)), "{moved}");
        assert_eq!(v["marks"], json!([]));
        assert_eq!(v["dividers"].as_array().unwrap().len(), 2, "joined to the canvas again");
        // Nothing held: a move moves nothing.
        assert_eq!(e.ask(json!({"hand": "move", "x": 500.0, "y": 500.0})), v);
    }

    /// The page's example: −50 at the divider between canvas and dock.
    #[test]
    fn a_divider_and_an_edge_are_dragged() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let v = e.ask(json!({}));
        let handle = v["dividers"].as_array().unwrap().iter().find(|d| d["x"] == 1157.0).unwrap();
        assert_eq!((handle["across"].as_bool(), handle["w"].as_f64()), (Some(true), Some(6.0)));
        let (_, v) = e.drag(json!({"hand": "divider", "at": handle["at"]}), (1160.0, 400.0), (1110.0, 430.0));
        assert_eq!((at(&v, "canvas").2, at(&v, "dock").0, at(&v, "dock").2), (1038.0, 1110.0, 290.0));
        // The dock's own left edge: its right side stays, and the canvas too.
        let (_, v) = e.drag(json!({"hand": "left", "pane": "dock"}), (1111.0, 400.0), (1161.0, 400.0));
        assert_eq!((at(&v, "dock").0, at(&v, "dock").2, at(&v, "canvas").2), (1160.0, 240.0, 1038.0));
        let (_, v) = e.drag(json!({"hand": "right", "pane": "canvas"}), (1109.0, 400.0), (1009.0, 400.0));
        assert_eq!((at(&v, "canvas").0, at(&v, "canvas").2), (72.0, 938.0));
    }

    #[test]
    fn a_press_brings_a_pane_to_the_front_and_the_operations_show() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let v = e.ask(json!({"hand": "pane", "pane": "canvas"}));
        assert!(z(&v, "canvas") > z(&v, "toolbar") && z(&v, "canvas") > z(&v, "dock"));
        e.op(json!({"op": "toggle_dock_collapsed", "edge": "right"}));
        assert_eq!(at(&e.ask(json!({})), "dock"), (1364.0, 0.0, 36.0, 874.0));
        e.op(json!({"op": "toggle_canvas_maximized"}));
        let v = e.ask(json!({}));
        assert_eq!((at(&v, "canvas"), z(&v, "canvas"), v["dividers"].clone()), ((0.0, 0.0, 1400.0, 874.0), 0, json!([])));
        e.op(json!({"op": "hide_pane", "kind": "toolbar"}));
        let v = e.ask(json!({}));
        assert_eq!(v["panes"][0]["shown"], false, "{v}");
    }

    /// A dock at the left is cut from the canvas pane (the page's example).
    #[test]
    fn the_docks_at_the_edges_are_cut_from_the_canvas() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.ask(json!({}));
        e.op(json!({"op": "detach_group", "dock_id": 0, "group_idx": 0, "x": 1.0, "y": 300.0, "viewport_w": 1400.0, "viewport_h": 874.0}));
        let v = e.ask(json!({}));
        assert_eq!(v["edge_rects"]["left"], rect(72.0, 0.0, 220.0, 874.0));
        assert_eq!(at(&v, "canvas"), (292.0, 0.0, 868.0, 874.0));
    }
}
