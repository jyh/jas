//! Type-on-path tool with native in-place text editing.
//!
//! Three creation flows:
//!  1. Drag on empty canvas → builds a curved path and starts editing
//!     a TextPath that flows along it.
//!  2. Click on an existing Path element → converts it to a TextPath and
//!     enters editing mode at the click position.
//!  3. Click on an existing TextPath → enters editing mode at the click
//!     position.
//!
//! Editing semantics, undo handling, and keyboard routing match
//! [`TypeTool`]; only the layout/hit-test is different.

use crate::interpreter::character_host::{NewTextLook, NEW_TEXT};
use crate::painter::overlay_ctx::OverlayCtx;

use crate::document::controller::Controller;
use crate::document::document::ElementSelection;
use crate::document::evaluated_bounds::accumulated_transform;
use crate::document::model::Model;
use crate::geometry::element::{
    Color, Element, PathCommand, PathElem, TextPathElem,
};
use crate::geometry::measure::{path_closest_offset, path_point_at_offset};
use crate::algorithms::path_text_layout::{layout_path_element, PathTextLayout};

use super::tool::{CanvasTool, KeyMods, DRAG_THRESHOLD, HIT_RADIUS};
use super::text_edit::{
    caret_width, distance_to_curve, empty_text_path_elem, point_in_element, to_page, top_element_to_open, EditTarget, SessionSlot, TextEditSession, BLINK_HALF_PERIOD_MS,
};

const OFFSET_HANDLE_RADIUS: f64 = 5.0;

#[derive(Debug, Clone)]
enum State {
    Idle,
    DragCreate {
        start_x: f64,
        start_y: f64,
        cur_x: f64,
        cur_y: f64,
        control: Option<(f64, f64)>,
    },
    OffsetDrag {
        path: Vec<usize>,
        preview: Option<f64>,
    },
}

pub struct TypeOnPathTool {
    state: State,
    session: SessionSlot,
    hover_textpath: bool,
    hover_path: bool,
    /// The press was refused: the active layer takes no new drawing.
    refused: bool,
    /// What a new text is written in, as the app last told it.
    look: std::cell::RefCell<NewTextLook>,
}

impl TypeOnPathTool {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            session: SessionSlot::default(),
            hover_textpath: false,
            hover_path: false,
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

    fn build_layout(&self, model: &Model) -> Option<(TextPathElem, PathTextLayout)> {
        let session = self.session.as_ref()?;
        if session.target != EditTarget::TextPath {
            return None;
        }
        let elem = model.document().get_element(&session.current_path())?;
        if let Element::TextPath(tp) = elem {
            let mut tp = tp.clone();
            // The session's letters, where they are ahead of the document's.
            if tp.content() != session.content {
                tp.tspans = vec![crate::geometry::tspan::Tspan {
                    content: session.content.clone(),
                    ..crate::geometry::tspan::Tspan::default_tspan()
                }];
            }
            let shown = crate::algorithms::text_runs::path_shown_content(&tp);
            let lay = layout_path_element(&tp, &shown, &letter_widths(&tp));
            Some((tp, lay))
        } else {
            None
        }
    }

    /// The Path or TextPath a press at (x, y) opens ([`top_element_to_open`]):
    /// its curve is close. This tool's only route to an existing element, and
    /// the only guard before [`Self::begin_session_convert_path`] replaces it:
    /// LOCK IS IMMUTABLE (transcripts/LAYER_STRUCTURE.md §13, §15.1), and a
    /// hidden path would be converted unseen. Swift `hitTestPathCurve(in:x:y:)`.
    fn hit_test_path_curve(model: &Model, x: f64, y: f64) -> Option<(Vec<usize>, Element)> {
        let doc = model.document();
        let reach = (HIT_RADIUS + 2.0) / model.zoom_level;
        top_element_to_open(doc, x, y, &|e, path, _, _| {
            let (Element::Path(PathElem { d, .. }) | Element::TextPath(TextPathElem { d, .. })) = e else { return None };
            (distance_to_curve(doc, path, d, x, y) <= reach).then(|| e.clone())
        })
    }

    /// Caret position `(x, y, angle)` along the path in the element's own frame.
    pub(crate) fn caret_pos(&self, model: &Model) -> Option<(f64, f64, f64)> {
        let (tp, lay) = self.build_layout(model)?;
        let cm = crate::algorithms::text_runs::CaseMap::for_text_path(&tp);
        lay.cursor_pos(cm.to_drawn(self.session.as_ref()?.insertion))
    }

    fn cursor_at(&self, model: &Model, x: f64, y: f64) -> usize {
        let Some((tp, lay)) = self.build_layout(model) else { return 0; };
        let Some((x, y)) = self.session.as_ref().and_then(|s| point_in_element(model.document(), &s.current_path(), x, y)) else { return 0; };
        crate::algorithms::text_runs::CaseMap::for_text_path(&tp).to_source(lay.hit_test(x, y))
    }

    fn sync_to_model(&self, model: &mut Model) {
        let Some(session) = self.session.as_ref() else { return; };
        model.set_session_history(Some(session.history()));
        if let Some(new_doc) = session.apply_to_document(model.document()) {
            model.write_typing(new_doc);
        }
    }

    fn begin_session_existing(
        &mut self,
        model: &mut Model,
        path: Vec<usize>,
        elem: &TextPathElem,
        cursor: usize,
    ) {
        Controller::select_element(model, &path);
        self.open_session(model, path, elem.content(), cursor);
    }

    fn open_session(&mut self, model: &mut Model, path: Vec<usize>, content: String, cursor: usize) {
        let session = TextEditSession::new(path, EditTarget::TextPath, content, cursor, now_ms());
        model.begin_typing(session.shared_path.clone(), session.open.clone());
        self.session.set(session);
    }

    /// An empty text along `d`, in the look the app told.
    fn new_text_path(&self, d: Vec<PathCommand>) -> TextPathElem {
        let (mut tp, look) = (empty_text_path_elem(d), self.look.borrow().clone());
        (tp.font_family, tp.font_size) = (look.font_family, look.font_size);
        (tp.font_weight, tp.font_style) = (look.font_weight, look.font_style);
        tp
    }

    /// Replace a Path element with an empty TextPath using the same `d`,
    /// then start an editing session.
    fn begin_session_convert_path(&mut self, model: &mut Model, path: Vec<usize>, pe: &PathElem, click_offset: f64) {
        let mut new_tp = self.new_text_path(pe.d.clone());
        new_tp.start_offset = click_offset;
        // Its place and all that it wears: it is the same thing on the page.
        new_tp.common = crate::geometry::element::CommonProps { tool_origin: None, ..pe.common.clone() };
        Controller::select_element(model, &path);
        self.open_session(model, path.clone(), String::new(), 0);
        model.write_typing(model.document().replace_element(&path, Element::TextPath(new_tp)));
    }

