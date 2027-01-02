//! Type tool with native in-place text editing.
//!
// `select_editing_element` and `selected_text` are exposed for the
// editor shell's selection-aware menus, which aren't wired yet.
#![allow(dead_code)]
//!
//! Click on existing unlocked text to start editing it; click on empty
//! canvas to create a new (initially empty) text element and immediately
//! enter editing mode. Drag to create an area text box.
//!
//! While editing:
//!  - Mouse drag inside the editing element extends the selection.
//!  - Standard text editing keys (arrows, backspace, delete, Home/End,
//!    Cmd+A/C/X/V/Z) are routed to the session via [`on_key_event`].
//!  - The browser mouse cursor is hidden; a vertical text caret is drawn
//!    at the insertion point and flashes at the standard 530 ms cadence.
//!  - All character-level edits go through a per-session undo stack and
//!    only collapse to a *single* document-undo step (a snapshot taken
//!    on first edit).

use crate::interpreter::character_host::{NewTextLook, NEW_TEXT};
use crate::painter::overlay_ctx::OverlayCtx;

use crate::document::controller::Controller;
use crate::document::document::ElementSelection;
use crate::document::evaluated_bounds::accumulated_transform;
use crate::document::model::Model;
use crate::geometry::element::{Color, Element, TextElem};
use crate::algorithms::text_layout::TextLayout;

use super::tool::{CanvasTool, KeyMods, DRAG_THRESHOLD};
use super::text_edit::{
    caret_width, empty_text_elem, point_in_element, to_page, top_element_to_open, EditTarget, SessionSlot, TextEditSession, BLINK_HALF_PERIOD_MS,
};

#[derive(Debug, Clone, Copy)]
enum State {
    Idle,
    Dragging {
        start_x: f64,
        start_y: f64,
        cur_x: f64,
        cur_y: f64,
    },
}

pub struct TypeTool {
    state: State,
    session: SessionSlot,
    /// True iff the last pointer position is over an unlocked Text element.
    /// Drives the I-beam hover cursor when no session is active.
    hover_text: bool,
    /// The press was refused: the active layer takes no new drawing.
    refused: bool,
    /// What a new text is written in, as the app last told it.
    look: std::cell::RefCell<NewTextLook>,
}

impl TypeTool {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            session: SessionSlot::default(),
            hover_text: false,
            refused: false,
            look: Default::default(),
        }
    }

    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle) && self.session.is_none()
    }

    #[cfg(test)]
    pub fn session(&self) -> Option<&TextEditSession> {
        self.session.as_ref()
    }

    /// Build the layout for the currently edited Text element, if any.
    /// The text being typed and where the canvas draws its letters.
    fn build_layout(&self, model: &Model) -> Option<(TextElem, TextLayout)> {
        use crate::algorithms::text_runs::{anchored, layout_as_drawn};
        let session = self.session.as_ref()?;
        if session.target != EditTarget::Text {
            return None;
        }
        let Element::Text(t) = model.document().get_element(&session.current_path())? else { return None };
        let mut t = t.clone();
        // The session's letters, where they are ahead of the document's.
        if t.content() != session.content {
            t.tspans = vec![crate::geometry::tspan::Tspan {
                content: session.content.clone(),
                ..crate::geometry::tspan::Tspan::default_tspan()
            }];
        }
        let layout = anchored(&t, layout_as_drawn(&t, &crate::text_measure::face_measurer));
        Some((t, layout))
    }

    /// The caret's line `(top, bottom)` in the text's own frame
    /// (TYPE_TOOL.md "Where the lines and the caret are").
    pub(crate) fn caret(&self, model: &Model) -> Option<((f64, f64), (f64, f64))> {
        let (t, lay) = self.build_layout(model)?;
        let insertion = self.session.as_ref()?.insertion;
        let drawn_pos = crate::algorithms::text_runs::CaseMap::for_text(&t).to_drawn(insertion);
        if crate::algorithms::text_runs::is_nudged(&t) {
            let ranges = crate::algorithms::text_runs::moved_ranges(&t, &crate::text_measure::face_measurer);
            return Some(crate::algorithms::text_runs::moved_caret(&t, &ranges, drawn_pos));
        }
        let (x, baseline, _) = lay.cursor_xy(drawn_pos);
        let size = t.font_size * crate::algorithms::text_runs::baseline_shift(&t).map_or(1.0, |(s, _)| s);
        let (h, v) = crate::algorithms::text_runs::letter_scale(&t);
        let cx = t.x + x * h;
        Some(((cx, t.y + (baseline - 0.8 * size) * v), (cx, t.y + (baseline + 0.2 * size) * v)))
    }

    /// The Text a press at (x, y) opens ([`top_element_to_open`]), by its draw
    /// bounds.
    fn hit_test_text(model: &Model, x: f64, y: f64) -> Option<(Vec<usize>, TextElem)> {
        top_element_to_open(model.document(), x, y, &|e, _, x, y| {
            let Element::Text(t) = e else { return None };
            let (tx, ty, tw, th) = text_draw_bounds(t);
            (x >= tx && x <= tx + tw && y >= ty && y <= ty + th).then(|| t.clone())
        })
    }

    /// Convert a canvas-space click into a cursor index inside the editing
    /// element's text. Returns 0 if there is no active session.
    fn cursor_at(&self, model: &Model, x: f64, y: f64) -> usize {
        let Some((t, lay)) = self.build_layout(model) else { return 0; };
        let Some((x, y)) = self.session.as_ref().and_then(|s| point_in_element(model.document(), &s.current_path(), x, y)) else { return 0; };
        let cm = crate::algorithms::text_runs::CaseMap::for_text(&t);
        if crate::algorithms::text_runs::is_nudged(&t) {
            let ranges = crate::algorithms::text_runs::moved_ranges(&t, &crate::text_measure::face_measurer);
            return cm.to_source(crate::algorithms::text_runs::moved_hit_test(&t, &ranges, x, y));
        }
        let (h, v) = crate::algorithms::text_runs::letter_scale(&t);
        cm.to_source(lay.hit_test((x - t.x) / h, (y - t.y) / v))
    }

    /// Re-apply the session's content to the model document, as one change of
    /// the text being typed ([`Model::write_typing`]).
    fn sync_to_model(&self, model: &mut Model) {
        let Some(session) = self.session.as_ref() else { return; };
        model.set_session_history(Some(session.history()));
        if let Some(new_doc) = session.apply_to_document(model.document()) {
            model.write_typing(new_doc);
        }
    }

    fn select_editing_element(&self, model: &mut Model) {
        let Some(session) = self.session.as_ref() else { return; };
        Controller::select_element(model, &session.current_path());
    }

    /// Begin a new editing session on the element at `path` (which must be
    /// a Text element) with the insertion point at `cursor`.
    fn begin_session_existing(
        &mut self,
        model: &mut Model,
        path: Vec<usize>,
        elem: &TextElem,
        cursor: usize,
    ) {
        Controller::select_element(model, &path);
        self.open_session(model, path, elem.content(), cursor);
    }

    fn open_session(&mut self, model: &mut Model, path: Vec<usize>, content: String, cursor: usize) {
        let session = TextEditSession::new(path, EditTarget::Text, content, cursor, now_ms());
        model.begin_typing(session.shared_path.clone(), session.open.clone());
        self.session.set(session);
    }

    /// Create a new empty text element and start editing it.
    fn begin_session_new(
        &mut self,
        model: &mut Model,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) {
        let mut elem = empty_text_elem(x, y, width, height);
        let look = self.look.borrow().clone();
        (elem.font_family, elem.font_size) = (look.font_family, look.font_size);
        (elem.font_weight, elem.font_style) = (look.font_weight, look.font_style);
        let mut doc = model.document().clone();
        let layer_idx = doc.selected_layer;
        let elem = doc.drawn_into_layer(Element::Text(elem), layer_idx);
        let path = if let Some(children) = doc.layers[layer_idx].children_mut() {
            let new_idx = children.len();
            children.push(std::rc::Rc::new(elem));
            vec![layer_idx, new_idx]
        } else {
            return;
        };
        doc.selection = vec![ElementSelection::all(path.clone())];
        self.open_session(model, path, String::new(), 0);
        // Inserting the element is the session's first change.
        model.write_typing(doc);
    }

    /// End the current editing session, leaving the element in place: what was
    /// typed is one undo step ([`Model::end_typing`]).
    fn end_session(&mut self, model: &mut Model) {
        model.end_typing();
        self.state = State::Idle;
    }

    /// Insert clipboard text into the active session, if any. Returns true
    /// if handled (to suppress the app's element-paste path).
    ///
    /// Tspan-aware paste: when the session's tspan clipboard matches
    /// the flat text (i.e. the user cut/copied earlier in this
    /// session and the system clipboard hasn't been replaced), the
    /// captured tspan overrides splice back in at the caret rather
    /// than collapsing to a plain insert. Otherwise it falls through
    /// to the flat `insert` path.
    pub fn paste_text(&mut self, model: &mut Model, text: &str) -> bool {
        let Some(path) = self.session.as_ref().map(|s| s.current_path()) else { return false };
        // Nothing to paste is the session's to do nothing with.
        if text.is_empty() { return true; }
        // Rich-paste preference order:
        //   1. Session-scoped tspan clipboard (fastest path, within-
        //      session cut/paste of an unchanged selection).
        //   2. App-global rich clipboard (cross-session, same-app).
        //   3. Flat insert (cross-app or mismatched flat text).
        let elem_has_tspans = |model: &Model| {
            matches!(model.document().get_element(&path), Some(Element::Text(_) | Element::TextPath(_)))
        };
        let rich_payload = if elem_has_tspans(model) {
            self.session.as_ref().unwrap().matching_paste_tspans(text)
                .or_else(|| super::rich_clipboard_read_matching(text))
                .map(crate::geometry::tspan::normalize_tspan_line_breaks)
        } else {
            None
        };
        // A tspan paste replaces the selected letters and is one undo entry of
        // the session, as the flat insert below is: open it, put the element
        // without those letters back in the document, then splice.
        let mut tspan_result = None;
        let mut pasted_chars = 0usize;
        if let Some(payload) = rich_payload {
            pasted_chars = crate::geometry::tspan::concat_content(&payload).chars().count();
            self.session.as_mut().unwrap().open_paste();
            self.sync_to_model(model);
            let insertion = self.session.as_ref().unwrap().insertion;
            let tspans = match model.document().get_element(&path) {
                Some(Element::Text(t)) => Some(&t.tspans),
                Some(Element::TextPath(tp)) => Some(&tp.tspans),
                _ => None,
            };
            if let Some(tspans) = tspans {
                tspan_result = Some(crate::geometry::tspan::insert_tspans_at(tspans, insertion, &payload));
            }
        }
        if let Some(new_tspans) = tspan_result {
            // Tspan-aware paste: update the element directly.
            let mut doc = model.document().clone();
            if let Some(elem) = doc.get_element(&path) {
                let new_elem = match elem {
                    Element::Text(t) => {
                        let mut new_t = t.clone();
                        new_t.tspans = new_tspans.clone();
                        Element::Text(new_t)
                    }
                    Element::TextPath(tp) => {
                        let mut new_tp = tp.clone();
                        new_tp.tspans = new_tspans.clone();
                        Element::TextPath(new_tp)
                    }
                    _ => return false,
                };
                doc = doc.replace_element(&path, new_elem);
                model.write_typing(doc);
            }
            let session = self.session.as_mut().unwrap();
            session.content = crate::geometry::tspan::concat_content(&new_tspans);
            session.insertion = session.insertion + pasted_chars;
            session.anchor = session.insertion;
            session.blink_epoch_ms = now_ms();
            return true;
        }
        // Flat paste fallback.
        // Artwork (a copied shape) is not letters: the paste is the document's.
        if crate::document::op_apply::clipboard_text_is_svg(text) { return false; }
        self.session.as_mut().unwrap().insert(text);
        self.session.as_mut().unwrap().blink_epoch_ms = now_ms();
        self.sync_to_model(model);
        true
    }

    /// Returns the substring currently selected in the editor, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.session.as_ref().and_then(|s| s.copy_selection())
    }
}

/// Bounding box used to hit-test a Text element. Both point text and area
/// text are treated as having `e.y` at their top edge (matching the actual
/// rendering in [`canvas::render`]).
fn text_draw_bounds(t: &TextElem) -> (f64, f64, f64, f64) {
    let (x, y, w, h) = if t.is_area_text() { (t.x, t.y, t.width, t.height) } else { crate::geometry::element::point_text_box(t) };
    let min_w = if t.is_area_text() { 1.0 } else { (t.font_size * 0.55).max(1.0) };
    (x, y, w.max(min_w), h.max(1.0))
}

fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0.0
    }
}

fn cursor_visible(epoch_ms: f64) -> bool {
    let elapsed = (now_ms() - epoch_ms).max(0.0);
    let phase = (elapsed / BLINK_HALF_PERIOD_MS).floor() as i64;
    phase % 2 == 0
}

/// CSS color string for the caret / selection accents derived from the
/// element's fill (falling back to stroke, then black).
fn accent_color_css(t: &TextElem) -> String {
    let c = t
        .fill
        .as_ref()
        .map(|f| f.color)
        .or_else(|| t.stroke.as_ref().map(|s| s.color))
        .unwrap_or(Color::BLACK);
    let (r, g, b, _) = c.to_rgba();
    format!(
        "rgb({},{},{})",
        (r * 255.0) as u8,
        (g * 255.0) as u8,
        (b * 255.0) as u8,
    )
}

/// Pick a selection-highlight color that contrasts with both the fill and
/// the stroke. Defaults to light blue, falls back to a yellow if light blue
/// is too close in luminance to either text color.
fn selection_color_css(t: &TextElem) -> String {
    let mut light_blue_ok = true;
    let candidates = [t.fill.as_ref().map(|f| f.color), t.stroke.as_ref().map(|s| s.color)];
    let blue_lum = relative_luminance(0.529, 0.808, 0.980); // light sky blue
    for c in candidates.into_iter().flatten() {
        let (r, g, b, _) = c.to_rgba();
        let lum = relative_luminance(r, g, b);
        if (lum - blue_lum).abs() < 0.15 {
            light_blue_ok = false;
            break;
        }
    }
    if light_blue_ok {
        "rgba(135,206,250,0.45)".to_string()
    } else {
        "rgba(255,235,80,0.5)".to_string()
    }
}

