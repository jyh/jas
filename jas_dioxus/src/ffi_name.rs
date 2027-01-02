//! The field over an artboard's name on the canvas (TOOLS.md, "The Artboard
//! tool"), for a shell that lays it there. The web's is `workspace::name_field`.

use serde_json::json;

use crate::document::artboard::name_field_place;
use crate::ffi::{JasBytes, JasEngine};

/// **The name that is being changed on the canvas**: `{"id", "tab", "name",
/// "left", "bottom", "width", "size"}`, the artboard, the number of its
/// drawing's tab (two drawings may hold artboards of one id), its name, where the
/// field lies on the canvas in DIPs (`bottom` is its lower edge) and the size of
/// its letters. The empty span when no name is being changed, or its artboard is
/// gone. Left with Enter or by a press elsewhere the shell runs
/// `confirm_artboard_rename` with `artboard_id` and `new_name`, with Escape
/// `cancel_artboard_rename`. **BL4**: copy the span, then release with
/// [`crate::ffi::jas_free`].
///
/// # Safety
/// `e` must be NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_name_field(e: *mut JasEngine) -> JasBytes {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasBytes::empty() };
    let id = engine.with_store_mut(|s| s.get_panel("artboards_panel_content", "renaming_on_canvas").clone());
    let Some(id) = id.as_str() else { return JasBytes::empty() };
    let tab = engine.open_documents().front;
    engine.with_model(|m| {
        let (i, ab) = m.document().artboards.iter().enumerate().find(|(_, a)| a.id == id)?;
        let at = name_field_place(i, ab, m.zoom_level, m.view_offset_x, m.view_offset_y);
        Some(json!({"id": id, "tab": tab, "name": ab.name,
                    "left": at.left, "bottom": at.bottom, "width": at.width, "size": at.size}))
    }).map_or_else(JasBytes::empty, |v| JasBytes::from_string(v.to_string()))
}

#[cfg(test)]
mod tests {
    use crate::ffi::*;
    use crate::ffi_pointer::{jas_pointer_event, KIND_DOUBLE_CLICK, KIND_MOVE, KIND_PRESS, KIND_RELEASE};
    use serde_json::{json, Value};

    fn take(b: JasBytes) -> Value {
        if b.ptr.is_null() { return Value::Null; }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        serde_json::from_slice(&s).unwrap()
    }

    #[test]
    fn a_double_click_on_an_artboards_name_opens_the_field_over_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        let engine = unsafe { e.as_ref() }.unwrap();
        let act = |req: Value| { let s = req.to_string(); take(unsafe { jas_dispatch_action(e, s.as_ptr(), s.len()) }) };
        let field = || take(unsafe { super::jas_name_field(e) });
        let (id, z, ox, oy) = engine.with_model(|m| (m.document().artboards[0].id.clone(), m.zoom_level, m.view_offset_x, m.view_offset_y));
        let name = || engine.with_model(|m| m.document().artboards[0].name.clone());
        act(json!({"action": "select_tool", "params": {"tool": "artboard"}}));
        let twice = |x: f64, y: f64| {
            for kind in [KIND_MOVE, KIND_PRESS, KIND_RELEASE, KIND_PRESS, KIND_RELEASE, KIND_DOUBLE_CLICK] {
                unsafe { jas_pointer_event(e, kind, x * z + ox, y * z + oy, 0) };
            }
        };
        twice(100.0, 60.0);
        assert_eq!(field(), Value::Null, "inside the artboard there are its options");
        unsafe { jas_dialog_dismiss(e) };
        twice(20.0, -5.0);
        let f = field();
        assert_eq!((&f["id"], &f["name"], &f["bottom"]), (&json!(id), &json!("Artboard 1"), &json!(oy)), "{f}");
        act(json!({"action": "confirm_artboard_rename", "params": {"artboard_id": id, "new_name": " Cover "}}));
        assert_eq!((name(), field()), ("Cover".to_string(), Value::Null));
        act(json!({"action": "undo"}));
        twice(20.0, -5.0);
        act(json!({"action": "cancel_artboard_rename", "params": {"artboard_id": id}}));
        assert_eq!((name(), field()), ("Artboard 1".to_string(), Value::Null));
        // The field stays with its drawing.
        twice(20.0, -5.0);
        act(json!({"action": "new_document"}));
        assert_eq!(field(), Value::Null);
        unsafe { jas_engine_free(e) };
    }
}