    /// Insert a brand new empty TextPath built from a drag gesture.
    fn begin_session_new_curve(&mut self, model: &mut Model, d: Vec<PathCommand>) {
        let new_tp = self.new_text_path(d);
        let mut doc = model.document().clone();
        let layer_idx = doc.selected_layer;
        let elem = doc.drawn_into_layer(Element::TextPath(new_tp), layer_idx);
        let path = if let Some(children) = doc.layers[layer_idx].children_mut() {
            let new_idx = children.len();
            children.push(std::rc::Rc::new(elem));
            vec![layer_idx, new_idx]
        } else {
            return;
        };
        doc.selection = vec![ElementSelection::all(path.clone())];
        self.open_session(model, path, String::new(), 0);
        model.write_typing(doc);
    }

    /// End the session: what was typed is one undo step ([`Model::end_typing`]).
    fn end_session(&mut self, model: &mut Model) {
        model.end_typing();
        self.state = State::Idle;
    }

    /// Insert clipboard text into the active session, if any.
    /// Tspan-aware when the session clipboard still matches.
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
        // Artwork (a copied shape) is not letters: the paste is the document's.
        if crate::document::op_apply::clipboard_text_is_svg(text) { return false; }
        self.session.as_mut().unwrap().insert(text);
        self.session.as_mut().unwrap().blink_epoch_ms = now_ms();
        self.sync_to_model(model);
        true
    }

    fn find_offset_handle(model: &Model, x: f64, y: f64) -> Option<(Vec<usize>, f64)> {
        let doc = model.document();
        let reach = (OFFSET_HANDLE_RADIUS + 2.0) / model.zoom_level;
        for es in &doc.selection {
            if let Some(Element::TextPath(e)) = doc.get_element(&es.path)
                && !e.d.is_empty() {
                    // Drawn at one size on the screen, and pressed there.
                    let (hx, hy) = path_point_at_offset(&e.d, e.start_offset);
                    let (hx, hy) = accumulated_transform(doc, &es.path, true).map_or((hx, hy), |m| m.apply_point(hx, hy));
                    if (x - hx).abs() <= reach && (y - hy).abs() <= reach {
                        return Some((es.path.clone(), e.start_offset));
                    }
                }
        }
        None
    }

}

