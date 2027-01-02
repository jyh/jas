//! The wheel, and the keys that count while they are held (TOOLS.md, "Keys" and
//! "The wheel"): Space lends the Hand, Z lends the Zoom tool, and Shift, Alt and
//! Control reach the tool as they go down and up.
//!
//! A shell tells the engine what happened to the wheel or the key, and nothing
//! of what it means. Twins: the web's `keyboard.rs`, `app.rs` (`on_wheel`) and
//! the loans of `AppState`.

use crate::ffi::{JasEngine, JasStatus};
use crate::ffi_pointer::{self, MOD_ALT, MOD_CMD, MOD_SHIFT};
use crate::tools::text_edit;
use crate::tools::tool::{CanvasTool, KeyMods};

type Held = (usize, Box<dyn CanvasTool>);

/// The tools put aside while a held key has lent another one.
#[derive(Default)]
pub(crate) struct Loans {
    /// Space has the Hand; this one was in use.
    space: Option<Held>,
    /// Z has the Zoom tool.
    key: Option<KeyLoan>,
}

/// `used`: the pointer was pressed while the key was down. If not, the key was
/// tapped, and the Zoom tool is chosen.
struct KeyLoan { prior: Held, used: bool }

impl JasEngine {
    /// Space went down. A held key says itself again, and counts once. Nothing
    /// is lent while a text has the keyboard, or to the Hand itself.
    fn lend_hand(&self) {
        let hand = ffi_pointer::selectable_index("hand").expect("the Hand is a tool");
        if self.loans.borrow().space.is_some() || !self.document_is_open() || self.a_text_has_the_keys() { return; }
        // An engine whose pointer has done nothing yet holds no tool.
        let _ = ffi_pointer::hold_a_tool(self);
        if self.tool_slot().as_ref().is_none_or(|(i, _)| *i == hand) { return; }
        let Some(lent) = ffi_pointer::take(self, hand) else { return };
        let prior = ffi_pointer::change_tool(self, (hand, lent), false);
        self.loans.borrow_mut().space = prior;
    }

    fn a_text_has_the_keys(&self) -> bool {
        self.tool_slot().as_ref().is_some_and(|(_, t)| t.captures_keyboard())
    }

    /// Space went up: the tool that was in use comes back, as it was.
    fn give_back_hand(&self) -> bool {
        let Some(prior) = self.loans.borrow_mut().space.take() else { return false };
        let lent = ffi_pointer::change_tool(self, prior, false);
        ffi_pointer::lay_down(self, lent);
        true
    }

    /// Z went up, or a key whose going up nobody heard. True when a tool came back.
    fn give_back_zoom(&self) -> bool {
        let Some(loan) = self.loans.borrow_mut().key.take() else { return false };
        if !loan.used { return false; }
        let zoom = ffi_pointer::selectable_index("zoom");
        {
            // Space has the Hand at the moment: what it gives back is that tool.
            let mut loans = self.loans.borrow_mut();
            if loans.space.as_ref().is_some_and(|(i, _)| Some(*i) == zoom) {
                loans.space = Some(loan.prior);
                return false;
            }
        }
        if self.tool_slot().as_ref().map(|(i, _)| *i) != zoom { return false; }
        let lent = ffi_pointer::change_tool(self, loan.prior, false);
        ffi_pointer::lay_down(self, lent);
        true
    }

    /// A tool's own key went down (`shortcuts.yaml`'s `select_tool`).
    pub(crate) fn key_takes_tool(&self, index: usize, repeat: bool) -> JasStatus {
        // While Space lends the Hand, another tool's key does nothing.
        if repeat || self.loans.borrow().space.is_some() { return JasStatus::Ok; }
        self.give_back_zoom();
        // Without this the first key of a new engine lent Zoom for nothing.
        let _ = ffi_pointer::hold_a_tool(self);
        // The key of the tool in use does nothing (TOOLS.md).
        if self.tool_slot().as_ref().is_some_and(|(i, _)| *i == index) { return JasStatus::Ok; }
        let Some(next) = ffi_pointer::take(self, index) else { return JasStatus::MissingTarget };
        let prior = ffi_pointer::change_tool(self, (index, next), true);
        if Some(index) == ffi_pointer::selectable_index("zoom") && let Some(prior) = prior {
            self.loans.borrow_mut().key = Some(KeyLoan { prior, used: false });
        } else {
            ffi_pointer::lay_down(self, prior);
        }
        JasStatus::Ok
    }