fn relative_luminance(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

impl CanvasTool for TypeTool {
    fn sync_global_state(&self, state: &serde_json::Map<String, serde_json::Value>) {
        if let Some(fields) = state.get(NEW_TEXT) { *self.look.borrow_mut() = NewTextLook::told(fields); }
    }

    fn take_opened_dialog(&mut self) -> crate::tools::tool::OpenedDialog {
        std::mem::take(&mut self.refused).then(crate::tools::tool::drawing_refused_notice).flatten()
    }

    fn on_press(&mut self, model: &mut Model, x: f64, y: f64, _shift: bool, _alt: bool) {
        let (x, y) = to_page(model, x, y);
        // Already editing? Either move the caret inside the same element
        // or end the session and re-process the click.
        if let Some(session) = self.session.as_ref() {
            // Is the click inside the editing element's draw bounds?
            let same_elem_path = session.current_path();
            let in_elem = if let Some(Element::Text(t)) = model.document().get_element(&same_elem_path)
                && let Some((x, y)) = point_in_element(model.document(), &same_elem_path, x, y) {
                let (tx, ty, tw, th) = text_draw_bounds(t);
                x >= tx && x <= tx + tw && y >= ty && y <= ty + th
            } else {
                false
            };
            if in_elem {
                let cursor = self.cursor_at(model, x, y);
                let s = self.session.as_mut().unwrap();
                s.set_insertion(cursor, false);
                s.drag_active = true;
                s.blink_epoch_ms = now_ms();
                return;
            }
            // Click outside the editing element: end the session and fall
            // through to the normal press handling below.
            self.end_session(model);
        }

        // Not editing. Open the text under the pointer, if it may be.
        if let Some((path, t)) = Self::hit_test_text(model, x, y) {
            self.begin_session_existing(model, path, &t, 0);
            // Reposition caret based on click point.
            let cursor = self.cursor_at(model, x, y);
            let s = self.session.as_mut().unwrap();
            s.set_insertion(cursor, false);
            s.drag_active = true;
            s.blink_epoch_ms = now_ms();
            return;
        }

        // The layer is asked while a mask is edited too: the text goes there.
        if model.document().active_layer_refuses_drawing() {
            self.refused = true;
            return;
        }
        // Empty space: start a press/drag that may create a new text on release.
        self.state = State::Dragging {
            start_x: x,
            start_y: y,
            cur_x: x,
            cur_y: y,
        };
    }

    fn on_move(
        &mut self,
        model: &mut Model,
        x: f64,
        y: f64,
        _shift: bool,
        _alt: bool,
        dragging: bool,
    ) {
        let (x, y) = to_page(model, x, y);
        // While editing and dragging: extend selection.
        if let Some(session) = self.session.as_mut()
            && session.drag_active && dragging {
                let cursor = self.cursor_at(model, x, y);
                let s = self.session.as_mut().unwrap();
                s.set_insertion(cursor, true);
                s.blink_epoch_ms = now_ms();
                return;
            }

        // While dragging on empty canvas: update preview rect.
        if let State::Dragging {
            start_x, start_y, ..
        } = self.state
        {
            self.state = State::Dragging {
                start_x,
                start_y,
                cur_x: x,
                cur_y: y,
            };
        }

        // Update hover state for cursor display.
        if self.session.is_some() {
            self.hover_text = false;
        } else {
            self.hover_text = Self::hit_test_text(model, x, y).is_some();
        }
    }

    fn on_release(&mut self, model: &mut Model, x: f64, y: f64, _shift: bool, _alt: bool) {
        let (x, y) = to_page(model, x, y);
        if let Some(session) = self.session.as_mut() {
            session.drag_active = false;
            session.blink_epoch_ms = now_ms();
            // Don't fall through into the dragging-create branch.
            self.state = State::Idle;
            return;
        }
        if let State::Dragging {
            start_x, start_y, ..
        } = self.state
        {
            let w = (x - start_x).abs();
            let h = (y - start_y).abs();
            if w.max(h) * model.zoom_level > DRAG_THRESHOLD {
                let bx = start_x.min(x);
                let by = start_y.min(y);
                self.begin_session_new(model, bx, by, w, h);
            } else {
                self.begin_session_new(model, start_x, start_y, 0.0, 0.0);
            }
        }
        self.state = State::Idle;
    }

    fn on_double_click(&mut self, _model: &mut Model, _x: f64, _y: f64) {
        if let Some(s) = self.session.as_mut() {
            // Select word at cursor (simple: select the entire content).
            s.select_all();
            s.blink_epoch_ms = now_ms();
        }
    }

    fn on_key(&mut self, model: &mut Model, key: &str) -> bool {
        self.on_key_event(model, key, KeyMods::default())
    }

    fn on_key_event(&mut self, model: &mut Model, key: &str, mods: KeyMods) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };

        // Standard editing shortcuts.
        if mods.cmd() {
            match key {
                "a" | "A" => {
                    session.select_all();
                    session.blink_epoch_ms = now_ms();
                    return true;
                }
                "z" | "Z" => {
                    if mods.shift {
                        session.redo();
                    } else {
                        session.undo();
                    }
                    session.blink_epoch_ms = now_ms();
                    self.sync_to_model(model);
                    return true;
                }
                "c" | "C" => {
                    // Capture the selection's flat text and tspan
                    // overrides in one shot — the tspan payload is
                    // consumed on paste within the same session when
                    // the system-clipboard flat text still matches.
                    let elem_tspans: Vec<crate::geometry::tspan::Tspan> = model
                        .document()
                        .get_element(&session.path)
                        .and_then(|e| match e {
                            Element::Text(t) => Some(t.tspans.clone()),
                            Element::TextPath(tp) => Some(tp.tspans.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    if let Some(text) = self.session.as_mut().unwrap()
                        .copy_selection_with_tspans(&elem_tspans)
                    {
                        if let Some((_, payload)) =
                            self.session.as_ref().unwrap().tspan_clipboard.clone()
                        {
                            super::rich_clipboard_write(text.clone(), payload);
                        }
                        super::clipboard_write(text);
                    }
                    return true;
                }
                "x" | "X" => {
                    let elem_tspans: Vec<crate::geometry::tspan::Tspan> = model
                        .document()
                        .get_element(&session.path)
                        .and_then(|e| match e {
                            Element::Text(t) => Some(t.tspans.clone()),
                            Element::TextPath(tp) => Some(tp.tspans.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    if let Some(text) = self.session.as_mut().unwrap()
                        .copy_selection_with_tspans(&elem_tspans)
                    {
                        if let Some((_, payload)) =
                            self.session.as_ref().unwrap().tspan_clipboard.clone()
                        {
                            super::rich_clipboard_write(text.clone(), payload);
                        }
                        super::clipboard_write(text);
                        self.session.as_mut().unwrap().backspace();
                        self.session.as_mut().unwrap().blink_epoch_ms = now_ms();
                        self.sync_to_model(model);
                    }
                    return true;
                }
                _ => {}
            }
        }

        match key {
            "Escape" => {
                self.end_session(model);
                return true;
            }
            "Enter" => {
                let s = self.session.as_mut().unwrap();
                s.insert("\n");
                s.blink_epoch_ms = now_ms();
                self.sync_to_model(model);
                return true;
            }
            "Backspace" => {
                let s = self.session.as_mut().unwrap();
                s.backspace();
                s.blink_epoch_ms = now_ms();
                self.sync_to_model(model);
                return true;
            }
            "Delete" => {
                let s = self.session.as_mut().unwrap();
                s.delete_forward();
                s.blink_epoch_ms = now_ms();
                self.sync_to_model(model);
                return true;
            }
            "ArrowLeft" => {
                let s = self.session.as_mut().unwrap();
                let new_pos = super::text_edit::prev_grapheme_scalar(&s.content, s.insertion);
                s.set_insertion(new_pos, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "ArrowRight" => {
                let s = self.session.as_mut().unwrap();
                let new_pos = super::text_edit::next_grapheme_scalar(&s.content, s.insertion);
                s.set_insertion(new_pos, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "ArrowUp" | "ArrowDown" => {
                let Some((t, lay)) = self.build_layout(model) else { return true; };
                let cm = crate::algorithms::text_runs::CaseMap::for_text(&t);
                let s = self.session.as_mut().unwrap();
                let drawn = cm.to_drawn(s.insertion);
                let next_drawn = if key == "ArrowUp" {
                    lay.cursor_up(drawn)
                } else {
                    lay.cursor_down(drawn)
                };
                s.set_insertion(cm.to_source(next_drawn), mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "Home" => {
                let Some((t, lay)) = self.build_layout(model) else { return true; };
                let cm = crate::algorithms::text_runs::CaseMap::for_text(&t);
                let s = self.session.as_mut().unwrap();
                let line = lay.line_for_cursor(cm.to_drawn(s.insertion));
                let new_pos = cm.to_source(lay.lines[line].start);
                s.set_insertion(new_pos, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "End" => {
                let Some((t, lay)) = self.build_layout(model) else { return true; };
                let cm = crate::algorithms::text_runs::CaseMap::for_text(&t);
                let s = self.session.as_mut().unwrap();
                let line = lay.line_for_cursor(cm.to_drawn(s.insertion));
                let new_pos = cm.to_source(lay.lines[line].end);
                s.set_insertion(new_pos, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            _ => {}
        }

        // Printable character. Filter out single-key control keys we don't
        // want to insert (anything multi-character that wasn't matched).
        if super::text_edit::is_single_grapheme(key) && !mods.cmd() {
            self.session.as_mut().unwrap().insert(key);
            self.session.as_mut().unwrap().blink_epoch_ms = now_ms();
            self.sync_to_model(model);
            return true;
        }

        false
    }

    fn captures_keyboard(&self) -> bool {
        self.session.is_some()
    }

    fn cursor_css_override(&self) -> Option<String> {
        // While editing, always use the system I-beam ("text" in CSS).
        // Matches the Swift / OCaml / Python ports.
        if self.session.is_some() {
            return Some("text".to_string());
        }
        if self.hover_text {
            return Some(
                "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='24' height='24'%3E%3Cline x1='12' y1='3' x2='12' y2='21' stroke='black' stroke-width='1.5'/%3E%3Cline x1='8' y1='3' x2='16' y2='3' stroke='black' stroke-width='1.5'/%3E%3Cline x1='8' y1='21' x2='16' y2='21' stroke='black' stroke-width='1.5'/%3E%3C/svg%3E\") 12 12, text"
                    .to_string(),
            );
        }
        None
    }

    fn is_editing(&self) -> bool {
        self.session.is_some()
    }

    fn paste_text(&mut self, model: &mut Model, text: &str) -> bool {
        TypeTool::paste_text(self, model, text)
    }

    fn edit_session(&self) -> Option<&TextEditSession> {
        self.session.as_ref()
    }

    fn edit_session_mut(&mut self) -> Option<&mut TextEditSession> {
        self.session.as_mut()
    }

    fn deactivate(&mut self, model: &mut Model) {
        self.end_session(model);
    }

    fn draw_overlay(&self, model: &Model, ctx: &mut OverlayCtx) {
        // Tool state coords (drag rect, caret position, selection
        // highlights) are stored in document space. The canvas ctx
        // arrives here in viewport (post-restore) space, so apply
        // the same view transform `repaint` uses for the document
        // pass. Saved + restored at exit so other overlays nesting
        // on top see the original transform.
        //
        // The save is RAII (canvas::ctx_guard::CtxSaveGuard): this body has
        // TWO early returns between the save and the function-end restore
        // (no edit session; no layout), which is the exact WEDGESTORM shape
        // — one missed restore there leaks a save per repaint and the view
        // transform compounds on it. The guard pops on every path, so the
        // balance is the type system's job, not the reader's. Bound to a
        // NAMED variable: a bare `_` would drop it on the spot.
        // ⭐ ROW DU: the CtxSaveGuard is GONE, not forgotten. It scoped a
        // canvas save/restore to the end of this body; `OverlayCtx::finish()`
        // closes every frame `translate`/`scale` opened at exactly that point,
        // so the balance is still the type system's job -- it just moved into
        // the facade, where every overlay gets it instead of each remembering.
        ctx.translate(model.view_offset_x, model.view_offset_y);
        ctx.scale(model.zoom_level, model.zoom_level);
        // Stroke / line widths are zoom-invariant: divide by the
        // zoom so a 1px screen line stays 1px regardless of
        // zoom_level.
        let inv_zoom = if model.zoom_level == 0.0 { 1.0 } else { 1.0 / model.zoom_level };
        // Drag-create preview rectangle.
        if self.session.is_none()
            && let State::Dragging {
                start_x,
                start_y,
                cur_x,
                cur_y,
            } = self.state
            {
                let rx = start_x.min(cur_x);
                let ry = start_y.min(cur_y);
                let rw = (cur_x - start_x).abs();
                let rh = (cur_y - start_y).abs();
                if rw > 1.0 && rh > 1.0 {
                    ctx.set_stroke_style_str("rgb(100,100,100)");
                    ctx.set_line_width(inv_zoom);
                    let dash = 4.0 * inv_zoom;
                    ctx.set_line_dash(&[dash, dash]);
                    ctx.stroke_rect(rx, ry, rw, rh);
                    ctx.set_line_dash(&[]);
                }
            }

        // Editing overlay: selection highlights and caret.
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Some((t, lay)) = self.build_layout(model) else {
            return;
        };

        // The letters are drawn through every transform above them and their
        // own, so the caret and the highlights are too.
        let frame = accumulated_transform(model.document(), &session.current_path(), true);
        if let Some(m) = &frame { ctx.transform(m); }

        let sel_color = selection_color_css(&t);
        let caret_color = accent_color_css(&t);

        // Selection rectangles.
        if session.has_selection() {
            let cm = crate::algorithms::text_runs::CaseMap::for_text(&t);
            let (src_lo, src_hi) = session.selection_range();
            let (lo, hi) = (cm.to_drawn(src_lo), cm.to_drawn(src_hi));
            ctx.set_fill_style_str(&sel_color);
            if crate::algorithms::text_runs::is_nudged(&t) {
                let ranges = crate::algorithms::text_runs::moved_ranges(&t, &crate::text_measure::face_measurer);
                for r in &ranges {
                    let (r_lo, r_hi) = (r.start.max(lo), r.end.min(hi));
                    if r_lo >= r_hi { continue; }
                    let (x_lo, x_hi) = (r.edges[r_lo - r.start], r.edges[r_hi - r.start]);
                    let (y0, y1) = (-0.8 * r.size, 0.2 * r.size);
                    let at = |lx: f64, ly: f64| {
                        let (px, py) = r.transform.apply_point(lx, ly);
                        (t.x + px, t.y + py)
                    };
                    let p0 = at(x_lo, y0);
                    let p1 = at(x_hi, y0);
                    let p2 = at(x_hi, y1);
                    let p3 = at(x_lo, y1);
                    ctx.begin_path();
                    ctx.move_to(p0.0, p0.1);
                    ctx.line_to(p1.0, p1.1);
                    ctx.line_to(p2.0, p2.1);
                    ctx.line_to(p3.0, p3.1);
                    ctx.close_path();
                    ctx.fill();
                }
            } else {
            let (h, v) = crate::algorithms::text_runs::letter_scale(&t);
            for (line_idx, line) in lay.lines.iter().enumerate() {
                let line_lo = line.start.max(lo);
                let line_hi = line.end.min(hi);
                if line_lo >= line_hi {
                    continue;
                }
                let x_lo = if line_lo == line.start {
                    lay.line_x(line_idx)
                } else {
                    lay.glyphs
                        .iter()
                        .find(|g| g.idx == line_lo && g.line == line_idx)
                        .map(|g| g.x)
                        .unwrap_or(0.0)
                };
                let x_hi = if line_hi == line.end {
                    line.width
                } else {
                    lay.glyphs
                        .iter()
                        .find(|g| g.idx == line_hi && g.line == line_idx)
                        .map(|g| g.x)
                        .unwrap_or(line.width)
                };
                ctx.fill_rect(t.x + x_lo * h, t.y + line.top * v, (x_hi - x_lo) * h, line.height * v);
            }
            }
        }

        // The bounding box around the edited text is not drawn
        // here — the Type tool selects the element when it starts
        // editing, so the selection overlay (see
        // `draw_selection_overlays` in `canvas/render.rs`) is
        // responsible for rendering the box. That keeps the rule
        // "area text shows its bbox iff the element is selected"
        // in a single place.

        // Caret (only if no selection or anchor==insertion, but we always
        // draw it at the insertion edge — even with a selection — so the
        // user can see where new typing will land).
        if cursor_visible(session.blink_epoch_ms) && let Some(((tx, ty), (bx, by))) = self.caret(model) {
            ctx.set_stroke_style_str(&caret_color);
            ctx.set_line_width(caret_width(model, frame.as_ref(), (tx - bx).atan2(by - ty)));
            ctx.begin_path();
            ctx.move_to(tx, ty);
            ctx.line_to(bx, by);
            ctx.stroke();
        }
        // The view transform pops here via `_ctx_guard`'s Drop — the same
        // point the manual restore() stood (end of the function body).
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::model::Model;
    use crate::geometry::element::{Color, CommonProps, Fill, LayerElem, TextElem};
    use std::rc::Rc;

    fn fresh_model() -> Model {
        Model::default()
    }

    fn model_with_text(content: &str, x: f64, y: f64) -> Model {
        let mut model = Model::default();
        let mut doc = model.document().clone();
        let elem = Element::Text(TextElem::from_string(
            x,
            y,
            content,
            "sans-serif",
            16.0,
            "normal",
            "normal",
            "none",
            0.0,
            0.0,
            Some(Fill::new(Color::BLACK)),
            None,
            CommonProps::default(),
        ));
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(elem));
        }
        let _ = LayerElem {
            children: Vec::new(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some(String::new()), ..Default::default() },
            color: None, prints: true,
        };
        model.set_document_for_test(doc);
        model
    }

    #[test]
    fn new_tool_is_idle() {
        let tool = TypeTool::new();
        assert!(tool.is_idle());
    }

    #[test]
    fn click_on_empty_creates_text_and_starts_session() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        assert!(tool.session.is_some());
        let layer = &model.document().layers[0];
        if let Some(children) = layer.children() {
            assert_eq!(children.len(), 1);
            assert!(matches!(&*children[0], Element::Text(_)));
        }
    }

    /// TYPING.md: a new text goes into the layer, also while a mask is edited;
    /// so it is the layer that is asked, and a locked one takes none.
    #[test]
    fn a_new_text_while_a_mask_is_edited_asks_the_layer() {
        use crate::document::model::EditingTarget;
        let texts = |locked: bool| {
            let mut doc = crate::geometry::svg::svg_to_document(include_str!(
                "../../../test_fixtures/svg/a_masked_rect_above_a_locked_layer.svg"));
            let path = doc.layers.iter().enumerate()
                .flat_map(|(l, layer)| (0..layer.children().unwrap().len()).map(move |c| vec![l, c]))
                .find(|p| doc.get_element(p).unwrap().common().mask.is_some()).expect("a masked element");
            let active = doc.selected_layer;
            doc.layers[active].common_mut().locked = locked;
            let before = doc.layers[active].children().unwrap().len();
            let mut model = Model::new(doc, None);
            model.editing_target = EditingTarget::Mask(path);
            let mut tool = TypeTool::new();
            tool.on_press(&mut model, 300.0, 300.0, false, false);
            tool.on_move(&mut model, 380.0, 340.0, false, false, true);
            tool.on_release(&mut model, 380.0, 340.0, false, false);
            model.document().layers[active].children().unwrap().len() - before
        };
        assert_eq!(texts(false), 1, "into the layer");
        assert_eq!(texts(true), 0, "the layer is locked");
    }

    /// TYPING.md: a new text appears where it was drawn, also in a layer that
    /// has a transform; a turned one gives it the transform that undoes it.
    #[test]
    fn a_new_text_lies_under_the_pointer_in_a_layer_with_a_transform() {
        use crate::geometry::element::Transform;
        let drag = |layer: Transform| {
            let mut model = fresh_model();
            let mut doc = model.document().clone();
            doc.layers[0].common_mut().transform = Some(layer);
            model.set_document_for_test(doc);
            let mut tool = TypeTool::new();
            tool.on_press(&mut model, 95.0, 40.0, false, false);
            tool.on_move(&mut model, 135.0, 80.0, false, false, true);
            tool.on_release(&mut model, 135.0, 80.0, false, false);
            match model.document().get_element(&vec![0, 0]) {
                Some(Element::Text(t)) => ((t.x, t.y, t.width, t.height), t.font_size, t.common.transform),
                other => panic!("no text: {other:?}"),
            }
        };
        let moved_and_enlarged = Transform { a: 2.0, d: 2.0, e: 75.0, ..Transform::IDENTITY };
        assert_eq!(drag(moved_and_enlarged), ((10.0, 20.0, 20.0, 20.0), 12.0, None));
        let turned = Transform { a: 0.0, b: 2.0, c: -2.0, d: 0.0, e: 0.0, f: 0.0 };
        let (at, size, back) = drag(turned);
        assert_eq!((at, size), ((47.5, 20.0, 20.0, 20.0), 12.0), "in the layer's scale");
        assert_eq!(turned.multiply(&back.unwrap()).apply_point(47.5, 20.0), (95.0, 40.0), "seen where it was drawn");
    }

    #[test]
    fn click_on_existing_text_starts_session() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        assert!(tool.session.is_some());
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.content, "hello");
    }

    #[test]
    fn typing_inserts_into_session() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        tool.on_key_event(&mut model, "a", KeyMods::default());
        tool.on_key_event(&mut model, "b", KeyMods::default());
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.content, "ab");
        // The model should reflect the new content too.
        let layer = &model.document().layers[0];
        if let Some(children) = layer.children() {
            if let Element::Text(t) = &*children[0] {
                assert_eq!(t.content(), "ab");
            } else {
                panic!("expected text element");
            }
        }
    }

    #[test]
    fn escape_ends_session_keeps_element() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        assert!(tool.session.is_none());
        // The empty element should remain in the document.
        if let Some(children) = model.document().layers[0].children() {
            assert_eq!(children.len(), 1);
        }
    }

    #[test]
    fn one_snapshot_per_session_for_existing_text() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        let initial_undo_depth = if model.can_undo() { 1 } else { 0 };
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        // Click alone should NOT snapshot.
        assert_eq!(model.can_undo(), initial_undo_depth == 1);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert!(model.can_undo());
        // Multiple keystrokes should not stack additional document snapshots.
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        tool.on_key_event(&mut model, "Z", KeyMods::default());
        // Single document undo should restore the pre-edit state.
        model.undo();
        if let Some(children) = model.document().layers[0].children() {
            if let Element::Text(t) = &*children[0] {
                assert_eq!(t.content(), "hello");
            }
        }
    }

    /// Text being typed is unsaved work before the session ends: until
    /// 2026-12-18 the document read unmodified, so closing it lost the text
    /// without asking (row 531). A save in the middle keeps what it wrote.
    #[test]
    fn text_being_typed_is_unsaved() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        let text = |m: &Model| match &*m.document().layers[0].children().unwrap()[0] {
            Element::Text(t) => t.content(),
            _ => panic!("not the text"),
        };
        assert!(tool.is_editing() && !model.is_modified(), "CONTROL: a session, nothing typed");
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert!(model.is_modified());
        model.mark_saved();
        let saved = text(&model);
        assert!(!model.is_modified() && saved.contains('X'));
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        tool.on_key_event(&mut model, "Z", KeyMods::default());
        assert!(model.is_modified() && text(&model).contains("YZ"), "typed after the save");
        tool.deactivate(&mut model);
        assert!(model.is_modified());
        model.undo();
        assert_eq!((text(&model), model.is_modified()), (saved, false), "one Undo for both letters: the saved text");
    }

    // Row 533 (TYPE_TOOL.md, Other commands while typing). The cases both ports
    // read are in `test_fixtures/text_session/other_commands.json`; these are
    // what no action there reaches.

    /// "hello" clicked at its first letter and "X" typed into it.
    fn typing_x_into_hello() -> (TypeTool, Model) {
        let (mut tool, mut model) = (TypeTool::new(), model_with_text("hello", 100.0, 100.0));
        tool.on_press(&mut model, 100.0, 105.0, false, false);
        tool.on_release(&mut model, 100.0, 105.0, false, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert_eq!((letters(&model), tool.is_editing()), ("Xhello".into(), true), "CONTROL");
        (tool, model)
    }

    fn letters(m: &Model) -> String {
        match m.document().get_element(&vec![0, 0]) { Some(Element::Text(t)) => t.content(), _ => panic!("not the text") }
    }

    fn hidden(m: &Model) -> crate::document::document::Document {
        let mut e = m.document().get_element(&vec![0, 0]).unwrap().clone();
        e.common_mut().visibility = crate::geometry::element::Visibility::Invisible;
        m.document().replace_element(&vec![0, 0], e)
    }

    /// A change that changes nothing is no edit: Backspace before the first
    /// letter, and Undo with nothing typed.
    #[test]
    fn a_key_that_changes_nothing_is_no_edit() {
        let (mut tool, mut model) = (TypeTool::new(), model_with_text("hello", 100.0, 100.0));
        tool.on_press(&mut model, 100.0, 105.0, false, false);
        tool.on_release(&mut model, 100.0, 105.0, false, false);
        tool.on_key_event(&mut model, "Backspace", KeyMods::default());
        tool.on_key_event(&mut model, "z", KeyMods { ctrl: true, ..Default::default() });
        assert!(tool.is_editing() && !model.is_modified() && !model.can_undo());
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert!(model.is_modified(), "CONTROL: a letter is one");
    }

    /// What is typed is held between two letters, not left open: the letters are
    /// one step, whatever other gesture ran between them.
    #[test]
    fn a_gesture_between_two_letters_leaves_nothing_open() {
        let (mut tool, mut model) = typing_x_into_hello();
        assert!(!model.in_txn(), "between two letters no transaction is open");
        model.begin_gesture();
        model.end_gesture();
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        tool.on_key_event(&mut model, "Z", KeyMods::default());
        assert!(!model.in_txn() && tool.is_editing());
        let steps = model.journal_head();
        tool.deactivate(&mut model);
        assert_eq!(model.journal_head(), steps + 1, "a step at the end of the session, not at the next command");
        model.undo();
        assert_eq!(letters(&model), "Xhello", "the two letters after it are one step");
    }

    /// A dry run works on a copy of the Model. What it does there is not done to
    /// the text being typed.
    #[test]
    fn what_happens_in_a_copy_does_not_end_typing() {
        let (tool, model) = typing_x_into_hello();
        let mut copy = model.clone();
        copy.edit_document(hidden(&copy));
        assert!(tool.is_editing());
        let mut model = model;
        model.edit_document(hidden(&model));
        assert!(!tool.is_editing(), "CONTROL: the same write to the document itself ends it");
    }

    #[test]
    fn structural_edit_in_a_copy_does_not_shift_live_typing_path() {
        use crate::document::op_apply::op_apply as apply_op;
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><text id="t1" x="10" y="20" font-size="12">same</text><text id="t2" x="10" y="80" font-size="12">same</text><text id="t3" x="10" y="140" font-size="12">same</text></svg>"#;
        let mut model = Model::new(crate::geometry::svg::svg_to_document(svg), None);
        let mut tool = TypeTool::new();
        let (tx, ty) = match model.document().get_element(&vec![0, 2]).unwrap() {
            Element::Text(t) => (t.x + 2.0, t.y + 4.0),
            other => panic!("expected Text, got {other:?}"),
        };
        tool.on_press(&mut model, tx, ty, false, false);
        tool.on_release(&mut model, tx, ty, false, false);
        assert!(tool.is_editing());
        assert_eq!(tool.session.as_ref().unwrap().current_path(), vec![0, 2]);
        // Pre-flight dry run on a clone (as panel_behavior.rs does) must NOT mutate the live session's path.
        let mut dry = model.clone();
        dry.begin_txn();
        apply_op(&mut dry, &serde_json::json!({"op": "delete_at", "path": [0, 0]})).unwrap();
        dry.commit_txn();
        assert_eq!(tool.session.as_ref().unwrap().current_path(), vec![0, 2], "H1: dry-run clone must not shift live typing path");
        // Now run the real delete on model: t3 moves [0, 2] -> [0, 1], not [0, 0].
        model.begin_txn();
        apply_op(&mut model, &serde_json::json!({"op": "delete_at", "path": [0, 0]})).unwrap();
        model.commit_txn();
        assert!(tool.is_editing());
        assert_eq!(tool.session.as_ref().unwrap().current_path(), vec![0, 1]);
        tool.on_key_event(&mut model, "!", KeyMods::default());
        let Element::Text(t2) = model.document().get_element(&vec![0, 0]).unwrap() else { panic!() };
        let Element::Text(t3) = model.document().get_element(&vec![0, 1]).unwrap() else { panic!() };
        assert_eq!(t2.content(), "same", "t2 must remain untouched");
        assert!(t3.content().contains('!'), "keystroke must land in t3, got {:?}", t3.content());
    }

    /// Typing that ended shows everywhere at once: no caret, no session for a
    /// panel to write into, the keyboard and the Edit menu the document's again.
    #[test]
    fn typing_that_ended_reads_as_no_session() {
        let (mut tool, mut model) = typing_x_into_hello();
        model.edit_document(hidden(&model));
        assert!(!tool.is_editing() && !tool.captures_keyboard() && tool.edit_session_mut().is_none() && tool.is_idle());
        assert!(!tool.on_key_event(&mut model, "Y", KeyMods::default()) && !tool.paste_text(&mut model, "Y"));
        assert_eq!(letters(&model), "Xhello");
        assert_eq!(model.edit_history(), (true, false));
        // A press starts anew, and takes nothing of the old one with it.
        tool.on_press(&mut model, 300.0, 300.0, false, false);
        tool.on_release(&mut model, 300.0, 300.0, false, false);
        assert!(tool.is_editing() && tool.session.as_ref().unwrap().content.is_empty());
    }

    /// Another writer changed the letters (an agent, a Revert): the session's
    /// own would overwrite them, so it ends.
    #[test]
    fn letters_changed_by_another_writer_end_typing() {
        let (mut tool, mut model) = typing_x_into_hello();
        let other = model_with_text("other", 100.0, 100.0);
        model.edit_document(model.document().replace_element(&vec![0, 0], other.document().get_element(&vec![0, 0]).unwrap().clone()));
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        assert_eq!((letters(&model), tool.is_editing()), ("other".into(), false));
        model.undo();
        assert_eq!(letters(&model), "Xhello");
    }

    /// The document's own Undo (an agent's) takes the typing back as a step.
    #[test]
    fn the_documents_undo_ends_typing() {
        let (mut tool, mut model) = typing_x_into_hello();
        model.undo();
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        assert_eq!((letters(&model), tool.is_editing()), ("hello".into(), false));
        assert_eq!(model.edit_history(), (false, true));
    }

    /// And its Redo: it can change the letters under a session in which nothing
    /// was typed yet.
    #[test]
    fn the_documents_redo_ends_typing() {
        let (mut tool, mut model) = typing_x_into_hello();
        tool.deactivate(&mut model);
        model.undo();
        tool.on_press(&mut model, 100.0, 105.0, false, false);
        tool.on_release(&mut model, 100.0, 105.0, false, false);
        assert!(tool.is_editing(), "CONTROL");
        model.redo();
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        assert_eq!((letters(&model), tool.is_editing()), ("Xhello".into(), false));
    }

    /// A drag whose release was lost is a step of its own, before the typing.
    #[test]
    fn a_lost_release_does_not_join_the_typing() {
        let (mut tool, mut model) = (TypeTool::new(), model_with_text("hello", 100.0, 100.0));
        model.begin_gesture();
        model.gesture_event(|m| {
            m.snapshot_txn();
            let mut doc = m.document().clone();
            doc.artboards[0].name = "Dragged".into();
            m.edit_document(doc);
        });
        tool.on_press(&mut model, 100.0, 105.0, false, false);
        tool.on_release(&mut model, 100.0, 105.0, false, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        tool.deactivate(&mut model);
        model.undo();
        assert_eq!((letters(&model).as_str(), model.document().artboards[0].name.as_str()), ("hello", "Dragged"));
    }

    /// Text inside a group is selected as its group, and typing in it goes on
    /// through a command that leaves both alone.
    #[test]
    fn typing_inside_a_group_goes_on() {
        let (mut tool, mut model) = (TypeTool::new(), model_with_text("hello", 100.0, 100.0));
        let text = model.document().get_element(&vec![0, 0]).unwrap().clone();
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![Rc::new(text)], common: CommonProps::default(), isolated_blending: false, knockout_group: false });
        model.set_document_for_test(model.document().replace_element(&vec![0, 0], group));
        tool.on_press(&mut model, 100.0, 105.0, false, false);
        tool.on_release(&mut model, 100.0, 105.0, false, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        let mut doc = model.document().clone();
        doc.artboards[0].name = "Renamed".into();
        model.edit_document(doc);
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        let Some(Element::Text(t)) = model.document().get_element(&vec![0, 0, 0]) else { panic!("the text in the group") };
        assert_eq!((t.content().as_str(), tool.is_editing()), ("XYhello", true));
    }

    /// Nothing pasted over selected letters leaves them, with either tool, and
    /// is still the session's paste.
    #[test]
    fn nothing_pasted_over_selected_letters_leaves_them() {
        for mut tool in [Box::new(TypeTool::new()) as Box<dyn CanvasTool>, Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new())] {
            let mut m = Model::default();
            tool.on_press(&mut m, 50.0, 50.0, false, false);
            tool.on_move(&mut m, 250.0, 50.0, false, false, true);
            tool.on_release(&mut m, 250.0, 50.0, false, false);
            for k in ["a", "b", "c"] { tool.on_key_event(&mut m, k, KeyMods::default()); }
            let s = tool.edit_session_mut().expect("CONTROL: a session");
            s.select_all();
            let before = (s.content.clone(), s.history(), s.selection_range());
            assert!(tool.paste_text(&mut m, ""), "the session's paste");
            let s = tool.edit_session_mut().unwrap();
            assert_eq!((s.content.clone(), s.history(), s.selection_range()), before);
        }
    }

    /// A press and a release 4 pixels of the screen apart are a click, more a
    /// drag, at every zoom (TYPE_TOOL.md): 3 points at 400 % are 12 pixels, 12
    /// points at 25 % are 3.
    #[test]
    fn a_drag_is_told_from_a_click_by_pixels() {
        for (zoom, by, is_drag) in [(1.0, 3.0, false), (1.0, 12.0, true), (4.0, 3.0, true), (0.25, 12.0, false)] {
            let at = |x: f64| x * zoom;
            let mut m = Model::default();
            (m.zoom_level, m.view_offset_x, m.view_offset_y) = (zoom, 0.0, 0.0);
            let mut t = TypeTool::new();
            t.on_press(&mut m, at(50.0), at(50.0), false, false);
            t.on_move(&mut m, at(50.0 + by), at(50.0 + by), false, false, true);
            t.on_release(&mut m, at(50.0 + by), at(50.0 + by), false, false);
            t.on_key_event(&mut m, "Z", KeyMods::default());
            let layer = &m.document().layers[0];
            let Some(Element::Text(e)) = layer.children().and_then(|c| c.last()).map(|c| &**c) else { panic!("a text at {zoom}") };
            assert_eq!(e.width > 0.0, is_drag, "Type, {by} points at {zoom}: an area");

            let mut m = Model::default();
            (m.zoom_level, m.view_offset_x, m.view_offset_y) = (zoom, 0.0, 0.0);
            let mut t = crate::tools::type_on_path_tool::TypeOnPathTool::new();
            t.on_press(&mut m, at(50.0), at(50.0), false, false);
            t.on_move(&mut m, at(50.0 + by), at(50.0 + by), false, false, true);
            t.on_release(&mut m, at(50.0 + by), at(50.0 + by), false, false);
            let n = m.document().layers[0].children().map_or(0, |c| c.len());
            assert_eq!(n == 1, is_drag, "Type on a Path, {by} points at {zoom}: a path is drawn");
        }
    }

    /// Row 535 (TYPE_TOOL.md, What a click opens): `text_session/opening.json`,
    /// for both type tools.
    #[test]
    fn a_click_opens_the_text_it_can_type_in() {
        use crate::geometry::element::Visibility;
        let corpus: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_session/opening.json"))).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 45, "the corpus shrank");
        fn letters(e: &Element, out: &mut Vec<String>) {
            match e {
                Element::Text(t) => out.push(t.content()),
                Element::TextPath(t) => out.push(t.content()),
                _ => for c in e.children().unwrap_or(&[]) { letters(c, out); }
            }
        }
        let mut wrong = vec![];
        for (c, (zoom, ox, oy)) in cases.iter().flat_map(|c| [(c, (1.0, 0.0, 0.0)), (c, (2.0, 100.0, 50.0))]) {
            let mut doc = crate::geometry::svg::svg_to_document(c["svg"].as_str().unwrap());
            for (key, hide) in [("hide", true), ("lock", false)] {
                for p in c[key].as_array().unwrap() {
                    let p: Vec<usize> = serde_json::from_value(p.clone()).unwrap();
                    let mut e = doc.get_element(&p).unwrap().clone();
                    if hide { e.common_mut().visibility = Visibility::Invisible; } else { e.common_mut().locked = true; }
                    doc = doc.replace_element(&p, e);
                }
            }
            let before = doc.clone();
            let mut model = Model::new(doc, None);
            let mut tool: Box<dyn CanvasTool> = if c["tool"] == "type" { Box::new(TypeTool::new()) }
                else { Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new()) };
            (model.zoom_level, model.view_offset_x, model.view_offset_y) = (zoom, ox, oy);
            let (x, y) = (c["click"][0].as_f64().unwrap() * zoom + ox, c["click"][1].as_f64().unwrap() * zoom + oy);
            tool.on_press(&mut model, x, y, false, false);
            tool.on_release(&mut model, x, y, false, false);
            for k in ["Home", "Z"] { tool.on_key_event(&mut model, k, KeyMods::default()); }
            let mut got = vec![];
            for l in &model.document().layers { letters(l, &mut got); }
            // What each element that was there wears, whatever it became.
            fn wears(doc: &crate::document::document::Document) -> Vec<String> {
                fn walk(e: &Element, out: &mut Vec<String>) {
                    let c = e.common();
                    out.push(format!("{:?} {:?} {} {:?} {:?}", c.id, c.name, c.opacity, c.transform, c.mode));
                    for c in e.children().unwrap_or(&[]) { walk(c, out); }
                }
                let mut out = vec![];
                for l in &doc.layers { walk(l, &mut out); }
                out
            }
            let (before, after) = (wears(&before), wears(model.document()));
            let mut now = after.iter();
            if !before.iter().all(|b| now.any(|a| a == b)) { wrong.push(format!("{} {} at {zoom}: wore {before:?}, wears {after:?}", c["tool"], c["name"])); }
            // The reach is in pixels of the screen, so half as far at 200 %.
            let want = if zoom == 2.0 { c.get("after_at_200_percent").unwrap_or(&c["after"]) } else { &c["after"] };
            if serde_json::json!(got) != *want { wrong.push(format!("{} {} at {zoom}: {got:?} want {want}", c["tool"], c["name"])); }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// `text_session/lines.json` (TYPE_TOOL.md, Where the lines and the caret
    /// are): the caret before each letter, a press on it, and the text's box.
    #[test]
    fn the_caret_stands_by_its_letter() {
        the_caret_stands_by_each_letter();
    }

    /// The same where the face sets letters closer than each is alone.
    #[test]
    fn the_caret_stands_by_a_kerned_letter() {
        crate::text_measure::on_a_page(crate::text_measure::kerning_measurer, the_caret_stands_by_each_letter);
    }

    fn the_caret_stands_by_each_letter() {
        use crate::algorithms::text_runs::{baseline_shift, tspan_face, RunFace};
        let corpus: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_session/lines.json"))).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 23, "the corpus shrank");
        let mut wrong = vec![];
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let num = |k: &str, or: f64| c.get(k).and_then(|v| v.as_f64()).unwrap_or(or);
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>{}</g></svg>"#, c["text"].as_str().unwrap());
            let mut model = Model::new(crate::geometry::svg::svg_to_document(&svg), None);
            let Element::Text(t) = model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("{name}: no text") };
            // How much its line grows by each letter, as the platform sets the line.
            let scale = baseline_shift(&t).unwrap().0;
            let spacing = crate::algorithms::text_runs::letter_spacing(&t, t.font_size * scale).unwrap();
            let widths: Vec<f64> = t.tspans.iter().flat_map(|r| {
                let f = RunFace { size: r.font_size.unwrap_or(t.font_size * scale), ..tspan_face(&t, r) };
                let m = crate::text_measure::face_measurer(&f);
                let chars: Vec<char> = r.content.chars().collect();
                let edge = |i: usize| m(&chars[..=i].iter().collect::<String>()) - m(&chars[i].to_string());
                let ends = (1..=chars.len()).map(|i| if i < chars.len() { edge(i) } else { m(&r.content) });
                (0..chars.len()).map(edge).zip(ends).map(|(a, b)| b - a + spacing).collect::<Vec<_>>()
            }).collect();
            let (h, v) = c.get("scale").map_or((1.0, 1.0), |s| (s[0].as_f64().unwrap() / 100.0, s[1].as_f64().unwrap() / 100.0));
            let size = num("size", 30.0) * v;
            let lines: Vec<(usize, usize)> = serde_json::from_value(c["lines"].clone()).unwrap();
            let mut tool = TypeTool::new();
            tool.begin_session_existing(&mut model, vec![0, 0], &t, 0);
            if let Some(want) = c["height"].as_f64() {
                let got = text_draw_bounds(&t).3;
                if (got - want).abs() > 1e-6 { wrong.push(format!("{name}: {got} high, not {want}")); }
                let ends = lines.iter().enumerate().map(|(k, &(first, end))| {
                    let w: f64 = widths[first..end].iter().sum();
                    let from = c.get("indents").map_or(0.0, |v| v[k].as_f64().unwrap()) + num("anchor", 0.0) * w;
                    (from, from + w)
                });
                let (left, right) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (x, y)| (a.min(x), b.max(y)));
                let (bx, _, bw, bh) = Element::Text(t.clone()).bounds();
                if (bx - 75.0 - left * h).abs() > 1e-6 || (bw - (right - left) * h).abs() > 1e-6 {
                    wrong.push(format!("{name}: the box is {bw} wide from {bx}, not {} from {}", (right - left) * h, 75.0 + left * h));
                }
                assert_eq!(got, bh, "{name}: the box a press asks is the element's");
            }
            for (k, &(first, end)) in lines.iter().enumerate() {
                let baseline = c["baselines"][k].as_f64().unwrap();
                let indent = c.get("indents").map_or(0.0, |v| v[k].as_f64().unwrap());
                let start = indent + num("anchor", 0.0) * widths[first..end].iter().sum::<f64>();
                let wraps = lines.get(k + 1).is_some_and(|n| n.0 == end);
                // Where the highlight of a whole line ends.
                let (right, want) = (tool.build_layout(&model).unwrap().1.lines[k].width, start + widths[first..end].iter().sum::<f64>());
                if !wraps && (right - want).abs() > 1e-6 { wrong.push(format!("{name}: line {k} ends at {right}, not {want}")); }
                for i in first..=end - usize::from(wraps) {
                    let x = 75.0 + (start + widths[first..i].iter().sum::<f64>()) * h;
                    tool.edit_session_mut().unwrap().set_insertion(i, false);
                    let got = tool.caret(&model).unwrap();
                    let want = ((x, baseline - 0.8 * size), (x, baseline + 0.2 * size));
                    if [got.0.0 - want.0.0, got.0.1 - want.0.1, got.1.0 - want.1.0, got.1.1 - want.1.1].iter().any(|d| d.abs() > 1e-6) {
                        wrong.push(format!("{name}: the caret before {i} is {got:?}, not {want:?}"));
                    }
                    let at = tool.cursor_at(&model, x, baseline - 0.3 * size);
                    if at != i { wrong.push(format!("{name}: a press on the caret before {i} answers {at}")); }
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn cursor_override_returns_none_when_editing() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        // While editing, the override is the system I-beam ("text").
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
    }

    #[test]
    fn text_draw_bounds_grows_with_hard_line_breaks() {
        let one = TextElem::from_string(
            0.0, 0.0, "a",
            "sans-serif", 20.0,
            "normal", "normal", "none",
            0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None,
            CommonProps::default(),
        );
        let mut three = one.clone();
        three.tspans = vec![crate::geometry::tspan::Tspan {
            content: "a\nb\nc".to_string(),
            ..crate::geometry::tspan::Tspan::default_tspan()
        }];
        let (_, _, _, h1) = text_draw_bounds(&one);
        let (_, _, _, h3) = text_draw_bounds(&three);
        assert_eq!(h1, 20.0);
        assert_eq!(h3, 68.0);
    }

    #[test]
    fn text_draw_bounds_width_is_widest_line() {
        let mut t = TextElem::from_string(
            0.0, 0.0, "hi\nhello",
            "sans-serif", 10.0,
            "normal", "normal", "none",
            0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None,
            CommonProps::default(),
        );
        let (_, _, w_multi, _) = text_draw_bounds(&t);
        t.tspans = vec![crate::geometry::tspan::Tspan {
            content: "hello".to_string(),
            ..crate::geometry::tspan::Tspan::default_tspan()
        }];
        let (_, _, w_one, _) = text_draw_bounds(&t);
        assert_eq!(w_multi, w_one);
    }

    #[test]
    fn click_on_second_line_of_multiline_text_stays_in_session() {
        // After typing Enter then more text, a click on the second line
        // should be recognized as "inside" the edited element rather
        // than ending the session and starting a new one.
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        // Create text at (50, 50) so its first line spans roughly
        // y=[50, 66] and second line y=[66, 82] with font_size=16.
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        tool.on_key_event(&mut model, "a", KeyMods::default());
        tool.on_key_event(&mut model, "Enter", KeyMods::default());
        tool.on_key_event(&mut model, "b", KeyMods::default());
        // Sanity: still one element.
        if let Some(children) = model.document().layers[0].children() {
            assert_eq!(children.len(), 1);
        }
        // Click on the second line area (well inside y range 66..82).
        tool.on_press(&mut model, 52.0, 72.0, false, false);
        tool.on_release(&mut model, 52.0, 72.0, false, false);
        // Session should still be active and no new element created.
        assert!(tool.session.is_some());
        if let Some(children) = model.document().layers[0].children() {
            assert_eq!(children.len(), 1);
        }
    }

    #[test]
    fn cursor_is_system_ibeam_throughout_session() {
        // While a session is active the cursor override is the system
        // I-beam ("text") regardless of pointer position. The previous
        // "hide while inside, restore while outside" behavior was
        // dropped to match the other ports.
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
        tool.on_move(&mut model, 1000.0, 1000.0, false, false, false);
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
        tool.on_move(&mut model, 110.0, 108.0, false, false, false);
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
    }

    #[test]
    fn captures_keyboard_only_while_editing() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        assert!(!tool.captures_keyboard());
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        assert!(tool.captures_keyboard());
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        assert!(!tool.captures_keyboard());
    }

    #[test]
    fn arrow_keys_move_cursor() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(0, false);
        tool.on_key_event(&mut model, "ArrowRight", KeyMods::default());
        tool.on_key_event(&mut model, "ArrowRight", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().insertion, 2);
        tool.on_key_event(&mut model, "ArrowLeft", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().insertion, 1);
    }

    #[test]
    fn cmd_a_selects_all() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        let mods = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "a", mods);
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.selection_range(), (0, 5));
    }

    #[test]
    fn cmd_z_undoes_text_edit_inside_session() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("ab", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(2, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "abX");
        let mods = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "z", mods);
        assert_eq!(tool.session.as_ref().unwrap().content, "ab");
    }

    #[test]
    fn paste_text_inserts_at_caret() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("ab", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);
        let handled = tool.paste_text(&mut model, "XY");
        assert!(handled);
        assert_eq!(tool.session.as_ref().unwrap().content, "aXYb");
    }

    #[test]
    fn row861_soft_returns_pasted_and_typed_become_line_feeds() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("ab", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);

        // Flat paste carrying U+000B, U+2028, U+000C, CRLF, CR, U+2029, U+0085.
        let pasted = "1\u{000B}2\u{2028}3\u{000C}4\r\n5\r6\u{2029}7\u{0085}8";
        assert!(tool.paste_text(&mut model, pasted));
        let expected = "a1\n2\n3\n4\n5\n6\n7\n8b";
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.content, expected);
        // Caret lands right before 'b' (CRLF collapsed from 2 scalars to 1).
        assert_eq!(s.insertion, expected.chars().count() - 1);
        assert_eq!(s.anchor, s.insertion);

        // Layout sees 8 separate lines, not one unbroken line.
        let lay = crate::algorithms::text_layout::layout(
            &s.content, 0.0, 16.0, &|t: &str| t.chars().count() as f64 * 8.0,
        );
        assert_eq!(lay.lines.len(), 8);

        // Typing soft-return characters directly also inserts LF.
        tool.session.as_mut().unwrap().set_insertion(expected.chars().count(), false);
        for key in ["\u{000B}", "\u{2028}", "\u{000C}"] {
            assert!(tool.on_key_event(&mut model, key, KeyMods::default()));
            assert!(tool.on_key_event(&mut model, "x", KeyMods::default()));
        }
        assert_eq!(
            tool.session.as_ref().unwrap().content,
            format!("{expected}\nx\nx\nx")
        );

        // Rich (session tspan-clipboard) paste also normalizes soft returns
        // while keeping styling overrides and exact caret placement.
        let mut rich_tool = TypeTool::new();
        let mut rich_model = model_with_text("start", 100.0, 100.0);
        rich_tool.on_press(&mut rich_model, 105.0, 105.0, false, false);
        rich_tool.on_release(&mut rich_model, 105.0, 105.0, false, false);
        {
            let rs = rich_tool.session.as_mut().unwrap();
            rs.set_insertion(5, false);
            let t1 = crate::geometry::tspan::Tspan {
                content: "A\u{000B}B\r".into(),
                font_weight: Some("bold".into()),
                ..crate::geometry::tspan::Tspan::default_tspan()
            };
            let t2 = crate::geometry::tspan::Tspan {
                content: "\nC\u{2028}D".into(),
                font_style: Some("italic".into()),
                ..crate::geometry::tspan::Tspan::default_tspan()
            };
            rs.tspan_clipboard = Some(("A\u{000B}B\r\nC\u{2028}D".into(), vec![t1, t2]));
        }
        assert!(rich_tool.paste_text(&mut rich_model, "A\u{000B}B\r\nC\u{2028}D"));
        let rs = rich_tool.session.as_ref().unwrap();
        assert_eq!(rs.content, "startA\nB\nC\nD");
        assert_eq!(rs.insertion, "startA\nB\nC\nD".chars().count());
        if let Some(Element::Text(t)) = rich_model.document().get_element(&rs.path) {
            assert!(t.tspans.iter().any(|ts| ts.font_weight.as_deref() == Some("bold") && ts.content.contains("A\nB\n")));
            assert!(t.tspans.iter().any(|ts| ts.font_style.as_deref() == Some("italic") && ts.content == "C\nD"));
        } else {
            panic!("expected Text element");
        }
    }

    #[test]
    fn paste_text_returns_false_when_not_editing() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        assert!(!tool.paste_text(&mut model, "hi"));
    }

    #[test]
    fn click_outside_ends_session_and_starts_new() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hi", 100.0, 100.0);
        // First click: enter session on existing text.
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        assert!(tool.session.is_some());
        // Click far away on empty space.
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        tool.on_release(&mut model, 500.0, 500.0, false, false);
        // A new (empty) text element exists, and the session targets it.
        if let Some(children) = model.document().layers[0].children() {
            assert_eq!(children.len(), 2);
        }
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.content, "");
    }

    #[test]
    fn select_all_via_cmd_a_then_typing_replaces() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        let cmd = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "a", cmd);
        tool.on_key_event(&mut model, "Z", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "Z");
    }

    #[test]
    fn backspace_in_session_removes_char_before_caret() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(5, false);
        tool.on_key_event(&mut model, "Backspace", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "hell");
    }

    #[test]
    fn home_and_end_jump_to_line_bounds() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(2, false);
        tool.on_key_event(&mut model, "Home", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().insertion, 0);
        tool.on_key_event(&mut model, "End", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().insertion, 5);
    }

    #[test]
    fn delete_forward_removes_char_after_caret() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(0, false);
        tool.on_key_event(&mut model, "Delete", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "ello");
    }

    #[test]
    fn shift_arrow_extends_selection() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);
        let shift = KeyMods { shift: true, ..Default::default() };
        tool.on_key_event(&mut model, "ArrowRight", shift);
        tool.on_key_event(&mut model, "ArrowRight", shift);
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.insertion, 3);
        assert_eq!(s.selection_range(), (1, 3));
    }

    #[test]
    fn cmd_x_cuts_selection() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hello", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        let s = tool.session.as_mut().unwrap();
        s.set_insertion(0, false);
        s.set_insertion(3, true);
        let cmd = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "x", cmd);
        assert_eq!(tool.session.as_ref().unwrap().content, "lo");
    }

    #[test]
    fn deactivate_ends_session() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hi", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        assert!(tool.session.is_some());
        tool.deactivate(&mut model);
        assert!(tool.session.is_none());
        assert!(!tool.captures_keyboard());
    }

    #[test]
    fn cmd_shift_z_redoes_text_edit() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("ab", 100.0, 100.0);
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(2, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        let cmd = KeyMods { meta: true, ..Default::default() };
        let cmd_shift = KeyMods { meta: true, shift: true, ..Default::default() };
        tool.on_key_event(&mut model, "z", cmd);
        assert_eq!(tool.session.as_ref().unwrap().content, "ab");
        tool.on_key_event(&mut model, "z", cmd_shift);
        assert_eq!(tool.session.as_ref().unwrap().content, "abX");
    }

    #[test]
    fn multiple_typed_chars_share_one_document_snapshot() {
        let mut tool = TypeTool::new();
        let mut model = model_with_text("hi", 100.0, 100.0);
        let baseline = model.can_undo();
        tool.on_press(&mut model, 105.0, 105.0, false, false);
        tool.on_release(&mut model, 105.0, 105.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(2, false);
        tool.on_key_event(&mut model, "a", KeyMods::default());
        tool.on_key_event(&mut model, "b", KeyMods::default());
        tool.on_key_event(&mut model, "c", KeyMods::default());
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        // Exactly one undo step should restore the original.
        assert!(model.can_undo());
        model.undo();
        if let Some(children) = model.document().layers[0].children() {
            if let Element::Text(t) = &*children[0] {
                assert_eq!(t.content(), "hi");
            }
        }
        // And no further undo if there was none before.
        assert_eq!(model.can_undo(), baseline);
    }

    #[test]
    fn cmd_v_when_idle_is_not_captured() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        // No session: paste_text should refuse.
        assert!(!tool.paste_text(&mut model, "hi"));
    }

    #[test]
    fn enter_inserts_newline() {
        let mut tool = TypeTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        tool.on_key_event(&mut model, "a", KeyMods::default());
        tool.on_key_event(&mut model, "Enter", KeyMods::default());
        tool.on_key_event(&mut model, "b", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "a\nb");
    }

    /// Row 603: `paint/text.json`'s moved cases (`dx` and a range's own
    /// transform) put the box, the caret and a press where the letters are
    /// drawn — derived from each case's `same_as` plain texts.
    /// Off Windows Direct2D: `same_as` hardcodes standard-font x offsets, while
    /// Direct2D measures by its own face (up to ~0.012 px wider).
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn moved_ranges_box_caret_and_press_match_same_as() {
        crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
            let corpus: serde_json::Value = serde_json::from_str(
                include_str!(concat!("../../../test_fixtures/", "paint/text.json"))).unwrap();
            let cases = corpus["cases"].as_array().unwrap();
            let find = |name: &str| cases.iter().find(|c| c["name"] == name).unwrap();
            let open = |body: &str| crate::geometry::svg::svg_to_document(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 200" width="400" height="200">{body}</svg>"#));
            let eval_box = |doc: &crate::document::document::Document, path: &[usize]| {
                crate::document::evaluated_bounds::element_evaluated_bbox(doc, path).unwrap()
            };
            let mut wrong = vec![];
            for name in ["moved_along", "a_range_with_its_own_transform", "moved_along_from_the_end", "moved_along_and_raised"] {
                let c = find(name);
                let drawn_doc = open(c["drawn"].as_str().unwrap());
                let same_doc = open(c["same_as"].as_str().unwrap());
                let same_children = same_doc.layers[0].children().unwrap();
                let mut same_box = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                for k in 0..same_children.len() {
                    let (x, y, w, h) = eval_box(&same_doc, &[0, k]);
                    same_box = (same_box.0.min(x), same_box.1.min(y), same_box.2.max(x + w), same_box.3.max(y + h));
                }
                let want_box = (same_box.0, same_box.1, same_box.2 - same_box.0, same_box.3 - same_box.1);
                let got_box = eval_box(&drawn_doc, &[0, 0]);
                if [got_box.0 - want_box.0, got_box.1 - want_box.1, got_box.2 - want_box.2, got_box.3 - want_box.3]
                    .iter().any(|d| d.abs() > 1e-4)
                {
                    wrong.push(format!("{name}: box {got_box:?} != same_as {want_box:?}"));
                }

                // Caret and press for every cursor position 0..=n, derived from `same_as`.
                let Element::Text(t) = drawn_doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("{name}") };
                let mut model = Model::new(drawn_doc.clone(), None);
                let mut tool = TypeTool::new();
                tool.begin_session_existing(&mut model, vec![0, 0], &t, 0);
                let n = t.content().chars().count();
                let mut same_carets: Vec<((f64, f64), (f64, f64))> = vec![];
                for k in 0..same_children.len() {
                    let Element::Text(st) = same_doc.get_element(&vec![0, k]).unwrap().clone() else { continue };
                    let mut sm = Model::new(same_doc.clone(), None);
                    let mut stool = TypeTool::new();
                    stool.begin_session_existing(&mut sm, vec![0, k], &st, 0);
                    let sn = st.content().chars().count();
                    let tf = st.common.transform;
                    let limit = if k + 1 == same_children.len() { sn + 1 } else { sn };
                    for j in 0..limit {
                        stool.edit_session_mut().unwrap().set_insertion(j, false);
                        let (c0, c1) = stool.caret(&sm).unwrap();
                        let p0 = tf.map_or(c0, |m| m.apply_point(c0.0, c0.1));
                        let p1 = tf.map_or(c1, |m| m.apply_point(c1.0, c1.1));
                        same_carets.push((p0, p1));
                    }
                }
                assert_eq!(same_carets.len(), n + 1, "{name}: same_as char count");
                let parent_tf = crate::document::evaluated_bounds::accumulated_transform(&drawn_doc, &[0, 0], true);
                for (i, &(want_top, want_bot)) in same_carets.iter().enumerate() {
                    tool.edit_session_mut().unwrap().set_insertion(i, false);
                    let (got_top, got_bot) = tool.caret(&model).unwrap();
                    if [got_top.0 - want_top.0, got_top.1 - want_top.1, got_bot.0 - want_bot.0, got_bot.1 - want_bot.1]
                        .iter().any(|d| d.abs() > 1e-4)
                    {
                        wrong.push(format!("{name}[{i}]: caret ({got_top:?}, {got_bot:?}) != ({want_top:?}, {want_bot:?})"));
                    }
                    let mid = ((want_top.0 + want_bot.0) * 0.5, (want_top.1 + want_bot.1) * 0.5);
                    let page = parent_tf.map_or(mid, |m| m.apply_point(mid.0, mid.1));
                    let at = tool.cursor_at(&model, page.0, page.1);
                    if at != i {
                        wrong.push(format!("{name}[{i}]: cursor_at({page:?}) = {at}, want {i}"));
                    }
                }
                // Opening press on the last letter's caret midpoint must hit the text's box and open it.
                let (last_top, last_bot) = same_carets[n - 1];
                let mid = ((last_top.0 + last_bot.0) * 0.5, (last_top.1 + last_bot.1) * 0.5);
                let page = parent_tf.map_or(mid, |m| m.apply_point(mid.0, mid.1));
                let mut open_model = Model::new(drawn_doc.clone(), None);
                let mut open_tool = TypeTool::new();
                open_tool.on_press(&mut open_model, page.0, page.1, false, false);
                open_tool.on_release(&mut open_model, page.0, page.1, false, false);
                match open_tool.session() {
                    Some(s) if s.path == vec![0, 0] && s.insertion == n - 1 => {}
                    other => wrong.push(format!("{name}: opening press at {page:?} gave {other:?}, want insertion {}", n - 1)),
                }
            }
            // Control: `a_range_moved_along_in_a_frame` is area text, so `dx` is NOT drawn and does NOT move the caret.
            let frame_case = find("a_range_moved_along_in_a_frame");
            let frame_doc = open(frame_case["drawn"].as_str().unwrap());
            let Element::Text(ft) = frame_doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("frame") };
            assert!(!crate::algorithms::text_runs::is_nudged(&ft), "area text is not nudged");
            let mut fm = Model::new(frame_doc, None);
            let mut ftool = TypeTool::new();
            ftool.begin_session_existing(&mut fm, vec![0, 0], &ft, 3);
            let ((fx, _), _) = ftool.caret(&fm).unwrap();
            assert!((fx - ft.x).abs() < 1e-4, "area text dx must not shift wrapped line 2: got {fx} want {}", ft.x);
            assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
        });
    }

    /// Row 575: probes for items (4)-(11) on text boxes, carets, presses, scales, and box-height.
    #[test]
    fn row575_text_caret_box_and_press_probes() {
        let open = |inner: &str| crate::geometry::svg::svg_to_document(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>{inner}</g></svg>"#));
        let click_and_type = |inner: &str, x: f64, y: f64| -> Vec<String> {
            let mut m = Model::new(open(inner), None);
            let mut tool = TypeTool::new();
            tool.on_press(&mut m, x, y, false, false);
            tool.on_release(&mut m, x, y, false, false);
            tool.on_key_event(&mut m, "Z", KeyMods::default());
            m.document().layers[0].children().unwrap().iter().filter_map(|e| {
                if let Element::Text(t) = &**e { Some(t.content()) } else { None }
            }).collect()
        };
        let text_box = |d: &crate::document::document::Document| {
            let Element::Text(t) = d.get_element(&vec![0, 0]).unwrap() else { panic!("no text") };
            Element::Text(t.clone()).bounds()
        };
        let mut wrong = vec![];

        // (4) A bullet is inside a point text's box, and clicking it opens the text.
        let bullet_svg = r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none"><tspan jas:role="paragraph" jas:list-style="bullet-disc"></tspan><tspan>ab</tspan></text>"#;
        let bullet_doc = open(bullet_svg);
        let (bx, _, _, _) = text_box(&bullet_doc);
        if (bx - 75.0).abs() > 1e-4 { wrong.push(format!("(4) bullet box x={bx}, want 75.0")); }
        let got_b = click_and_type(bullet_svg, 76.0, 140.0);
        if got_b != vec!["Zab"] { wrong.push(format!("(4) click on bullet gave {got_b:?}, want [\"Zab\"]")); }

        // (5) A second click 3pt right of an empty point text stays in the one text.
        let mut m5 = fresh_model();
        let mut t5 = TypeTool::new();
        t5.on_press(&mut m5, 100.0, 100.0, false, false);
        t5.on_release(&mut m5, 100.0, 100.0, false, false);
        t5.on_press(&mut m5, 103.0, 100.0, false, false);
        t5.on_release(&mut m5, 103.0, 100.0, false, false);
        let n5 = m5.document().layers[0].children().unwrap().len();
        if n5 != 1 { wrong.push(format!("(5) second click 3pt right left {n5} texts, want 1")); }

        // (6) Flat text with text-transform="uppercase" or font-variant="small-caps" boxes the cased letters.
        crate::text_measure::on_a_page(crate::text_measure::kerning_measurer, || {
            let upper_doc = open(r#"<text x="100" y="200" font-family="Arial" font-size="40" text-transform="uppercase" fill="rgb(0,0,0)">abc</text>"#);
            let caps_doc = open(r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)">ABC</text>"#);
            let sc_doc = open(r#"<text x="100" y="200" font-family="Arial" font-size="40" font-variant="small-caps" fill="rgb(0,0,0)">abc</text>"#);
            let uw = text_box(&upper_doc).2;
            let cw = text_box(&caps_doc).2;
            let sw = text_box(&sc_doc).2;
            if (uw - cw).abs() > 1e-4 { wrong.push(format!("(6) uppercase width {uw} != ABC {cw}")); }
            if (sw - cw).abs() > 1e-4 { wrong.push(format!("(6) small-caps width {sw} != ABC {cw}")); }
        });

        // (7) Baseline shift moves the point text's box with the letters.
        let raised_svg = r#"<text x="100" y="200" font-family="Arial" font-size="40" baseline-shift="40pt" fill="rgb(0,0,0)">ab</text>"#;
        let raised_doc = open(raised_svg);
        let (_, ry, _, rh) = text_box(&raised_doc);
        if (ry - 86.0).abs() > 1e-4 || (rh - 30.0).abs() > 1e-4 {
            wrong.push(format!("(7) raised box y={ry} h={rh}, want y=86 h=30"));
        }
        let got_r = click_and_type(raised_svg, 80.0, 100.0);
        if got_r != vec!["Zab"] { wrong.push(format!("(7) click on raised letters gave {got_r:?}, want [\"Zab\"]")); }

        // (8) Caret in an empty centred, right, indented, or bulleted text stands where the first letter will.
        for (label, inner, want_x) in [
            ("centred", r#"<text x="100" y="200" font-size="40" style="inline-size: 400px; white-space: pre-wrap;" jas:box-height="200" fill="rgb(0,0,0)"><tspan jas:role="paragraph" text-align="center"></tspan><tspan></tspan></text>"#, 225.0),
            ("right", r#"<text x="100" y="200" font-size="40" style="inline-size: 400px; white-space: pre-wrap;" jas:box-height="200" fill="rgb(0,0,0)"><tspan jas:role="paragraph" text-align="right"></tspan><tspan></tspan></text>"#, 375.0),
            ("indented", r#"<text x="100" y="200" font-size="40" fill="rgb(0,0,0)"><tspan jas:role="paragraph" jas:left-indent="10" text-indent="8"></tspan><tspan></tspan></text>"#, 93.0),
            ("bulleted", r#"<text x="100" y="200" font-size="40" fill="rgb(0,0,0)"><tspan jas:role="paragraph" jas:left-indent="10" jas:list-style="bullet-disc"></tspan><tspan></tspan></text>"#, 97.0),
        ] {
            let mut m = Model::new(open(inner), None);
            let Element::Text(t) = m.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("{label}") };
            let mut tool = TypeTool::new();
            tool.begin_session_existing(&mut m, vec![0, 0], &t, 0);
            let ((cx, _), _) = tool.caret(&m).unwrap();
            if (cx - want_x).abs() > 1e-4 { wrong.push(format!("(8) empty {label} caret x={cx}, want {want_x}")); }
        }

        // (9) Multi-line baseline shift: press lands on the right line, and line.top matches caret top.
        let s1 = r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none" baseline-shift="20pt">ab
cd</text>"#;
        let s2 = r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none" baseline-shift="sub" line-height="20pt">ab
cd</text>"#;
        let s3 = r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none" baseline-shift="sub">ab
cd</text>"#;
        if click_and_type(s1, 75.0, 157.0) != vec!["ab\nZcd"] { wrong.push(format!("(9) s1 gave {:?}", click_and_type(s1, 75.0, 157.0))); }
        if click_and_type(s2, 75.0, 149.7) != vec!["Zab\ncd"] { wrong.push(format!("(9) s2 gave {:?}", click_and_type(s2, 75.0, 149.7))); }
        if click_and_type(s3, 75.0, 153.0) != vec!["Zab\ncd"] { wrong.push(format!("(9) s3 gave {:?}", click_and_type(s3, 75.0, 153.0))); }
        let sup_doc = open(r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none" baseline-shift="super">ab
cd</text>"#);
        let Element::Text(sup_t) = sup_doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("super") };
        let sup_lay = crate::algorithms::text_runs::layout_as_drawn(&sup_t, &crate::text_measure::face_measurer);
        if (sup_t.y + sup_lay.lines[0].top - 122.7).abs() > 1e-4 {
            wrong.push(format!("(9) super line[0] highlight top {}, want 122.7", sup_t.y + sup_lay.lines[0].top));
        }

        // (10) Scale 0, negative, NaN, inf fall back to 1.0 (no div-by-zero or negative/NaN box).
        let s0 = r#"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none" horizontal-scale="0">ab
cd</text>"#;
        if click_and_type(s0, 75.0, 140.0) != vec!["Zab\ncd"] { wrong.push(format!("(10) scale=0 click gave {:?}", click_and_type(s0, 75.0, 140.0))); }
        for bad in ["0", "-100", "nan", "inf"] {
            let d = open(&format!(r#"<text x="100" y="200" font-size="40" horizontal-scale="{bad}" vertical-scale="{bad}" fill="rgb(0,0,0)">ab</text>"#));
            let (_, _, w, h) = text_box(&d);
            if !(w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0) {
                wrong.push(format!("(10) bad scale={bad} gave w={w} h={h}"));
            }
        }

        // (11) jas:box-height="inf" or "nan" falls back to finite positive height.
        for bad in ["inf", "nan"] {
            let d = open(&format!(r#"<text x="10" y="30" font-size="16" style="inline-size: 110px; white-space: pre-wrap;" jas:box-height="{bad}">ete a Noel</text>"#));
            let Element::Text(t) = d.get_element(&vec![0, 0]).unwrap() else { panic!("inf") };
            if !(t.height.is_finite() && t.height > 0.0 && t.height < 1e6) {
                wrong.push(format!("(11) box-height={bad} gave {}", t.height));
            }
        }

        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Row 625: after a letter that expands to two in capitals (`ß` -> `SS`),
    /// the caret at the end of `straße` stands at the end of its line, a press
    /// there types after the last letter, and a press before the final `E`
    /// types before `e` (not after it).
    #[test]
    fn row625_caret_and_press_after_sharp_s_in_capitals() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">straße</text></g></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let mut model = Model::new(doc, None);
        let Element::Text(t) = model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no text") };
        let mut tool = TypeTool::new();
        // Open session with caret after the last source char ("straße" = 6 chars, "STRASSE" = 7 drawn chars).
        tool.begin_session_existing(&mut model, vec![0, 0], &t, 6);
        let (_, lay) = tool.build_layout(&model).unwrap();
        let line_end_x = t.x + lay.lines[0].width;
        let ((cx, _), _) = tool.caret(&model).unwrap();
        assert!(
            (cx - line_end_x).abs() < 1e-4,
            "caret after 'straße' in capitals must stand at end of line ({line_end_x}), got {cx}"
        );

        // Press at the end of the line -> types after 'e'.
        let mid_y = t.y + lay.lines[0].top + lay.lines[0].height * 0.5;
        tool.on_press(&mut model, line_end_x - 1.0, mid_y, false, false);
        tool.on_release(&mut model, line_end_x - 1.0, mid_y, false, false);
        tool.on_key_event(&mut model, "!", KeyMods::default());
        let Element::Text(after_end) = model.document().get_element(&vec![0, 0]).unwrap() else { panic!("no text") };
        assert_eq!(after_end.content(), "straße!", "press at end of line must type after last letter");

        // Fresh session: press at the start of the last letter 'E' (glyph 6 of "STRASSE") -> types before 'e'.
        let doc2 = crate::geometry::svg::svg_to_document(svg);
        let mut model2 = Model::new(doc2, None);
        let mut tool2 = TypeTool::new();
        let e_left_x = t.x + lay.glyphs[6].x + 1.0;
        tool2.on_press(&mut model2, e_left_x, mid_y, false, false);
        tool2.on_release(&mut model2, e_left_x, mid_y, false, false);
        tool2.on_key_event(&mut model2, "!", KeyMods::default());
        let Element::Text(after_mid) = model2.document().get_element(&vec![0, 0]).unwrap() else { panic!("no text") };
        assert_eq!(after_mid.content(), "straß!e", "press on left edge of final 'E' must type before 'e'");

        // Multi-line Home/End and ArrowUp/ArrowDown keep source indices exact across `ß` -> `SS`.
        let multi_svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\" width=\"400\" height=\"200\"><g><text x=\"20\" y=\"60\" font-family=\"Courier New\" font-size=\"40\" style=\"text-transform: uppercase;\" fill=\"rgb(0,0,0)\" stroke=\"none\">straße\nstraße</text></g></svg>";
        let mut model3 = Model::new(crate::geometry::svg::svg_to_document(multi_svg), None);
        let Element::Text(t3) = model3.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no text") };
        let mut tool3 = TypeTool::new();
        tool3.begin_session_existing(&mut model3, vec![0, 0], &t3, 0);
        tool3.on_key_event(&mut model3, "End", KeyMods::default());
        assert_eq!(tool3.session().unwrap().insertion, 6, "End on line 1 lands at source index 6 (after 'e')");
        tool3.on_key_event(&mut model3, "ArrowDown", KeyMods::default());
        assert_eq!(tool3.session().unwrap().insertion, 13, "ArrowDown from end of line 1 lands at end of line 2 (source index 13)");
        tool3.on_key_event(&mut model3, "Home", KeyMods::default());
        assert_eq!(tool3.session().unwrap().insertion, 7, "Home on line 2 lands at source index 7 (start of line 2)");
        tool3.on_key_event(&mut model3, "ArrowUp", KeyMods::default());
        assert_eq!(tool3.session().unwrap().insertion, 0, "ArrowUp from start of line 2 lands at source index 0");
    }

    /// Row 625: ArrowUp/ArrowDown map back to source indices mid-line (`ßab\nßab`),
    /// moved text (`dx`) measures cased letters and maps caret/press/selection, and
    /// `draw_overlay` paints selection highlights under the mapped drawn letter alone.
    #[test]
    fn row625_up_down_moved_text_and_overlay_selection_mapped() {
        use crate::geometry::element::Transform;
        use crate::painter::PathCommand;
        use crate::painter::recording::{Command, RecordingPainter};

        // 1. Mid-line ArrowUp / ArrowDown across `ß` -> `SS`:
        //    "ßab\nßab" -> source indices: line 1 = 0('ß') 1('a') 2('b') 3('\n'),
        //    line 2 = 4('ß') 5('a') 6('b') 7(end). After 'a' on line 2 is source 6;
        //    Up must land after 'a' on line 1 (source 2), Down back to source 6.
        let ud_svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\" width=\"400\" height=\"200\"><g><text x=\"20\" y=\"60\" font-family=\"Courier New\" font-size=\"40\" style=\"text-transform: uppercase;\" fill=\"rgb(0,0,0)\" stroke=\"none\">ßab\nßab</text></g></svg>";
        let mut ud_model = Model::new(crate::geometry::svg::svg_to_document(ud_svg), None);
        let Element::Text(ud_t) = ud_model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no text") };
        let mut ud_tool = TypeTool::new();
        ud_tool.begin_session_existing(&mut ud_model, vec![0, 0], &ud_t, 6);
        ud_tool.on_key_event(&mut ud_model, "ArrowUp", KeyMods::default());
        assert_eq!(ud_tool.session().unwrap().insertion, 2, "ArrowUp after 'a' on line 2 must land after 'a' on line 1 (source 2)");
        ud_tool.on_key_event(&mut ud_model, "ArrowDown", KeyMods::default());
        assert_eq!(ud_tool.session().unwrap().insertion, 6, "ArrowDown after 'a' on line 1 must land after 'a' on line 2 (source 6)");

        // 2. Drawn selection on plain text ("straße" in capitals, last letter 'e' = source 5..6):
        //    blue selection rect must cover glyph 6 ('E') alone, not glyph 5 ('S').
        let plain_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">straße</text></g></svg>"#;
        let mut p_model = Model::new(crate::geometry::svg::svg_to_document(plain_svg), None);
        let Element::Text(pt) = p_model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no text") };
        let mut p_tool = TypeTool::new();
        p_tool.begin_session_existing(&mut p_model, vec![0, 0], &pt, 5);
        p_tool.session.as_mut().unwrap().set_insertion(6, true);
        let (_, p_lay) = p_tool.build_layout(&p_model).unwrap();
        let mut rec = RecordingPainter::new();
        {
            let mut ctx = OverlayCtx::new(&mut rec);
            p_tool.draw_overlay(&p_model, &mut ctx);
            ctx.finish();
        }
        let sel_rects: Vec<_> = rec.commands().iter().filter_map(|c| match c {
            Command::FillRect { rect, .. } => Some(*rect),
            _ => None,
        }).collect();
        assert_eq!(sel_rects.len(), 1, "expected 1 selection rect, got {sel_rects:?}");
        let want_x = pt.x + p_lay.glyphs[6].x;
        let want_w = p_lay.lines[0].width - p_lay.glyphs[6].x;
        assert!(
            (sel_rects[0].x - want_x).abs() < 1e-3 && (sel_rects[0].w - want_w).abs() < 1e-3,
            "selection for last letter 'e' must sit under glyph 6 ('E': x={want_x}, w={want_w}), got {:?}",
            sel_rects[0]
        );

        // 3. Moved text (`dx` on second tspan): measured in cased letters ("STR" + "ASSE"),
        //    caret at source 6 at end of 'E', press on left half of 'E' types before 'e',
        //    and drawn selection for (5, 6) covers only moved 'E'.
        let moved_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">str<tspan dx="0.5em">aße</tspan></text></g></svg>"#;
        let m_doc = crate::geometry::svg::svg_to_document(moved_svg);
        let mut m_model = Model::new(m_doc, None);
        let Element::Text(mt) = m_model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no moved text") };
        assert!(crate::algorithms::text_runs::is_nudged(&mt), "tspan with dx must be nudged");
        let ranges = crate::algorithms::text_runs::moved_ranges(&mt, &crate::text_measure::face_measurer);
        assert_eq!(ranges.len(), 2);
        assert_eq!((ranges[0].start, ranges[0].end, ranges[1].start, ranges[1].end), (0, 3, 3, 7),
                   "moved_ranges must measure cased letters ('STR' + 'ASSE' = 7 drawn chars)");
        let r1 = &ranges[1];
        let e_left = mt.x + r1.transform.apply_point(r1.edges[3], 0.0).0;
        let e_right = mt.x + r1.transform.apply_point(r1.edges[4], 0.0).0;
        let mid_y = mt.y + r1.transform.apply_point(0.0, -0.3 * r1.size).1;

        let mut m_tool = TypeTool::new();
        m_tool.begin_session_existing(&mut m_model, vec![0, 0], &mt, 6);
        let ((mcx, _), _) = m_tool.caret(&m_model).unwrap();
        assert!(
            (mcx - e_right).abs() < 1e-3,
            "moved text caret at source 6 must stand at right edge of 'E' ({e_right}), got {mcx}"
        );

        // Drawn selection for last letter 'e' (source 5..6) on moved text.
        m_tool.session.as_mut().unwrap().set_insertion(5, false);
        m_tool.session.as_mut().unwrap().set_insertion(6, true);
        let mut m_rec = RecordingPainter::new();
        {
            let mut ctx = OverlayCtx::new(&mut m_rec);
            m_tool.draw_overlay(&m_model, &mut ctx);
            ctx.finish();
        }
        let mut stack = vec![Transform::IDENTITY];
        let mut xs: Vec<f64> = Vec::new();
        for cmd in m_rec.commands() {
            match cmd {
                Command::PushState { transform } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    stack.push(cur.multiply(transform));
                }
                Command::PopState => { stack.pop(); }
                Command::FillPath { path, .. } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    for pc in path {
                        if let PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } = *pc {
                            xs.push(cur.apply_point(x, y).0);
                        }
                    }
                }
                _ => {}
            }
        }
        let sel_min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let sel_max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (sel_min_x - e_left).abs() < 1e-3 && (sel_max_x - e_right).abs() < 1e-3,
            "moved text selection for 'e' must span [{e_left}, {e_right}], got [{sel_min_x}, {sel_max_x}]"
        );

        // Press on left half of moved 'E' -> types before 'e'.
        let mut m_model2 = Model::new(crate::geometry::svg::svg_to_document(moved_svg), None);
        let mut m_tool2 = TypeTool::new();
        m_tool2.on_press(&mut m_model2, e_left + 1.0, mid_y, false, false);
        m_tool2.on_release(&mut m_model2, e_left + 1.0, mid_y, false, false);
        m_tool2.on_key_event(&mut m_model2, "!", KeyMods::default());
        let Element::Text(m_after) = m_model2.document().get_element(&vec![0, 0]).unwrap() else { panic!("no text") };
        assert_eq!(m_after.content(), "straß!e", "press on left half of moved 'E' must type before 'e'");
    }

    /// Item 43 (row 686): the web caret after a decomposed combining accent (`cafe\u{0301}s`)
    /// stands at Chrome's exact place when letter-spacing is set, and does not move by a bit
    /// when letter-spacing is 0.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn caret_after_decomposed_accent_matches_chrome_with_letter_spacing() {
        let fx: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_bounds/letter_spacing_graphemes.json")),
        ).unwrap();
        let case = fx["cases"].as_array().unwrap().iter()
            .find(|c| c["name"] == "decomposed_cafes").unwrap();
        let text = case["text"].as_str().unwrap();
        let chrome = &case["chrome_20px_arial"];
        let want_unspaced_caret = chrome["caret_after_accent_unspaced"].as_f64().unwrap();
        let want_spaced_caret = chrome["caret_after_accent_spaced"].as_f64().unwrap();
        let want_unspaced_end = chrome["unspaced_width"].as_f64().unwrap();
        let want_spaced_end = chrome["spaced_width"].as_f64().unwrap();
        let cursor_after_accent = chrome["caret_after_accent_cursor"].as_u64().unwrap() as usize;

        // Chrome 159 Arial 20px individual/pair widths for "cafe\u{0301}s".
        fn chrome_arial_20(_font: &str, _size: f64) -> Box<dyn Fn(&str) -> f64> {
            Box::new(|s: &str| {
                s.chars().map(|c| match c {
                    'c' | 's' => 10.0,
                    'a' | 'e' => 11.123,
                    'f' => 5.557,
                    '\u{0301}' => 0.0,
                    _ => 10.0,
                }).sum()
            })
        }

        // Verify stepping 4 graphemes right from 0 lands at cursor_after_accent (5).
        let mut stepped = 0;
        for _ in 0..4 {
            stepped = crate::tools::text_edit::next_grapheme_scalar(text, stepped);
        }
        assert_eq!(stepped, cursor_after_accent);

        crate::text_measure::on_a_page(chrome_arial_20, || {
            let measure_caret = |ls: &str, cursor: usize| -> f64 {
                let mut t = TextElem::from_string(
                    0.0, 0.0, text, "Arial", 20.0, "normal", "normal", "none",
                    0.0, 0.0, None, None, CommonProps::default(),
                );
                t.letter_spacing = ls.into();
                let mut doc = crate::geometry::svg::svg_to_document(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\" width=\"400\" height=\"400\"><g/></svg>"
                );
                doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(Element::Text(t.clone())));
                let mut model = Model::new(doc, None);
                let mut tool = TypeTool::new();
                tool.begin_session_existing(&mut model, vec![0, 0], &t, cursor);
                tool.caret(&model).unwrap().0.0
            };

            let got_spaced = measure_caret("0.5em", cursor_after_accent);
            assert!(
                (got_spaced - want_spaced_caret).abs() < 1e-6,
                "caret after loose accent with 10px spacing: got {got_spaced}, Chrome is {want_spaced_caret}"
            );
            let got_spaced_end = measure_caret("0.5em", text.chars().count());
            assert!(
                (got_spaced_end - want_spaced_end).abs() < 1e-6,
                "caret at end with 10px spacing: got {got_spaced_end}, Chrome is {want_spaced_end}"
            );

            // 0-spacing control: unchanged bit-for-bit.
            assert_eq!(measure_caret("", cursor_after_accent), want_unspaced_caret);
            assert_eq!(measure_caret("0em", cursor_after_accent), want_unspaced_caret);
            assert_eq!(measure_caret("", text.chars().count()), want_unspaced_end);
        });
    }
}