/// Each letter's width as it is drawn, by this platform's font, and the spacing after it.
pub(crate) fn letter_widths(tp: &TextPathElem) -> Vec<(f64, f64)> {
    crate::algorithms::text_runs::path_letter_widths(tp, &crate::text_measure::face_measurer)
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

fn accent_color_css(t: &TextPathElem) -> String {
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

fn selection_color_css(t: &TextPathElem) -> String {
    let mut light_blue_ok = true;
    let candidates = [t.fill.as_ref().map(|f| f.color), t.stroke.as_ref().map(|s| s.color)];
    let blue_lum = relative_luminance(0.529, 0.808, 0.980);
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

impl CanvasTool for TypeOnPathTool {
    fn sync_global_state(&self, state: &serde_json::Map<String, serde_json::Value>) {
        if let Some(fields) = state.get(NEW_TEXT) { *self.look.borrow_mut() = NewTextLook::told(fields); }
    }

    fn take_opened_dialog(&mut self) -> crate::tools::tool::OpenedDialog {
        std::mem::take(&mut self.refused).then(crate::tools::tool::drawing_refused_notice).flatten()
    }

    fn on_press(&mut self, model: &mut Model, x: f64, y: f64, _shift: bool, _alt: bool) {
        let (x, y) = to_page(model, x, y);
        // Already editing? Click inside same element repositions cursor;
        // click outside ends the session and re-processes the press.
        if let Some(session) = self.session.as_ref() {
            let path = session.current_path();
            let near_elem = matches!(model.document().get_element(&path),
                Some(Element::TextPath(tp)) if distance_to_curve(model.document(), &path, &tp.d, x, y) * model.zoom_level <= 20.0);
            if near_elem {
                let cursor = self.cursor_at(model, x, y);
                let s = self.session.as_mut().unwrap();
                s.set_insertion(cursor, false);
                s.drag_active = true;
                s.blink_epoch_ms = now_ms();
                return;
            }
            self.end_session(model);
        }

        // Offset-handle drag on a selected TextPath.
        if let Some((path, _)) = Self::find_offset_handle(model, x, y) {
            self.state = State::OffsetDrag { path, preview: None };
            return;
        }

        // Hit-test for a Path or TextPath under the cursor.
        if let Some((path, elem)) = Self::hit_test_path_curve(model, x, y) {
            match elem {
                Element::TextPath(tp) => {
                    self.begin_session_existing(model, path, &tp, 0);
                    let cursor = self.cursor_at(model, x, y);
                    let s = self.session.as_mut().unwrap();
                    s.set_insertion(cursor, false);
                    s.drag_active = true;
                    s.blink_epoch_ms = now_ms();
                }
                Element::Path(pe) => {
                    let (lx, ly) = point_in_element(model.document(), &path, x, y).unwrap_or((x, y));
                    let click_offset = path_closest_offset(&pe.d, lx, ly);
                    self.begin_session_convert_path(model, path, &pe, click_offset);
                }
                _ => {}
            }
            return;
        }

        // The layer is asked while a mask is edited too: the text goes there.
        if model.document().active_layer_refuses_drawing() {
            self.refused = true;
            return;
        }
        // Empty space: start a drag-create.
        self.state = State::DragCreate {
            start_x: x,
            start_y: y,
            cur_x: x,
            cur_y: y,
            control: None,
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
        if let Some(session) = self.session.as_mut()
            && session.drag_active && dragging {
                let cursor = self.cursor_at(model, x, y);
                let s = self.session.as_mut().unwrap();
                s.set_insertion(cursor, true);
                s.blink_epoch_ms = now_ms();
                return;
            }

        match &mut self.state {
            State::OffsetDrag { path, preview } => {
                if let Some(Element::TextPath(e)) = model.document().get_element(path)
                    && !e.d.is_empty()
                    && let Some((x, y)) = point_in_element(model.document(), path, x, y) {
                        *preview = Some(path_closest_offset(&e.d, x, y));
                    }
            }
            State::DragCreate {
                start_x,
                start_y,
                cur_x,
                cur_y,
                control,
            } => {
                *cur_x = x;
                *cur_y = y;
                let sx = *start_x;
                let sy = *start_y;
                let dx = x - sx;
                let dy = y - sy;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist * model.zoom_level > DRAG_THRESHOLD {
                    let nx = -dy / dist;
                    let ny = dx / dist;
                    let mx = (sx + x) / 2.0;
                    let my = (sy + y) / 2.0;
                    *control = Some((mx + nx * dist * 0.3, my + ny * dist * 0.3));
                }
            }
            State::Idle => {}
        }

        // Hover state for cursor display.
        if self.session.is_none() {
            let hit = Self::hit_test_path_curve(model, x, y);
            self.hover_textpath = matches!(hit.as_ref().map(|(_, e)| e), Some(Element::TextPath(_)));
            self.hover_path = matches!(hit.as_ref().map(|(_, e)| e), Some(Element::Path(_)));
        } else {
            self.hover_textpath = false;
            self.hover_path = false;
        }
    }


    fn on_release(&mut self, model: &mut Model, x: f64, y: f64, _shift: bool, _alt: bool) {
        let (x, y) = to_page(model, x, y);
        if let Some(session) = self.session.as_mut() {
            session.drag_active = false;
            session.blink_epoch_ms = now_ms();
            self.state = State::Idle;
            return;
        }
        let state = std::mem::replace(&mut self.state, State::Idle);
        match state {
            State::OffsetDrag { path, preview } => {
                if let Some(new_offset) = preview {
                    let cloned = if let Some(Element::TextPath(e)) =
                        model.document().get_element(&path)
                    {
                        Some(e.clone())
                    } else {
                        None
                    };
                    if let Some(mut new_e) = cloned {
                        // One-shot edit (not a typing session): bracket it.
                        model.begin_txn();
                        new_e.start_offset = new_offset;
                        let new_doc =
                            model.document().replace_element(&path, Element::TextPath(new_e));
                        model.set_document(new_doc);
                        model.commit_txn();
                    }
                }
            }
            State::DragCreate {
                start_x,
                start_y,
                control,
                ..
            } => {
                let w = (x - start_x).abs();
                let h = (y - start_y).abs();
                if w.max(h) * model.zoom_level <= DRAG_THRESHOLD {
                    // Click without drag on empty: do nothing (user must
                    // either drag a curve or click an existing path).
                    return;
                }
                let d = if let Some((cx, cy)) = control {
                    vec![
                        PathCommand::MoveTo { x: start_x, y: start_y },
                        PathCommand::CurveTo { x1: cx, y1: cy, x2: cx, y2: cy, x, y },
                    ]
                } else {
                    vec![
                        PathCommand::MoveTo { x: start_x, y: start_y },
                        PathCommand::LineTo { x, y },
                    ]
                };
                self.begin_session_new_curve(model, d);
            }
            State::Idle => {}
        }
    }

    fn on_double_click(&mut self, _model: &mut Model, _x: f64, _y: f64) {
        if let Some(s) = self.session.as_mut() {
            s.select_all();
            s.blink_epoch_ms = now_ms();
        }
    }

    fn on_key(&mut self, model: &mut Model, key: &str) -> bool {
        self.on_key_event(model, key, KeyMods::default())
    }

    fn on_key_event(&mut self, model: &mut Model, key: &str, mods: KeyMods) -> bool {
        let Some(session) = self.session.as_mut() else { return false; };

        if mods.cmd() {
            match key {
                "a" | "A" => { session.select_all(); session.blink_epoch_ms = now_ms(); return true; }
                "z" | "Z" => {
                    if mods.shift { session.redo(); } else { session.undo(); }
                    session.blink_epoch_ms = now_ms();
                    self.sync_to_model(model);
                    return true;
                }
                "c" | "C" => {
                    // Capture tspan overrides alongside the flat text.
                    let elem_tspans: Vec<crate::geometry::tspan::Tspan> = model
                        .document()
                        .get_element(&session.path)
                        .and_then(|e| match e {
                            Element::TextPath(tp) => Some(tp.tspans.clone()),
                            Element::Text(t) => Some(t.tspans.clone()),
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
                            Element::TextPath(tp) => Some(tp.tspans.clone()),
                            Element::Text(t) => Some(t.tspans.clone()),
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
            "Escape" => { self.end_session(model); return true; }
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
            "Home" => {
                let s = self.session.as_mut().unwrap();
                s.set_insertion(0, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "End" => {
                let n = session.content.chars().count();
                let s = self.session.as_mut().unwrap();
                s.set_insertion(n, mods.shift);
                s.blink_epoch_ms = now_ms();
                return true;
            }
            "Enter" => {
                // No multi-line support along a path.
                return true;
            }
            _ => {}
        }

        if super::text_edit::is_single_grapheme(key) && !mods.cmd() {
            self.session.as_mut().unwrap().insert(key);
            self.session.as_mut().unwrap().blink_epoch_ms = now_ms();
            self.sync_to_model(model);
            return true;
        }

        false
    }

    fn captures_keyboard(&self) -> bool { self.session.is_some() }

    fn cursor_css_override(&self) -> Option<String> {
        // While editing, always use the system I-beam ("text" in CSS).
        // Matches the Swift / OCaml / Python ports.
        if self.session.is_some() {
            return Some("text".to_string());
        }
        if self.hover_textpath || self.hover_path {
            return Some(
                "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='24' height='24'%3E%3Cline x1='12' y1='3' x2='12' y2='21' stroke='black' stroke-width='1.5'/%3E%3Cline x1='8' y1='3' x2='16' y2='3' stroke='black' stroke-width='1.5'/%3E%3Cline x1='8' y1='21' x2='16' y2='21' stroke='black' stroke-width='1.5'/%3E%3C/svg%3E\") 12 12, text"
                    .to_string(),
            );
        }
        None
    }

    fn is_editing(&self) -> bool { self.session.is_some() }

    fn paste_text(&mut self, model: &mut Model, text: &str) -> bool {
        TypeOnPathTool::paste_text(self, model, text)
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
        // Everything below is on the page, as the Type tool's is: the view's
        // pan and zoom first, and a line as wide on screen at any zoom.
        ctx.translate(model.view_offset_x, model.view_offset_y);
        ctx.scale(model.zoom_level, model.zoom_level);
        let inv_zoom = if model.zoom_level == 0.0 { 1.0 } else { 1.0 / model.zoom_level };
        // Drag-create preview curve.
        if self.session.is_none()
            && let State::DragCreate {
                start_x,
                start_y,
                cur_x,
                cur_y,
                control,
            } = &self.state
            {
                ctx.set_stroke_style_str("rgb(100,100,100)");
                ctx.set_line_width(inv_zoom);
                ctx.set_line_dash(&[]);
                ctx.begin_path();
                ctx.move_to(*start_x, *start_y);
                if let Some((cx, cy)) = control {
                    ctx.bezier_curve_to(*cx, *cy, *cx, *cy, *cur_x, *cur_y);
                } else {
                    ctx.line_to(*cur_x, *cur_y);
                }
                ctx.stroke();
                ctx.set_line_dash(&[]);
            }

        // A selected text on a path shows its curve and its start handle.
        let doc = model.document();
        for es in &doc.selection {
            if let Some(Element::TextPath(e)) = doc.get_element(&es.path) {
                if e.d.is_empty() { continue; }
                let frame = accumulated_transform(doc, &es.path, true);
                ctx.set_stroke_style_str("rgba(180,180,180,0.4)");
                ctx.set_line_width(inv_zoom);
                ctx.begin_path();
                for (i, (x, y)) in crate::geometry::element::flatten_path_commands(&e.d).into_iter().enumerate() {
                    let (x, y) = frame.as_ref().map_or((x, y), |t| t.apply_point(x, y));
                    if i == 0 { ctx.move_to(x, y) } else { ctx.line_to(x, y) }
                }
                ctx.stroke();
                let offset = if let State::OffsetDrag { path, preview } = &self.state {
                    if path == &es.path { preview.unwrap_or(e.start_offset) } else { e.start_offset }
                } else { e.start_offset };
                let (hx, hy) = path_point_at_offset(&e.d, offset);
                let (hx, hy) = frame.map_or((hx, hy), |t| t.apply_point(hx, hy));
                let r = OFFSET_HANDLE_RADIUS * inv_zoom;
                ctx.set_stroke_style_str("rgb(255,140,0)");
                ctx.set_line_width(1.5 * inv_zoom);
                ctx.set_fill_style_str("rgb(255,200,80)");
                ctx.begin_path();
                ctx.move_to(hx, hy - r);
                ctx.line_to(hx + r, hy);
                ctx.line_to(hx, hy + r);
                ctx.line_to(hx - r, hy);
                ctx.close_path();
                ctx.fill();
                ctx.stroke();
            }
        }

        // Editing overlay.
        let Some(session) = self.session.as_ref() else { return; };
        let Some((tp, lay)) = self.build_layout(model) else { return; };

        // The letters are drawn through every transform above them and their
        // own, so the caret and the highlights are too.
        let frame = accumulated_transform(doc, &session.current_path(), true);
        if let Some(m) = &frame { ctx.transform(m); }

        let sel_color = selection_color_css(&tp);
        let caret_color = accent_color_css(&tp);

        // Selection: highlight each glyph in the selected range with a
        // small rotated rectangle around its center.
        let cm = crate::algorithms::text_runs::CaseMap::for_text_path(&tp);
        if session.has_selection() {
            let (src_lo, src_hi) = session.selection_range();
            let (lo, hi) = (cm.to_drawn(src_lo), cm.to_drawn(src_hi));
            ctx.set_fill_style_str(&sel_color);
            for g in &lay.glyphs {
                if g.idx < lo || g.idx >= hi || g.overflow { continue; }
                // A frame a letter, undone before the next: `finish()` closes
                // frames only at the end, so each letter would sit on the last.
                ctx.translate(g.cx, g.cy);
                ctx.rotate(g.angle);
                ctx.fill_rect(-g.width / 2.0, -tp.font_size * 0.8, g.width + g.after, tp.font_size);
                ctx.restore();
                ctx.restore();
            }
        }

        // Caret.
        if cursor_visible(session.blink_epoch_ms)
            && let Some((cx, cy, angle)) = self.caret_pos(model) {
                // The caret's rotated frame pops at the end of this branch.
        // ⭐ ROW DU: the CtxSaveGuard is GONE, not forgotten. It scoped a
        // canvas save/restore to the end of this body; `OverlayCtx::finish()`
        // closes every frame `translate`/`scale` opened at exactly that point,
        // so the balance is still the type system's job -- it just moved into
        // the facade, where every overlay gets it instead of each remembering.
                ctx.translate(cx, cy);
                ctx.rotate(angle);
                ctx.set_stroke_style_str(&caret_color);
                ctx.set_line_width(caret_width(model, frame.as_ref(), angle));
                ctx.begin_path();
                ctx.move_to(0.0, -tp.font_size * 0.8);
                ctx.line_to(0.0, tp.font_size * 0.2);
                ctx.stroke();
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::{CommonProps, Fill, PathCommand, PathElem};
    use std::rc::Rc;

    fn fresh_model() -> Model { Model::default() }

    fn model_with_path() -> Model {
        let mut model = Model::default();
        let mut doc = model.document().clone();
        let path = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 100.0 },
                PathCommand::LineTo { x: 200.0, y: 100.0 },
            ],
            fill: None,
            stroke: Some(crate::geometry::element::Stroke::new(Color::BLACK, 1.0)),
            width_points: vec![],
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(path));
        }
        model.set_document_for_test(doc);
        model
    }

    fn model_with_textpath(content: &str) -> Model {
        let mut model = Model::default();
        let mut doc = model.document().clone();
        let tp = Element::TextPath(TextPathElem::from_string(
            vec![
                PathCommand::MoveTo { x: 0.0, y: 100.0 },
                PathCommand::LineTo { x: 200.0, y: 100.0 },
            ],
            content,
            0.0,
            "sans-serif",
            16.0,
            "normal",
            "normal",
            "none",
            Some(Fill::new(Color::BLACK)),
            None,
            CommonProps::default(),
        ));
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(tp));
        }
        model.set_document_for_test(doc);
        model
    }

    #[test]
    fn new_tool_is_idle() {
        let tool = TypeOnPathTool::new();
        assert!(tool.is_idle());
    }

    #[test]
    fn drag_creates_textpath_and_starts_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = fresh_model();
        tool.on_press(&mut model, 10.0, 100.0, false, false);
        tool.on_move(&mut model, 200.0, 100.0, false, false, true);
        tool.on_release(&mut model, 200.0, 100.0, false, false);
        assert!(tool.session.is_some());
        if let Some(children) = model.document().layers[0].children() {
            assert_eq!(children.len(), 1);
            assert!(matches!(&*children[0], Element::TextPath(_)));
        }
    }

    /// TYPING.md: a new curve goes into the layer, also while a mask is edited;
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
            let mut tool = TypeOnPathTool::new();
            tool.on_press(&mut model, 300.0, 300.0, false, false);
            tool.on_move(&mut model, 380.0, 340.0, false, false, true);
            tool.on_release(&mut model, 380.0, 340.0, false, false);
            model.document().layers[active].children().unwrap().len() - before
        };
        assert_eq!(texts(false), 1, "into the layer");
        assert_eq!(texts(true), 0, "the layer is locked");
    }

    /// TYPING.md: a new curve lies where it was drawn, also in a layer that has
    /// a transform.
    #[test]
    fn a_new_curve_lies_under_the_pointer_in_a_layer_with_a_transform() {
        use crate::geometry::element::Transform;
        let mut model = fresh_model();
        let mut doc = model.document().clone();
        doc.layers[0].common_mut().transform = Some(Transform { a: 2.0, d: 2.0, e: 75.0, ..Transform::IDENTITY });
        model.set_document_for_test(doc);
        let mut tool = TypeOnPathTool::new();
        tool.on_press(&mut model, 95.0, 100.0, false, false);
        tool.on_move(&mut model, 195.0, 100.0, false, false, true);
        tool.on_release(&mut model, 195.0, 100.0, false, false);
        let Some(Element::TextPath(t)) = model.document().get_element(&vec![0, 0]).cloned() else { panic!("no text") };
        assert!(matches!(t.d[0], PathCommand::MoveTo { x: 10.0, y: 50.0 }), "{:?}", t.d);
    }

    #[test]
    fn click_existing_path_converts_to_textpath() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_path();
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_release(&mut model, 100.0, 100.0, false, false);
        assert!(tool.session.is_some());
        if let Some(children) = model.document().layers[0].children() {
            assert!(matches!(&*children[0], Element::TextPath(_)));
        }
    }

    #[test]
    fn click_existing_textpath_starts_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abc");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        assert!(tool.session.is_some());
        assert_eq!(tool.session.as_ref().unwrap().content, "abc");
    }

    /// Text being typed is unsaved work before the session ends: until
    /// 2026-12-18 the document read unmodified, so closing it lost the text
    /// without asking (row 531). A save in the middle keeps what it wrote.
    #[test]
    fn text_being_typed_is_unsaved() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hello");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        let text = |m: &Model| match &*m.document().layers[0].children().unwrap()[0] {
            Element::TextPath(t) => t.content(),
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

    #[test]
    fn typing_inserts_into_textpath_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.on_key_event(&mut model, "a", KeyMods::default());
        tool.on_key_event(&mut model, "b", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "ab");
        if let Some(children) = model.document().layers[0].children() {
            if let Element::TextPath(tp) = &*children[0] {
                assert_eq!(tp.content(), "ab");
            }
        }
    }

    #[test]
    fn escape_ends_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        assert!(tool.session.is_none());
    }

    #[test]
    fn one_snapshot_per_session_for_existing_textpath() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        assert!(!model.can_undo());
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        // Click alone — no snapshot yet.
        assert!(!model.can_undo());
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert!(model.can_undo());
        tool.on_key_event(&mut model, "Y", KeyMods::default());
        model.undo();
        if let Some(children) = model.document().layers[0].children() {
            if let Element::TextPath(tp) = &*children[0] {
                assert_eq!(tp.content(), "hi");
            }
        }
    }

    #[test]
    fn captures_keyboard_only_when_editing() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        assert!(!tool.captures_keyboard());
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        assert!(tool.captures_keyboard());
    }

    #[test]
    fn cursor_override_hides_during_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        // While editing, the override is the system I-beam ("text").
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
    }

    #[test]
    fn cursor_is_system_ibeam_throughout_textpath_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
        // Path runs y=100 from x=0 to 200; move far away in y. The
        // system I-beam stays put — the previous "restore default
        // cursor when outside the path" behavior was dropped.
        tool.on_move(&mut model, 50.0, 1000.0, false, false, false);
        assert_eq!(tool.cursor_css_override().as_deref(), Some("text"));
    }

    #[test]
    fn backspace_in_session_removes_char() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abc");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(3, false);
        tool.on_key_event(&mut model, "Backspace", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "ab");
    }

    #[test]
    fn delete_forward_in_session_removes_char_after() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abc");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(0, false);
        tool.on_key_event(&mut model, "Delete", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "bc");
    }

    #[test]
    fn shift_arrow_extends_selection_on_path() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abcd");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);
        let shift = KeyMods { shift: true, ..Default::default() };
        tool.on_key_event(&mut model, "ArrowRight", shift);
        tool.on_key_event(&mut model, "ArrowRight", shift);
        let s = tool.session.as_ref().unwrap();
        assert_eq!(s.selection_range(), (1, 3));
    }

    #[test]
    fn cmd_a_then_type_replaces_textpath_content() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hello");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        let cmd = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "a", cmd);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "X");
    }

    #[test]
    fn deactivate_ends_textpath_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("hi");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        assert!(tool.session.is_some());
        tool.deactivate(&mut model);
        assert!(tool.session.is_none());
    }

    #[test]
    fn cmd_z_undoes_textpath_edit_inside_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("ab");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(2, false);
        tool.on_key_event(&mut model, "X", KeyMods::default());
        assert_eq!(tool.session.as_ref().unwrap().content, "abX");
        let cmd = KeyMods { meta: true, ..Default::default() };
        tool.on_key_event(&mut model, "z", cmd);
        assert_eq!(tool.session.as_ref().unwrap().content, "ab");
    }

    #[test]
    fn paste_inserts_text_at_caret() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("ab");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);
        let handled = tool.paste_text(&mut model, "X");
        assert!(handled);
        assert_eq!(tool.session.as_ref().unwrap().content, "aXb");
    }

    #[test]
    fn row861_soft_returns_pasted_and_typed_on_path_become_line_feeds() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("ab");
        tool.on_press(&mut model, 50.0, 100.0, false, false);
        tool.on_release(&mut model, 50.0, 100.0, false, false);
        tool.session.as_mut().unwrap().set_insertion(1, false);
        assert!(tool.paste_text(&mut model, "1\u{000B}2\u{2028}3\u{000C}4\r\n5"));
        assert_eq!(tool.session.as_ref().unwrap().content, "a1\n2\n3\n4\n5b");
        assert_eq!(tool.session.as_ref().unwrap().insertion, 10);
        assert!(tool.on_key_event(&mut model, "\u{000B}", KeyMods::default()));
        assert_eq!(tool.session.as_ref().unwrap().content, "a1\n2\n3\n4\n5\nb");
    }

    // ===================================================================
    // LOCK IS IMMUTABLE, AND IT IS INHERITED — transcripts/LAYER_STRUCTURE.md
    // §13 (lock is inherited) and §15.1 (locked means immutable), both RULED
    // by JYH 2026-07-28.
    //
    // The Type-on-Path tool is the one place in either active port where an
    // absent lock guard costs the ARTWORK rather than an expectation: a click
    // on an existing Path DESTRUCTIVELY converts it to a TextPath
    // (`begin_session_convert_path` -> `replace_element`), and the original
    // Path is gone. So the assertion here is not "the tool refused" but the
    // stronger one — the document is BYTE-IDENTICAL, compared through the
    // canonical test JSON, which is the same serialization the cross-language
    // corpus compares.
    //
    // NOT WATCHED BY THE SHARED CORPUS, and it cannot be. Both ports' gesture
    // runners build the tool by id out of the YAML workspace
    // (`recorder::replay::build_gesture_tool` -> `YamlTool::from_workspace_tool`;
    // Swift `loadYamlTool`), and Type / Type-on-a-Path are permanent-native in
    // every port by ratified policy (NATIVE_BOUNDARY.md §"permanent-native").
    // A gesture fixture naming `type_on_path` would panic, not run. These are
    // therefore PER-PORT gates with a hand-written Swift twin in
    // JasSwift/Tests/Tools/ToolInteractionTests.swift.
    // ===================================================================

    /// Lock the containing LAYER, leaving every child's own flag false —
    /// the §13 vector, where the protection exists only as an inherited fact.
    fn lock_layer(model: &mut Model) {
        let mut doc = model.document().clone();
        doc.layers[0].common_mut().locked = true;
        model.set_document_for_test(doc);
    }

    /// Lock the layer's first child directly — the pre-§13 own-flag vector.
    fn lock_first_child(model: &mut Model) {
        let mut doc = model.document().clone();
        if let Some(children) = doc.layers[0].children_mut() {
            let mut e = (*children[0]).clone();
            e.common_mut().locked = true;
            children[0] = Rc::new(e);
        }
        model.set_document_for_test(doc);
    }

    /// Press and release at the same point (no drag, so the empty-canvas
    /// arm of `on_release` is a documented no-op) and return the canonical
    /// document JSON before and after.
    fn click_and_capture(tool: &mut TypeOnPathTool, model: &mut Model, x: f64, y: f64) -> (String, String) {
        let before = crate::geometry::test_json::document_to_test_json(model.document());
        tool.on_press(model, x, y, false, false);
        tool.on_release(model, x, y, false, false);
        let after = crate::geometry::test_json::document_to_test_json(model.document());
        (before, after)
    }

    #[test]
    fn locked_path_is_not_converted_to_textpath() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_path();
        lock_first_child(&mut model);
        let (before, after) = click_and_capture(&mut tool, &mut model, 100.0, 100.0);
        assert_eq!(before, after, "a locked Path must survive a Type-on-Path click byte-identically");
        assert!(tool.session.is_none(), "no editing session may open on a locked element");
        assert!(!model.can_undo(), "a refused conversion must not leave an undo step");
    }

    #[test]
    fn path_inside_a_locked_layer_is_not_converted_to_textpath() {
        // §13: the child's OWN flag is false. Only an inherited read sees this.
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_path();
        lock_layer(&mut model);
        let (before, after) = click_and_capture(&mut tool, &mut model, 100.0, 100.0);
        assert_eq!(before, after, "a Path inside a locked LAYER must survive byte-identically");
        assert!(tool.session.is_none(), "no editing session may open inside a locked layer");
        assert!(!model.can_undo(), "a refused conversion must not leave an undo step");
    }

    #[test]
    fn locked_textpath_does_not_open_an_editing_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abc");
        lock_first_child(&mut model);
        let (before, after) = click_and_capture(&mut tool, &mut model, 50.0, 100.0);
        assert_eq!(before, after);
        assert!(tool.session.is_none(), "typing into a locked TextPath would mutate it");
    }

    #[test]
    fn textpath_inside_a_locked_layer_does_not_open_an_editing_session() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_textpath("abc");
        lock_layer(&mut model);
        let (before, after) = click_and_capture(&mut tool, &mut model, 50.0, 100.0);
        assert_eq!(before, after);
        assert!(tool.session.is_none(), "typing into a TextPath in a locked layer would mutate it");
    }

    /// The DISCRIMINATOR. Without it every assertion above is satisfied by a
    /// tool that refuses everything — including the artist's unlocked artwork.
    #[test]
    fn an_unlocked_path_is_still_converted() {
        let mut tool = TypeOnPathTool::new();
        let mut model = model_with_path();
        let (before, after) = click_and_capture(&mut tool, &mut model, 100.0, 100.0);
        assert_ne!(before, after, "an UNLOCKED path must still convert");
        assert!(tool.session.is_some());
    }

    // How deep a press searches was open until row 535 (2026-12-18), and a probe
    // here and two in Swift pinned the two ports' different depths. It is any
    // depth now, as the Type tool's is: `test_fixtures/text_session/opening.json`.

    /// Row 625: on a path in capitals (`straße` -> `STRASSE`), pressing at the
    /// end of the drawn letters types after `e`, pressing on the left half of
    /// the final `E` types before `e`, and the caret after `straße` stands at
    /// the end of the drawn letters.
    #[test]
    fn row625_path_caret_and_press_after_sharp_s_in_capitals() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60">straße</textPath></text></g></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let mut model = Model::new(doc, None);
        let Element::TextPath(tp) = model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no textpath") };
        let mut tool = TypeOnPathTool::new();
        tool.begin_session_existing(&mut model, vec![0, 0], &tp, 6);
        let (_, lay) = tool.build_layout(&model).unwrap();
        let (end_x, end_y, _) = lay.cursor_pos(7).unwrap();
        let (cx, cy, _) = tool.caret_pos(&model).unwrap();
        assert!(
            (cx - end_x).abs() < 1e-4 && (cy - end_y).abs() < 1e-4,
            "path caret after 'straße' in capitals must stand at drawn end ({end_x}, {end_y}), got ({cx}, {cy})"
        );

        // Press at the end of "STRASSE" -> types after 'e'.
        tool.on_press(&mut model, end_x - 1.0, end_y, false, false);
        tool.on_release(&mut model, end_x - 1.0, end_y, false, false);
        tool.on_key_event(&mut model, "!", KeyMods::default());
        let Element::TextPath(after_end) = model.document().get_element(&vec![0, 0]).unwrap() else { panic!("no textpath") };
        assert_eq!(after_end.content(), "straße!", "press at end of path text must type after last letter");

        // Fresh session: press on the left edge of final 'E' (glyph 6) -> types before 'e'.
        let doc2 = crate::geometry::svg::svg_to_document(svg);
        let mut model2 = Model::new(doc2, None);
        let mut tool2 = TypeOnPathTool::new();
        let g6 = &lay.glyphs[6];
        let e_left_x = g6.cx - g6.width * 0.4;
        tool2.on_press(&mut model2, e_left_x, g6.cy, false, false);
        tool2.on_release(&mut model2, e_left_x, g6.cy, false, false);
        tool2.on_key_event(&mut model2, "!", KeyMods::default());
        let Element::TextPath(after_mid) = model2.document().get_element(&vec![0, 0]).unwrap() else { panic!("no textpath") };
        assert_eq!(after_mid.content(), "straß!e", "press on left half of final 'E' on path must type before 'e'");
    }

    /// Row 625: TypeOnPathTool::draw_overlay paints the selection highlight
    /// under the mapped drawn letter alone (last letter `'e'` of `"straße"` ->
    /// `'E'` at glyph 6, not `'S'` at glyph 5) and paints the caret at the
    /// mapped end of `"STRASSE"`.
    #[test]
    fn row625_path_overlay_selection_and_caret_mapped() {
        use crate::geometry::element::Transform;
        use crate::painter::recording::{Command, RecordingPainter};

        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60">straße</textPath></text></g></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let mut model = Model::new(doc, None);
        let Element::TextPath(tp) = model.document().get_element(&vec![0, 0]).unwrap().clone() else { panic!("no textpath") };
        let mut tool = TypeOnPathTool::new();
        tool.begin_session_existing(&mut model, vec![0, 0], &tp, 5);
        tool.session.as_mut().unwrap().set_insertion(6, true);
        let (_, lay) = tool.build_layout(&model).unwrap();
        let g6 = &lay.glyphs[6];
        let (end_x, _, _) = lay.cursor_pos(7).unwrap();

        let mut rec = RecordingPainter::new();
        {
            let mut ctx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut ctx);
            ctx.finish();
        }

        let mut stack = vec![Transform::IDENTITY];
        let mut sel_centers: Vec<f64> = Vec::new();
        let mut caret_xs: Vec<f64> = Vec::new();
        for cmd in rec.commands() {
            match cmd {
                Command::PushState { transform } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    stack.push(cur.multiply(transform));
                }
                Command::PopState => {
                    stack.pop();
                }
                Command::FillRect { rect, .. } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    let (cx, _) = cur.apply_point(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
                    sel_centers.push(cx);
                }
                Command::StrokePath { path, .. } => {
                    // The caret is a vertical 2-point line at x=0 in its translated frame.
                    if path.len() == 2 {
                        if let (PathCommand::MoveTo { x: x0, .. }, PathCommand::LineTo { x: x1, .. }) = (path[0], path[1]) {
                            if x0.abs() < 1e-6 && x1.abs() < 1e-6 {
                                let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                                let (cx, _) = cur.apply_point(0.0, 0.0);
                                caret_xs.push(cx);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        assert_eq!(sel_centers.len(), 1, "selecting last letter 'e' must highlight exactly one glyph, got {sel_centers:?}");
        assert!(
            (sel_centers[0] - g6.cx).abs() < 1e-3,
            "path selection for last letter 'e' must sit under glyph 6 ('E' at {}), got {}",
            g6.cx, sel_centers[0]
        );
        let caret_x = *caret_xs.last().expect("expected drawn caret stroke in path overlay");
        assert!(
            (caret_x - end_x).abs() < 1e-3,
            "drawn path caret at source index 6 must sit at end of 'STRASSE' ({end_x}), got {caret_x}"
        );
    }

    /// Row 788: a letter is on the path where its own middle is, the spacing
    /// after it aside, for the painter (`text_runs::along_path`) and for the
    /// tool: a line moved step by step over both ends of its path has the same
    /// letters lit and clicked as drawn, each at its own place, and the caret at
    /// its left edge.
    #[test]
    fn a_spaced_letter_is_lit_and_clicked_where_it_is_drawn() {
        use crate::algorithms::text_runs::along_path;
        use crate::geometry::element::Transform;
        use crate::painter::recording::{Command, RecordingPainter};
        let (mut some, mut wrong) = (0, vec![]);
        for path in ["M20,60 L380,60", "M20,200 A180,180 0 0 1 380,200"] {
            for (spacing, anchor) in [0, 30, -6].into_iter().flat_map(|s| ["start", "middle", "end"].map(|a| (s, a))) {
                for start in (-140..=600).step_by(7) {
                    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" letter-spacing="{spacing}" text-anchor="{anchor}"><textPath path="{path}" startOffset="{start}">ABCD</textPath></text></g></svg>"#);
                    let doc = crate::geometry::svg::svg_to_document(&svg);
                    let Element::TextPath(tp) = doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("no text on a path") };
                    let drawn = along_path(&tp, &|f| Some(crate::text_measure::face_measurer(f))).unwrap();
                    let mut model = Model::new(doc, None);
                    let mut tool = TypeOnPathTool::new();
                    tool.begin_session_existing(&mut model, vec![0, 0], &tp, 0);
                    tool.session.as_mut().unwrap().set_insertion(4, true);
                    let mut rec = RecordingPainter::new();
                    let mut ctx = OverlayCtx::new(&mut rec);
                    tool.draw_overlay(&model, &mut ctx);
                    ctx.finish();
                    let (mut stack, mut lit) = (vec![Transform::IDENTITY], vec![]);
                    for c in rec.commands() {
                        match c {
                            Command::PushState { transform } => stack.push(stack.last().unwrap().multiply(transform)),
                            Command::PopState => { stack.pop(); }
                            Command::FillRect { rect, .. } => lit.push((stack.last().unwrap().apply_point(0.0, 0.0), rect.x, rect.w)),
                            _ => {}
                        }
                    }
                    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
                    let (_, lay) = tool.build_layout(&model).unwrap();
                    let same = lit.len() == drawn.len() && drawn.iter().zip(&lit).all(|(d, ((x, y), left, wide))| {
                        let i = "ABCD".find(d.text.as_str()).unwrap();
                        let (cx, cy, angle) = lay.cursor_pos(i).unwrap();
                        let (dx, dy) = (angle.cos(), angle.sin());
                        near(d.x, *x) && near(d.y, *y) && near(*left, -d.width / 2.0) && near(*wide, d.width + d.spacing)
                            && near(cx, d.x - dx * d.width / 2.0) && near(cy, d.y - dy * d.width / 2.0)
                            && lay.hit_test(cx + dx, cy + dy) == i
                    });
                    some += drawn.len();
                    if !same { wrong.push(format!("{path} spacing {spacing} {anchor} {start}: drawn {:?} lit {}", drawn.iter().map(|d| &d.text).collect::<Vec<_>>(), lit.len())); }
                }
            }
        }
        assert!(some > 2000, "{some} letters");
        assert!(wrong.is_empty(), "{} lines, the first: {:#?}", wrong.len(), &wrong[..wrong.len().min(6)]);
    }

    /// Row 770 v2: on a `text-anchor="middle"` or `"end"` path text (including
    /// a centred line that begins before the path at `startOffset="0%"`), the
    /// caret, selection highlight, and click hit-testing match the painter's
    /// own shifted letters (`text_runs::along_path`).
    #[test]
    fn row770_path_caret_selection_and_click_match_anchored_letters() {
        use crate::algorithms::text_runs::along_path;
        use crate::geometry::element::Transform;
        use crate::painter::recording::{Command, RecordingPainter};

        // 1. Centred at 50%: caret, selection, and click all sit on the shifted letters.
        let mid_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="middle" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="50%">ABCD</textPath></text></g></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(mid_svg);
        let Element::TextPath(tp) = doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("no textpath") };
        let drawn = along_path(&tp, &|f| Some(crate::text_measure::face_measurer(f))).unwrap();
        assert_eq!(drawn.len(), 4);
        let first_left = drawn[0].x - drawn[0].width / 2.0;
        let path_y = drawn[0].y;
        let third_left = drawn[2].x - drawn[2].width / 2.0;
        let last_right = drawn[3].x + drawn[3].width / 2.0;

        let mut model = Model::new(doc, None);
        let mut tool = TypeOnPathTool::new();
        tool.begin_session_existing(&mut model, vec![0, 0], &tp, 0);
        let (c0x, c0y, _) = tool.caret_pos(&model).unwrap();
        assert!(
            (c0x - first_left).abs() < 1e-3 && (c0y - path_y).abs() < 1e-3,
            "middle caret(0) must stand at painted 'A' left edge ({first_left}, {path_y}), got ({c0x}, {c0y})"
        );
        tool.session.as_mut().unwrap().set_insertion(2, false);
        let (c2x, _, _) = tool.caret_pos(&model).unwrap();
        assert!((c2x - third_left).abs() < 1e-3, "middle caret(2)={c2x}, want {third_left}");
        tool.session.as_mut().unwrap().set_insertion(4, false);
        let (c4x, _, _) = tool.caret_pos(&model).unwrap();
        assert!((c4x - last_right).abs() < 1e-3, "middle caret(4)={c4x}, want {last_right}");

        // Selection overlay for 'A' (0..1) sits on painted 'A'.
        tool.session.as_mut().unwrap().set_insertion(0, false);
        tool.session.as_mut().unwrap().set_insertion(1, true);
        let mut rec = RecordingPainter::new();
        {
            let mut ctx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut ctx);
            ctx.finish();
        }
        let mut stack = vec![Transform::IDENTITY];
        let mut sel_centers = Vec::new();
        for cmd in rec.commands() {
            match cmd {
                Command::PushState { transform } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    stack.push(cur.multiply(transform));
                }
                Command::PopState => { stack.pop(); }
                Command::FillRect { rect, .. } => {
                    let cur = stack.last().copied().unwrap_or(Transform::IDENTITY);
                    let (cx, _) = cur.apply_point(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
                    sel_centers.push(cx);
                }
                _ => {}
            }
        }
        assert_eq!(sel_centers.len(), 1);
        assert!(
            (sel_centers[0] - drawn[0].x).abs() < 1e-3,
            "middle selection for 'A' must sit at painted 'A' center ({}), got {}",
            drawn[0].x, sel_centers[0]
        );

        // Fresh click on the left quarter of painted 'A' types before 'A'.
        let mut m_click = Model::new(crate::geometry::svg::svg_to_document(mid_svg), None);
        let mut t_click = TypeOnPathTool::new();
        t_click.on_press(&mut m_click, first_left + 1.0, path_y, false, false);
        t_click.on_release(&mut m_click, first_left + 1.0, path_y, false, false);
        t_click.on_key_event(&mut m_click, "!", KeyMods::default());
        let Element::TextPath(after_a) = m_click.document().get_element(&vec![0, 0]).unwrap() else { panic!() };
        assert_eq!(after_a.content(), "!ABCD", "click on painted 'A' must insert at 0");

        // 2. End-anchored at 50%: caret(0) at painted 'A', caret(4) at path midpoint.
        let end_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="end" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="50%">ABCD</textPath></text></g></svg>"#;
        let end_doc = crate::geometry::svg::svg_to_document(end_svg);
        let Element::TextPath(end_tp) = end_doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!() };
        let end_drawn = along_path(&end_tp, &|f| Some(crate::text_measure::face_measurer(f))).unwrap();
        let mid_pt_x = path_point_at_offset(&end_tp.d, 0.5).0;
        let mut end_model = Model::new(end_doc, None);
        let mut end_tool = TypeOnPathTool::new();
        end_tool.begin_session_existing(&mut end_model, vec![0, 0], &end_tp, 0);
        let (ec0, _, _) = end_tool.caret_pos(&end_model).unwrap();
        assert!((ec0 - (end_drawn[0].x - end_drawn[0].width / 2.0)).abs() < 1e-3, "end caret(0)={ec0}");
        end_tool.session.as_mut().unwrap().set_insertion(4, false);
        let (ec4, _, _) = end_tool.caret_pos(&end_model).unwrap();
        assert!((ec4 - mid_pt_x).abs() < 1e-3, "end caret(4)={ec4}, want {mid_pt_x}");

        // 3. Centred at 0%: starts before the path (`start_arc < 0`), so 'A' & 'B' are clipped
        //    and painted 'C' begins at path start; caret(2) and click on 'C' must sit there (no 0..1 clamp).
        let neg_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="middle" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="0%">ABCD</textPath></text></g></svg>"#;
        let neg_doc = crate::geometry::svg::svg_to_document(neg_svg);
        let Element::TextPath(neg_tp) = neg_doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!() };
        let neg_drawn = along_path(&neg_tp, &|f| Some(crate::text_measure::face_measurer(f))).unwrap();
        assert_eq!(neg_drawn.len(), 2, "only 'C' and 'D' fall on the path");
        let path_start_x = path_point_at_offset(&neg_tp.d, 0.0).0;
        let c_left = neg_drawn[0].x - neg_drawn[0].width / 2.0;
        assert!((c_left - path_start_x).abs() < 1e-3, "painted 'C' starts at {path_start_x}, got {c_left}");
        let mut neg_model = Model::new(neg_doc, None);
        let mut neg_tool = TypeOnPathTool::new();
        neg_tool.begin_session_existing(&mut neg_model, vec![0, 0], &neg_tp, 2);
        let (nc2, _, _) = neg_tool.caret_pos(&neg_model).unwrap();
        assert!(
            (nc2 - c_left).abs() < 1e-3,
            "middle startOffset=0% caret(2) must stand at painted 'C' left edge ({c_left}), got {nc2}"
        );
        // All four are selected, and only the two that are drawn are lit.
        neg_tool.session.as_mut().unwrap().set_insertion(0, false);
        neg_tool.session.as_mut().unwrap().set_insertion(4, true);
        let mut lit = RecordingPainter::new();
        let mut ctx = OverlayCtx::new(&mut lit);
        neg_tool.draw_overlay(&neg_model, &mut ctx);
        ctx.finish();
        assert_eq!(lit.commands().iter().filter(|c| matches!(c, Command::FillRect { .. })).count(), 2);
        let mut neg_click_model = Model::new(crate::geometry::svg::svg_to_document(neg_svg), None);
        let mut neg_click_tool = TypeOnPathTool::new();
        neg_click_tool.on_press(&mut neg_click_model, c_left + 1.0, path_y, false, false);
        neg_click_tool.on_release(&mut neg_click_model, c_left + 1.0, path_y, false, false);
        neg_click_tool.on_key_event(&mut neg_click_model, "!", KeyMods::default());
        let Element::TextPath(after_c) = neg_click_model.document().get_element(&vec![0, 0]).unwrap() else { panic!() };
        assert_eq!(after_c.content(), "AB!CD", "click on painted 'C' must insert before 'C'");
    }

    #[test]
    fn paste_text_and_cursor_at_follow_structural_shift() {
        use crate::document::op_apply::op_apply as apply_op;
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200">
            <rect id="a" x="0" y="0" width="10" height="10"/>
            <text id="tp1" font-family="Courier New" font-size="24"><textPath path="M20,60 L380,60">ABCD</textPath></text>
            <text id="tp2" font-family="Courier New" font-size="24"><textPath path="M20,140 L380,140">WXYZ</textPath></text>
        </svg>"#;
        let mut model = Model::new(crate::geometry::svg::svg_to_document(svg), None);
        let Element::TextPath(tp1) = model.document().get_element(&vec![0, 1]).unwrap().clone() else { panic!() };
        let mut tool = TypeOnPathTool::new();
        tool.begin_session_existing(&mut model, vec![0, 1], &tp1, 4);
        // Put a styled tspan into the session clipboard so paste_text takes the rich tspan path.
        tool.session.as_mut().unwrap().set_insertion(0, false);
        tool.session.as_mut().unwrap().set_insertion(2, true);
        let _ = tool.session.as_mut().unwrap().copy_selection_with_tspans(&tp1.tspans);
        tool.session.as_mut().unwrap().set_insertion(4, false);
        // Delete rect `a` at [0, 0] -> tp1 shifts [0, 1] -> [0, 0], tp2 shifts [0, 2] -> [0, 1].
        model.begin_txn();
        apply_op(&mut model, &serde_json::json!({"op": "delete_at", "path": [0, 0]})).unwrap();
        model.commit_txn();
        assert!(tool.is_editing());
        assert_eq!(tool.session.as_ref().unwrap().current_path(), vec![0, 0]);
        // Before M1 fix, paste_text reads stale s.path ([0, 1] = tp2), splices into tp2 instead of tp1!
        assert!(tool.paste_text(&mut model, "AB"));
        let Element::TextPath(after1) = model.document().get_element(&vec![0, 0]).unwrap() else { panic!() };
        let Element::TextPath(after2) = model.document().get_element(&vec![0, 1]).unwrap() else { panic!() };
        assert_eq!(after1.content(), "ABCDAB", "M1: rich paste must modify shifted tp1");
        assert_eq!(after2.content(), "WXYZ", "M1: neighbour tp2 must remain untouched");
    }
}