    /// The pointer was pressed: a tool whose key is down is only lent.
    pub(crate) fn lent_key_is_used(&self) {
        if let Some(loan) = &mut self.loans.borrow_mut().key { loan.used = true; }
    }

    /// The window lost the keys, or another document comes to the front: what a
    /// held key has lent goes back.
    pub(crate) fn give_back_lent_tools(&self) {
        self.give_back_hand();
        self.give_back_zoom();
    }

    /// Shift, Alt or Control went down or up: the tool hears it, and one that
    /// follows them sees its last move again with the keys as they are now.
    fn modifier(&self, name: &str, down: bool, mods: u32) {
        let (shift, alt) = (mods & MOD_SHIFT != 0, mods & MOD_ALT != 0);
        let news = self.tool_news();
        let mut slot = self.tool_slot();
        let Some((_, tool)) = slot.as_mut() else { return };
        ffi_pointer::tell(tool.as_ref(), &news);
        self.with_model_mut(|m| {
            if down {
                tool.on_key_event(m, name, KeyMods { shift, alt, ctrl: mods & MOD_CMD != 0, meta: false });
            } else {
                tool.on_key_up(m, name);
            }
            if let Some((x, y, dragging)) = tool.move_to_repeat(shift, alt) {
                tool.on_move(m, x, y, shift, alt, dragging);
            }
        });
        let writes = tool.drain_pending_panel_writes();
        drop(slot);
        crate::ffi::apply_tool_panel_writes(self, writes);
    }
}

/// **A key that counts while it is held** went down (`down` 1) or up (0): `key`
/// is `Space`, `Z`, `Shift`, `Alt` or `Control`, `mods` the modifiers as they
/// are after it. An empty `key` says that the window lost the keyboard, so that
/// no key going up will be heard. Space lends the Hand and Z, pressed for the
/// Zoom tool as the character it is ([`crate::ffi::jas_dispatch_action`]), goes
/// back here if the pointer was pressed meanwhile; a modifier reaches the tool,
/// also in the middle of a drag with the pointer at rest. While a dialog is open
/// only what goes up counts. Any other name is `UnknownVerb`.
///
/// # Safety
/// `e` must be NULL or live; `key` NULL or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_key_held(e: *mut JasEngine, key: *const u8, len: usize, down: u8, mods: u32) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    let Ok(key) = (unsafe { crate::ffi::utf8(key, len) }) else { return JasStatus::BadUtf8 };
    let down = down != 0;
    if down && engine.a_dialog_is_open() { return JasStatus::Ok; }
    match (key, down) {
        ("", _) => {
            for key in ["Shift", "Alt", "Control"] { engine.modifier(key, false, 0); }
            engine.give_back_lent_tools();
        }
        ("Space", true) => engine.lend_hand(),
        ("Space", false) => { engine.give_back_hand(); }
        // The character took the tool already.
        ("Z", true) => {}
        ("Z", false) => { engine.give_back_zoom(); }
        ("Shift" | "Alt" | "Control", _) => engine.modifier(key, down, mods),
        _ => return JasStatus::UnknownVerb,
    }
    engine.reveal_layers_selection_if_changed();
    JasStatus::Ok
}

/// **The wheel, or two fingers on a trackpad**, over the drawing at (`x`, `y`) in
/// PHYSICAL pixels. `dx` and `dy` are the way the page would scroll, in pixels of
/// the page: right and down positive. The view alone moves; with `MOD_ALT` it
/// takes one step of `zoom_in` (`dy` < 0) or `zoom_out` about the pointer,
/// whatever the size of `dy`.
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_wheel_event(e: *mut JasEngine, x: f64, y: f64, dx: f64, dy: f64, mods: u32) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    if ![x, y, dx, dy].iter().all(|n| n.is_finite()) { return JasStatus::BadParamType; }
    if !engine.document_is_open() || engine.a_dialog_is_open() { return JasStatus::Ok; }
    if mods & MOD_ALT != 0 {
        if dy == 0.0 { return JasStatus::Ok; }
        let s = engine.dpi_scale();
        let action = if dy < 0.0 { "zoom_in" } else { "zoom_out" };
        let req = serde_json::json!({"action": action, "params": {"anchor_x": x / s, "anchor_y": y / s}}).to_string();
        let reply = unsafe { crate::ffi::jas_dispatch_action(e, req.as_ptr(), req.len()) };
        let ran = !reply.ptr.is_null() && reply.len > 0;
        unsafe { crate::ffi::jas_free(reply) };
        return if ran { JasStatus::Ok } else { JasStatus::UnknownVerb };
    }
    engine.with_model_mut(|m| {
        m.finish_glide();
        m.view_offset_x -= dx;
        m.view_offset_y -= dy;
    });
    JasStatus::Ok
}

