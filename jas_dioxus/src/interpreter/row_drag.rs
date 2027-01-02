//! Rows of a panel's list that are dragged to another place in it
//! (artboards.yaml's rows; ARTBOARDS.md, Reordering). The YAML's `drag_start`
//! and `drag_end` select and move; here is where the pointer is and where the
//! line stands. Twin of Swift's `RowDrag`.

use crate::interpreter::panel_layout::RenderLeaf;
use crate::interpreter::shared_scope::Scope;
use crate::workspace::app_state::AppState;
use serde_json::{json, Value};

/// A drag under way: from the press on a row until the button is let go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowDrag {
    /// The panel the press was in, by its content id.
    pub panel: String,
    /// The pressed row, counted from the top.
    pub from: usize,
    /// Whether the pointer has left the pressed row: before, it is no drag.
    pub moving: bool,
    /// How many rows stand above the place where a drop would land. None before
    /// the drag begins, and while the pointer is outside the panel.
    pub place: Option<usize>,
}

/// A row that can be dragged: its box in the panel, its node and its scope.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DragRow {
    pub y: i64,
    pub h: i64,
    node: Value,
    ctx: Scope,
}

/// The rows of a plan that say what the end of a drag does, top first.
pub(crate) fn drag_rows(chrome: &[RenderLeaf]) -> Vec<DragRow> {
    let acts = |b: &Value| b["event"] == "drag_end" && b["action"].is_string();
    chrome.iter()
        .filter(|e| e.node.get("behavior").and_then(Value::as_array).is_some_and(|b| b.iter().any(acts)))
        .map(|e| DragRow { y: e.y, h: e.h, node: e.node.clone(), ctx: e.ctx.clone() })
        .collect()
}

/// The place at the height `y` of the panel: above a row in its upper half,
/// below it in its lower one, and the end below them all.
fn place_at(rows: &[DragRow], y: f64) -> usize {
    rows.iter().filter(|r| y >= r.y as f64 + r.h as f64 / 2.0).count()
}

/// The top of the line, 2 px high, that marks a place: on the edge between two
/// rows, and inside the list at its ends.
pub(crate) fn line_top(rows: &[DragRow], place: usize) -> Option<i64> {
    let end = rows.last().map(|r| r.y + r.h)?;
    Some(match place {
        0 => rows[0].y,
        p => rows.get(p).map_or(end - 2, |r| r.y - 1),
    })
}

/// Run the row's behaviors for `event`; what they want of a dialog comes back.
fn run(row: &DragRow, event: &str, place: usize, st: &mut AppState) -> Vec<Value> {
    use crate::interpreter::renderer::{resolve_click_behaviors, run_click_behaviors};
    let mut ctx: Value = (*row.ctx).clone();
    ctx["event"] = json!({"value": place});
    run_click_behaviors(&resolve_click_behaviors(&row.node, &ctx, event), &ctx, st)
}

/// A press at the height `y`: on a row it is the start of a drag, unless a name
/// is being edited.
pub(crate) fn press(st: &mut AppState, panel: &str, rows: &[DragRow], y: f64) {
    let on = rows.iter().position(|r| y >= r.y as f64 && y < (r.y + r.h) as f64);
    st.row_drag = on.filter(|&i| rows[i].ctx["panel"]["renaming_artboard"].is_null())
        .map(|from| RowDrag { panel: panel.to_string(), from, moving: false, place: None });
}

/// The pointer at the height `y`, None outside the panel. True when the drag's
/// mark changed.
pub(crate) fn over(st: &mut AppState, panel: &str, rows: &[DragRow], y: Option<f64>) -> bool {
    let Some(drag) = st.row_drag.clone().filter(|d| d.panel == panel) else { return false };
    let Some(row) = rows.get(drag.from) else { return cancel(st) };
    if !drag.moving {
        if y.is_none_or(|y| y >= row.y as f64 && y < (row.y + row.h) as f64) { return false; }
        run(row, "drag_start", drag.from, st);
    }
    let place = y.map(|y| place_at(rows, y));
    st.row_drag = Some(RowDrag { moving: true, place, ..drag });
    place != drag.place
}

/// The button is let go: the rows move to the marked place.
pub(crate) fn release(st: &mut AppState, panel: &str, rows: &[DragRow]) -> bool {
    let Some(drag) = st.row_drag.take() else { return false };
    let (Some(place), Some(row)) = (drag.place.filter(|_| drag.panel == panel), rows.get(drag.from)) else { return false };
    run(row, "drag_end", place, st);
    true
}

