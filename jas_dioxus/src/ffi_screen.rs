//! The colour of a point that is seen: of the drawing under the Eyedropper
//! (TOOLS.md, "The Eyedropper"), and of any place on the screen, where the shell
//! lends a picker (PANELS.md, "The Color panel").
//!
//! Twins: the web's `workspace/screen_color.rs`, the Mac's `drawnColor`.

use crate::ffi::{jas_dispatch_action, jas_free, JasEngine, JasStatus};
use crate::geometry::element::Color;

impl JasEngine {
    /// `host.picks_screen_color`.
    pub(crate) fn picks_screen_color(&self) -> bool {
        self.host_lends.borrow().get("picks_screen_color").is_some_and(|v| v == true)
    }
}

/// The Eyedropper's press with Shift and without Alt: the colour of the drawing
/// at the point becomes the fill or the stroke, whichever is on top, and the tool
/// sees nothing of it. True when the press was that.
pub(crate) fn press_picks_drawn_color(engine: &JasEngine, x: f64, y: f64, shift: bool, alt: bool) -> bool {
    let Some(eyedropper) = crate::ffi_pointer::selectable_index("eyedropper") else { return false };
    if !shift || alt || engine.tool_slot().as_ref().is_none_or(|(i, _)| *i != eyedropper) { return false; }
    if let Some(color) = drawn_color_at(engine, x, y) { choose(engine, color); }
    true
}

/// As a colour chosen in the Color panel is.
fn choose(engine: &JasEngine, color: Color) {
    let (r, g, b, _) = color.to_rgba();
    let byte = |c: f64| (c * 255.0).round() as u8;
    let hex = format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b));
    let act = serde_json::json!({"action": "set_active_color", "params": {"color": hex}}).to_string();
    let e = std::ptr::from_ref(engine).cast_mut();
    unsafe { jas_free(jas_dispatch_action(e, act.as_ptr(), act.len())) };
}

/// What the artboards and the elements show at a point of the canvas, in its
/// pixels; none where nothing is drawn, and where this drawing cannot be painted.
/// The drawing is painted into one pixel, which the point's is moved onto.
#[cfg(all(feature = "d2d", windows))]
fn drawn_color_at(engine: &JasEngine, x: f64, y: f64) -> Option<Color> {
    let px = crate::ffi_paint::paint_one_pixel(engine, x.floor(), y.floor())?;
    crate::workspace::screen_color::on_white(px)
}

/// Only Direct2D paints for the engine.
#[cfg(not(all(feature = "d2d", windows)))]
fn drawn_color_at(_: &JasEngine, _: f64, _: f64) -> Option<Color> { None }