/// Milliseconds since the first look at what moves by itself.
fn ticking() -> f64 {
    thread_local!(static START: std::time::Instant = std::time::Instant::now());
    START.with(|s| s.elapsed().as_secs_f64() * 1000.0)
}

impl JasEngine {
    fn step_moves(&self, clock: fn() -> f64, may_glide: bool) -> i32 {
        text_edit::blink_by(Some(clock));
        let now = clock();
        let gliding = self.with_model_mut(|m| {
            m.may_glide = may_glide;
            if !may_glide { m.finish_glide(); }
            m.step_glide(now)
        });
        if gliding { return 0; }
        let slot = self.tool_slot();
        let Some(text) = slot.as_ref().and_then(|(_, t)| t.edit_session()) else { return -1 };
        let half = text_edit::BLINK_HALF_PERIOD_MS;
        (half - (now - text.blink_epoch_ms).max(0.0) % half).ceil() as i32
    }
}

/// **What moves by itself**: a step of the view that glides (EFFECTS.md, "A step
/// glides"), unless `may_glide` is 0, as where the system asks for less motion,
/// and the blinking caret. A shell calls this before each frame, and again when
/// the answer says: 0, at once, for a view on its way; n, in n milliseconds,
/// when the caret comes or goes; -1, not until something happened. Before the
/// first call nothing glides and no caret blinks, so a shell whose pictures are
/// compared leaves it out. The clock is the thread's: one thread draws, and has
/// one engine that is looked at so. A NULL engine answers -1.
///
/// # Safety
/// `e` must be NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_step_moves(e: *mut JasEngine, may_glide: u8) -> i32 {
    unsafe { e.as_ref() }.map_or(-1, |engine| engine.step_moves(ticking, may_glide != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;
    use crate::ffi_pointer::{jas_pointer_event, KIND_MOVE, KIND_PRESS, KIND_RELEASE, MOD_DRAGGING};
    use serde_json::Value;

    struct E(*mut JasEngine);
    impl Drop for E { fn drop(&mut self) { unsafe { jas_engine_free(self.0) } } }
    impl E {
        fn new() -> E { E(jas_engine_new()) }
        fn engine(&self) -> &JasEngine { unsafe { self.0.as_ref() }.unwrap() }
        fn act(&self, req: &str) -> Value {
            let b = unsafe { jas_dispatch_action(self.0, req.as_ptr(), req.len()) };
            if b.ptr.is_null() { return Value::Null; }
            let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
            unsafe { jas_free(b) };
            serde_json::from_slice(&s).unwrap_or(Value::Null)
        }
        fn press_key(&self, k: &str) -> Value { self.act(&format!(r#"{{"key":"{k}"}}"#)) }
        fn repeat_key(&self, k: &str) { self.act(&format!(r#"{{"key":"{k}","mods":{{"repeat":true}}}}"#)); }
        fn held(&self, k: &str, down: bool, mods: u32) {
            assert_eq!(unsafe { jas_key_held(self.0, k.as_ptr(), k.len(), u8::from(down), mods) }, JasStatus::Ok);
        }
        fn pointer(&self, kind: u32, x: f64, y: f64, mods: u32) { unsafe { jas_pointer_event(self.0, kind, x, y, mods) }; }
        fn tool(&self) -> String { self.engine().active_tool_state().unwrap_or_default() }
        fn view(&self) -> (f64, f64, f64) { self.engine().with_model(|m| (m.view_offset_x, m.view_offset_y, m.zoom_level)) }
        fn boxes(&self) -> Vec<(f64, f64, f64, f64)> {
            self.engine().with_document(|d| d.layers.iter().flat_map(|l| l.children().into_iter().flatten().map(|c| c.bounds())).collect())
        }
    }

    #[test]
    fn space_lends_the_hand_and_the_tool_comes_back() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.press_key("m");
        assert_eq!(e.tool(), "rect");
        let before = e.view();
        e.held("Space", true, 0);
        e.held("Space", true, 0);
        assert_eq!(e.tool(), "hand");
        assert_eq!(e.press_key("v")["doc_changed"], false, "another tool's key is taken, and does nothing");
        assert_eq!(e.tool(), "hand");
        e.pointer(KIND_PRESS, 100.0, 100.0, 0);
        e.pointer(KIND_MOVE, 130.0, 150.0, MOD_DRAGGING);
        e.pointer(KIND_RELEASE, 130.0, 150.0, 0);
        assert_eq!(e.view(), (before.0 + 30.0, before.1 + 50.0, before.2), "the Hand moved the view");
        e.held("Space", false, 0);
        assert_eq!(e.tool(), "rect");
        assert!(e.boxes().is_empty(), "nothing was drawn");
        // The window loses the keys: nobody will hear Space go up.
        e.held("Space", true, 0);
        e.held("", false, 0);
        assert_eq!(e.tool(), "rect");
        // The Hand by its own key is lent by nobody.
        e.press_key("h");
        e.held("Space", true, 0);
        e.held("Space", false, 0);
        assert_eq!(e.tool(), "hand");
    }

    /// Also as the first thing a hand does, before the engine holds a tool.
    #[test]
    fn z_lends_the_zoom_tool_at_the_very_start() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.press_key("z");
        e.pointer(KIND_PRESS, 200.0, 200.0, 0);
        e.pointer(KIND_RELEASE, 200.0, 200.0, 0);
        e.held("Z", false, 0);
        assert_eq!(e.tool(), "selection");
    }

    #[test]
    fn z_lends_the_zoom_tool_when_the_pointer_is_pressed_and_else_takes_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.press_key("m");
        e.press_key("z");
        e.repeat_key("z");
        e.pointer(KIND_PRESS, 200.0, 200.0, 0);
        e.pointer(KIND_RELEASE, 200.0, 200.0, 0);
        assert!(e.view().2 > 1.0, "the click zoomed: {:?}", e.view());
        e.held("Z", false, 0);
        assert_eq!(e.tool(), "rect", "it was lent");
        e.press_key("z");
        e.held("Z", false, 0);
        assert_eq!(e.tool(), "zoom", "a tap chooses it");
        // Space takes the Hand while Z is down: what it gives back is the tool before Z.
        e.press_key("m");
        e.press_key("z");
        e.pointer(KIND_PRESS, 200.0, 200.0, 0);
        e.pointer(KIND_RELEASE, 200.0, 200.0, 0);
        e.held("Space", true, 0);
        e.held("Z", false, 0);
        assert_eq!(e.tool(), "hand");
        e.held("Space", false, 0);
        assert_eq!(e.tool(), "rect");
    }

    /// Shift goes down and up in a drag while the pointer rests: the rectangle is
    /// a square at once, and again the one that was drawn.
    #[test]
    fn a_modifier_counts_in_a_drag_while_the_pointer_rests() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let drawn = |shift_up_again: bool| {
            let e = E::new();
            e.press_key("m");
            e.pointer(KIND_PRESS, 100.0, 100.0, 0);
            e.pointer(KIND_MOVE, 200.0, 140.0, MOD_DRAGGING);
            e.held("Shift", true, MOD_SHIFT);
            let seen = e.engine().tool_slot().as_ref().unwrap().1.move_to_repeat(false, false);
            assert_eq!(seen, Some((200.0, 140.0, true)), "the tool has seen the move with Shift held");
            if shift_up_again { e.held("Shift", false, 0); }
            e.pointer(KIND_RELEASE, 200.0, 140.0, if shift_up_again { 0 } else { MOD_SHIFT });
            let b = e.boxes()[0];
            (b.2, b.3)
        };
        let (w, h) = drawn(false);
        assert!((w - h).abs() < 1e-9, "{w} x {h}");
        let (w, h) = drawn(true);
        assert!(w > h + 10.0, "{w} x {h}");
    }

    /// The window loses the keyboard in a drag: no Shift goes up that anybody
    /// hears, and the tool must not go on as if it were down.
    #[test]
    fn a_modifier_ends_with_the_keyboard() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.press_key("m");
        e.pointer(KIND_PRESS, 100.0, 100.0, 0);
        e.pointer(KIND_MOVE, 200.0, 140.0, MOD_DRAGGING);
        e.held("Shift", true, MOD_SHIFT);
        e.held("", false, 0);
        let seen = e.engine().tool_slot().as_ref().unwrap().1.move_to_repeat(true, false);
        assert_eq!(seen, Some((200.0, 140.0, true)), "the tool has seen the move without Shift");
    }

    thread_local!(static HANDS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });
    fn by_hand() -> f64 { HANDS.get() }
    /// However a test ends, the next one on its thread finds no clock.
    struct NoClock;
    impl Drop for NoClock { fn drop(&mut self) { text_edit::blink_by(None); } }

    #[test]
    fn a_step_of_the_view_glides_when_the_shell_looks_again() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let look = |at: f64, glide: bool| { HANDS.set(at); e.engine().step_moves(by_hand, glide) };
        let _clock = NoClock;
        let (_, _, z) = e.view();
        assert_eq!(look(1000.0, true), -1, "nothing moves");
        let zoom_in = || { unsafe { jas_wheel_event(e.0, 300.0, 200.0, 0.0, -3.0, MOD_ALT) }; };
        zoom_in();
        assert_eq!(look(5000.0, true), 0);
        assert_eq!(e.view().2, z, "the time starts with the first picture");
        assert_eq!(look(5080.0, true), 0);
        assert!(e.view().2 > z && e.view().2 < z * 1.2, "on its way: {:?}", e.view());
        assert_eq!(look(5160.0, true), -1);
        assert!((e.view().2 - z * 1.2).abs() < 1e-9);
        // A press is on the view as it will be.
        zoom_in();
        look(6000.0, true);
        e.pointer(KIND_PRESS, 10.0, 10.0, 0);
        assert!((e.view().2 - z * 1.44).abs() < 1e-9, "{:?}", e.view());
        e.pointer(KIND_RELEASE, 10.0, 10.0, 0);
        // The system asks for less motion: a step under way is at its end, the next does not glide.
        zoom_in();
        look(7000.0, true);
        assert_eq!(look(7010.0, false), -1);
        assert!((e.view().2 - z * 1.728).abs() < 1e-9);
        zoom_in();
        assert!((e.view().2 - z * 2.0736).abs() < 1e-9);
    }

    #[test]
    fn the_caret_blinks_when_the_shell_looks_again() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let _clock = NoClock;
        let look = |at: f64| { HANDS.set(at); e.engine().step_moves(by_hand, true) };
        let caret = || {
            let slot = e.engine().tool_slot();
            text_edit::cursor_visible(slot.as_ref().unwrap().1.edit_session().unwrap().blink_epoch_ms)
        };
        assert_eq!(look(10_000.0), -1);
        e.press_key("t");
        e.pointer(KIND_PRESS, 100.0, 100.0, 0);
        e.pointer(KIND_RELEASE, 100.0, 100.0, 0);
        assert_eq!(look(10_100.0), 430);
        assert!(caret());
        assert_eq!(look(10_531.0), 529);
        assert!(!caret());
        // A letter brings it back for the whole of its time.
        e.press_key("x");
        assert!(caret());
        assert_eq!(look(10_531.0), 530);
        look(11_062.0);
        assert!(!caret());
        assert_eq!(unsafe { jas_step_moves(std::ptr::null_mut(), 1) }, -1);
        assert!((1..=530).contains(&unsafe { jas_step_moves(e.0, 1) }));
    }

    #[test]
    fn the_wheel_moves_the_view_and_with_alt_zooms_about_the_pointer() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        unsafe { crate::ffi_pointer::jas_set_dpi_scale(e.0, 2.0) };
        let (x, y, z) = e.view();
        assert_eq!(unsafe { jas_wheel_event(e.0, 10.0, 10.0, 7.0, 100.0, 0) }, JasStatus::Ok);
        assert_eq!(e.view(), (x - 7.0, y - 100.0, z));
        // Control changes nothing of it.
        unsafe { jas_wheel_event(e.0, 10.0, 10.0, 0.0, -100.0, MOD_CMD) };
        assert_eq!(e.view(), (x - 7.0, y, z));
        // The place under the pointer, (300, 200) in pixels of the page, stays.
        let under = |(ox, oy, z): (f64, f64, f64)| ((300.0 - ox) / z, (200.0 - oy) / z);
        let was = under(e.view());
        unsafe { jas_wheel_event(e.0, 600.0, 400.0, 0.0, -3.0, MOD_ALT) };
        let now = e.view();
        assert!((now.2 - z * 1.2).abs() < 1e-9, "one step in: {now:?}");
        assert!((under(now).0 - was.0).abs() < 1e-6 && (under(now).1 - was.1).abs() < 1e-6);
        unsafe { jas_wheel_event(e.0, 600.0, 400.0, 0.0, 500.0, MOD_ALT) };
        assert!((e.view().2 - z).abs() < 1e-9, "one step out, however far the wheel went");
        assert_eq!(unsafe { jas_wheel_event(e.0, f64::NAN, 0.0, 0.0, 1.0, 0) }, JasStatus::BadParamType);
        assert_eq!(unsafe { jas_wheel_event(std::ptr::null_mut(), 0.0, 0.0, 0.0, 1.0, 0) }, JasStatus::NullHandle);
    }

    /// D, X and Shift+X: `shortcuts.yaml` binds them to actions, which the
    /// engine ran from the toolbar's buttons and not from the keys.
    #[test]
    fn the_keys_of_fill_and_stroke_run_their_actions() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let top = || e.engine().with_store_mut(|s| s.get("fill_on_top").clone());
        let colours = || e.engine().with_model(|m| (m.default_fill.is_some(), m.default_stroke.is_some()));
        assert_eq!(top(), true);
        assert!(!e.press_key("x").is_null());
        assert_eq!(top(), false);
        e.press_key("x");
        assert_eq!(top(), true);
        let first = e.engine().with_model(|m| format!("{:?}", m.default_fill));
        assert!(!e.act(r#"{"key":"X","mods":{"shift":true}}"#).is_null());
        let swapped = e.engine().with_model(|m| format!("{:?}", m.default_fill));
        assert_ne!(first, swapped, "fill and stroke changed places");
        assert!(!e.press_key("d").is_null());
        assert_eq!(e.engine().with_model(|m| format!("{:?}", m.default_fill)), first, "D gives the plain ones back");
        assert_eq!(colours(), (true, true));
    }

    /// What a tool has written into its private state stays while its document is
    /// open, and no other document sees it; its own key does not take it anew.
    #[test]
    fn a_tool_keeps_what_it_holds_when_it_is_left_and_taken_again() {
        let _counters = crate::ffi_instr::test_lock::lock();
        const TWO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400">
            <g><rect x="20" y="20" width="60" height="60" fill="#ff0000"/>
            <rect x="120" y="20" width="60" height="60" fill="#0000ff"/></g></svg>"##;
        let e = E::new();
        assert!(e.engine().open_svg(TWO));
        let click = |x: f64, y: f64, mods| {
            let (ox, oy, z) = e.view();
            e.pointer(KIND_PRESS, x * z + ox, y * z + oy, mods);
            e.pointer(KIND_RELEASE, x * z + ox, y * z + oy, mods);
        };
        let fills = || e.engine().with_document(|d| d.layers[0].children().unwrap().iter()
            .map(|c| c.fill().map(|f| f.color.to_hex()).unwrap_or_default()).collect::<Vec<_>>());
        let plain = fills();
        assert_ne!(plain[0], plain[1], "CONTROL: two colours");

        let at = |n: usize| { let (x, y, w, h) = e.boxes()[n]; (x + w / 2.0, y + h / 2.0) };
        let (red, blue) = (at(0), at(1));
        e.press_key("i");
        click(red.0, red.1, 0);
        e.press_key("v");
        e.press_key("i");
        click(blue.0, blue.1, MOD_ALT);
        assert_eq!(fills(), vec![plain[0].clone(), plain[0].clone()], "the sample is still there");

        // The pen's path goes on over its own key.
        e.press_key("p");
        click(20.0, 200.0, 0);
        click(60.0, 240.0, 0);
        e.press_key("p");
        assert_eq!(fills().len(), 2, "nothing is ended");
        let pen = ffi_pointer::selectable_index("pen").unwrap();
        assert_eq!(unsafe { ffi_pointer::jas_set_tool(e.0, pen) }, JasStatus::Ok);
        click(100.0, 200.0, 0);
        e.press_key("Enter");
        assert_eq!(fills().len(), 3, "one path");
        assert!((e.boxes()[2].2 - 80.0).abs() < 2.0, "and it has the first point and the last: {:?}", e.boxes()[2]);

        // Another document's Eyedropper holds nothing: Alt+click takes a look.
        e.press_key("i");
        e.act(r#"{"action":"new_document"}"#);
        assert!(e.engine().open_svg(TWO));
        assert_eq!(e.tool(), "eyedropper");
        click(blue.0, blue.1, MOD_ALT);
        assert_eq!(fills(), plain);
    }

    /// Another tab comes to the front while Space is down: each document has its
    /// own tool back, and the Hand is left with none of them.
    #[test]
    fn a_lent_tool_stays_with_its_document() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.press_key("m");
        e.held("Space", true, 0);
        e.act(r#"{"action":"new_document"}"#);
        assert_eq!(e.tool(), "rect");
        e.held("Space", false, 0);
        assert_eq!(e.tool(), "rect");
    }
}