/// Escape, or the button let go outside. True when there was a drag.
pub(crate) fn cancel(st: &mut AppState) -> bool {
    st.row_drag.take().is_some_and(|d| d.moving)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: &str = "artboards_panel_content";

    /// Five artboards, and the rows as the panel draws them now.
    fn five() -> AppState {
        let mut st = AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        for _ in 0..4 {
            crate::interpreter::renderer::dispatch_action("new_artboard", &Default::default(), &mut st);
        }
        st
    }

    fn rows(st: &AppState) -> Vec<DragRow> {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(st, PANEL).unwrap();
        drag_rows(&crate::interpreter::panel_layout::render_plan(ws.panel(PANEL).unwrap(), 228, 0, &ctx.into()).chrome)
    }

    fn ids(st: &AppState) -> Vec<String> {
        st.tab().unwrap().model.document().artboards.iter().map(|a| a.id.clone()).collect()
    }

    /// Press on row `from`, over `at` (in rows, 2.25 is the upper half of the
    /// third), let go.
    fn drag(st: &mut AppState, from: usize, at: f64) {
        let r = rows(st);
        press(st, PANEL, &r, (from as f64 + 0.5) * 24.0);
        over(st, PANEL, &r, Some(at * 24.0));
        let r = rows(st);
        release(st, PANEL, &r);
    }

    #[test]
    fn a_dragged_row_lands_where_the_line_is() {
        let mut st = five();
        let was = ids(&st);
        drag(&mut st, 4, 1.25);
        assert_eq!(ids(&st), [0, 4, 1, 2, 3].map(|i| was[i].clone()), "the upper half: above the second");
        assert_eq!(st.artboards_panel_selection(), &[was[4].clone()][..], "it has become the selected one");
        drag(&mut st, 1, 4.75);
        assert_eq!(ids(&st), was, "the lower half of the last: the end");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(ids(&st), [0, 4, 1, 2, 3].map(|i| was[i].clone()), "one undo step each");
    }

    #[test]
    fn several_selected_rows_go_together() {
        let mut st = five();
        let was = ids(&st);
        for (id, modifier) in [(&was[4], "none"), (&was[0], "meta")] {
            crate::interpreter::renderer::dispatch_action("artboards_panel_select",
                json!({"artboard_id": id, "modifier": modifier}).as_object().unwrap(), &mut st);
        }
        drag(&mut st, 0, 2.75);
        assert_eq!(ids(&st), [1, 2, 0, 4, 3].map(|i| was[i].clone()));
        assert_eq!(st.artboards_panel_selection().len(), 2, "both stay selected");
    }

    /// The dock draws a panel again when its context has changed, and only then.
    #[test]
    fn the_panel_is_drawn_again_when_the_place_changes() {
        let mut st = five();
        let ctx = |st: &AppState| crate::workspace::dock_panel::panel_body_eval_ctx_for(st, PANEL).unwrap();
        let r = rows(&st);
        press(&mut st, PANEL, &r, 12.0);
        let mut seen = vec![ctx(&st)];
        for y in [30.0, 60.0] {
            over(&mut st, PANEL, &r, Some(y));
            seen.push(ctx(&st));
        }
        cancel(&mut st);
        seen.push(ctx(&st));
        for pair in seen.windows(2) { assert_ne!(pair[0], pair[1]); }
    }

    #[test]
    fn what_is_no_drag_moves_nothing() {
        let mut st = five();
        let was = ids(&st);
        let can_undo = |st: &AppState| st.tab().unwrap().model.journal().len();
        let steps = can_undo(&st);
        drag(&mut st, 2, 2.9);
        assert!(st.artboards_panel_selection().is_empty(), "the pointer never left the row");
        drag(&mut st, 2, 3.25);
        drag(&mut st, 2, 1.75);
        assert_eq!((ids(&st), can_undo(&st)), (was.clone(), steps), "its own place, from both sides");
        let r = rows(&st);
        // Escape.
        press(&mut st, PANEL, &r, 12.0);
        over(&mut st, PANEL, &r, Some(100.0));
        assert!(st.row_drag.as_ref().unwrap().place.is_some(), "positive control: a drag is under way");
        assert!(cancel(&mut st));
        assert!(!release(&mut st, PANEL, &r));
        // Let go outside the panel, where no mark is.
        press(&mut st, PANEL, &r, 12.0);
        over(&mut st, PANEL, &r, Some(100.0));
        assert!(over(&mut st, PANEL, &r, None));
        assert!(!release(&mut st, PANEL, &r));
        // Out and back to the pressed row: the drag goes on, over its own place.
        press(&mut st, PANEL, &r, 36.0);
        for y in [Some(100.0), None, Some(30.0)] { over(&mut st, PANEL, &r, y); }
        assert_eq!(st.row_drag.as_ref().unwrap().place, Some(1));
        over(&mut st, PANEL, &r, None);
        assert!(cancel(&mut st), "Escape ends it out there too");
        // While a name is being edited.
        crate::interpreter::renderer::dispatch_action("rename_artboard",
            json!({"artboard_id": was[1]}).as_object().unwrap(), &mut st);
        let r = rows(&st);
        press(&mut st, PANEL, &r, 12.0);
        assert!(st.row_drag.is_none());
        assert_eq!((ids(&st), can_undo(&st)), (was, steps));
    }

    #[test]
    fn the_line_stands_between_the_rows_and_inside_the_list_at_its_ends() {
        let r = rows(&five());
        assert_eq!(r.len(), 5);
        assert_eq!([0, 1, 4, 5].map(|p| line_top(&r, p).unwrap()), [0, 23, 95, 118]);
        assert_eq!(line_top(&[], 0), None);
    }
}