/// **What the system lends the app**: `name` is a key of `host` in
/// `runtime_contexts.yaml`, `on` 1 when it is there. `picks_screen_color`: the
/// shell can ask the person for a place on the screen. Then the Color panel's
/// Pick from Screen can be chosen; its reply says `"pick_screen_color": true`,
/// and the shell sends what was picked as the action `set_active_color`. An
/// unknown name is `UnknownVerb`.
///
/// # Safety
/// `e` must be NULL or live; `name` NULL or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_host_lends(e: *mut JasEngine, name: *const u8, len: usize, on: u8) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    let Ok(name) = (unsafe { crate::ffi::utf8(name, len) }) else { return JasStatus::BadUtf8 };
    if name != "picks_screen_color" { return JasStatus::UnknownVerb; }
    engine.host_lends.borrow_mut().insert(name.to_string(), (on == 1).into());
    JasStatus::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;
    use crate::ffi_pointer::*;
    use serde_json::Value;

    struct E(*mut JasEngine);
    impl Drop for E {
        fn drop(&mut self) { unsafe { jas_engine_free(self.0) } }
    }
    fn take(b: JasBytes) -> Value {
        if b.ptr.is_null() { return Value::Null; }
        let v = serde_json::from_slice(unsafe { std::slice::from_raw_parts(b.ptr, b.len) }).unwrap();
        unsafe { jas_free(b) };
        v
    }
    impl E {
        fn open(svg: &str) -> E {
            let e = E(jas_engine_new());
            let path = "/art/a.svg";
            assert_eq!(unsafe { jas_document_open(e.0, svg.as_ptr(), svg.len(), path.as_ptr(), path.len()) }, 1);
            e
        }
        fn engine(&self) -> &JasEngine { unsafe { self.0.as_ref() }.unwrap() }
        fn act(&self, req: &str) -> Value { take(unsafe { jas_dispatch_action(self.0, req.as_ptr(), req.len()) }) }
        fn press(&self, x: f64, y: f64, mods: u32) {
            for kind in [KIND_PRESS, KIND_RELEASE] {
                assert_eq!(unsafe { jas_pointer_event(self.0, kind, x, y, mods) }, JasStatus::Ok);
            }
        }
        fn fill(&self) -> Option<String> {
            self.engine().with_model(|m| m.default_fill.map(|f| f.color.to_hex()))
        }
        /// The row "Pick from Screen..." as a shell draws it.
        fn row(&self) -> Value {
            let id = "color_panel_content";
            let rows = take(unsafe { jas_panel_menu(self.0, id.as_ptr(), id.len()) });
            rows.as_array().unwrap().iter().find(|r| r["action"] == "pick_color_from_screen").unwrap().clone()
        }
    }

    /// A px of the file is 0.75 of the canvas.
    const ART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
        <rect x="10" y="10" width="40" height="40" fill="#336699"/>
        <rect x="100" y="10" width="40" height="40" fill="#ff0000" opacity="0.2"/></svg>"##;

    fn with_eyedropper() -> E {
        let e = E::open(ART);
        e.act(r#"{"action":"select_tool","params":{"tool":"eyedropper"}}"#);
        e.act(r##"{"action":"set_active_color","params":{"color":"#010203"}}"##);
        e.engine().with_model_mut(|m| { m.zoom_level = 1.0; m.view_offset_x = 0.0; m.view_offset_y = 0.0; });
        e
    }

    /// Without the picker the row is grey and runs nothing; with it the shell is
    /// asked, and nothing else has moved.
    #[test]
    fn pick_from_screen_asks_the_shell_that_lends_a_picker() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::open(ART);
        let row = e.row();
        let run = format!(r#"{{"panel":"color_panel_content","menu_index":{}}}"#, row["index"]);
        assert_eq!(row["enabled"], false);
        assert_eq!(e.act(&run), Value::Null);
        let lend = |name: &str, on| unsafe { jas_host_lends(e.0, name.as_ptr(), name.len(), on) };
        assert_eq!(lend("picks_noses", 1), JasStatus::UnknownVerb);
        assert_eq!(lend("picks_screen_color", 1), JasStatus::Ok);
        assert_eq!(e.row()["enabled"], true);
        let reply = e.act(&run);
        assert_eq!((&reply["pick_screen_color"], &reply["doc_changed"]), (&true.into(), &false.into()), "{reply}");
        assert_eq!(lend("picks_screen_color", 0), JasStatus::Ok);
        assert_eq!(e.row()["enabled"], false);
    }

    /// Shift keeps the press from the tool, which would take a sample of it; with
    /// Alt the press is the tool's. Alt+click gives a sample if there is one.
    #[test]
    fn the_eyedroppers_shift_press_is_no_sample() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = with_eyedropper();
        let drawing = || e.engine().with_document(|d| format!("{:?}", d.layers));
        let was = drawing();
        e.press(20.0, 20.0, MOD_SHIFT);
        e.press(90.0, 20.0, MOD_ALT);
        assert_eq!(drawing(), was, "there was nothing to give, so this took one");
        e.press(20.0, 20.0, MOD_SHIFT | MOD_ALT);
        assert_ne!(drawing(), was, "and this gave it");
    }

    /// The colour that the drawing shows: through an opacity on white paper, in
    /// the view of now, and nothing where nothing is drawn.
    #[cfg(all(feature = "d2d", windows))]
    #[test]
    fn the_eyedroppers_shift_press_takes_the_colour_that_is_seen() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = with_eyedropper();
        let after = |x, y| { e.press(x, y, MOD_SHIFT); e.fill() };
        assert_eq!(after(20.0, 20.0).as_deref(), Some("336699"));
        assert_eq!(after(90.0, 20.0).as_deref(), Some("ffcccc"));
        assert_eq!(after(5000.0, 5000.0).as_deref(), Some("ffcccc"), "nothing is drawn there");
        e.engine().with_model_mut(|m| { m.zoom_level = 2.0; m.view_offset_x = 300.0; });
        assert_eq!(after(340.0, 40.0).as_deref(), Some("336699"), "where the view shows it");
    }
}
